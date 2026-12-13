"""Connect production cells, junctions and material ports for a balanced plan."""

from __future__ import annotations

from collections import defaultdict
from fractions import Fraction as F
from math import ceil

from fbg.board import E, N, S, move, opposite
from fbg.planning.model import FLUIDS, MACH, REC, Plan
from fbg.synthesis.cells import (
    Cell,
    Infeasible,
    Pin,
    Settings,
    beacon_count,
    ports,
    select_row,
)
from fbg.synthesis.motifs import overflow_inputs, policy


def split(item, rates):
    c = Cell("fork")
    c.board.add("turbo-splitter", 0, 1, E)
    c.inlet(item, sum(rates), Pin(0, 0))
    c.board.reserved.add((-1, 1))
    for y, rate in enumerate(rates):
        c.outlet(item, rate, Pin(0, y))
    return c


def merge(item, rates, final=False, side_ports=False):
    c = Cell("goal" if final else "join")
    b = c.board
    if not final and side_ports and len(rates) == 2:
        b.belt(0, 0)
        for face, rate in zip((S, N), rates):
            c.inlet(item, rate, Pin(0, 0, face))
        c.outlet(item, sum(rates), Pin(0, 0))
        return c
    if len(rates) == 2:
        for sign, rate in zip((-1, 1), rates):
            b.belt(0, sign)
            b.belt(1, sign, N if sign > 0 else S)
            c.inlet(item, rate, Pin(0, sign))
    else:
        c.inlet(item, rates[0], Pin(0, 0))
        b.belt(0, 0)
    b.belt(1, 0)
    if final:
        b.belt(2, 0)
        b.belt(3, 0)
        b.sink(4, 0, item)
    else:
        c.outlet(item, sum(rates), Pin(1, 0))
    return c


def chemistry(p, r, count, cfg):
    name = p.building(r)
    size = MACH[name]["size"]
    c = Cell("fluid")
    c.details = dict(recipe=r, rate=float(count))
    b = c.board
    e = b.machine(0, 0, r, building=name, plan=p)
    offset = size // 2 + 3
    if not cfg.shared:
        for side in (-1, 1):
            for t in (-4, -1, 2, 5):
                b.beacon(side * offset, t)
    restricted = overflow_inputs(p)
    for mat, pt, d in ports(r, name, 0):
        if (r, mat) in restricted:
            b.add("overflow-valve", *pt, opposite(d))
            pt = move(pt, d)
        c.pipe(mat, *pt)
    c.details["capacity"] = float(p.capacity(r, cfg.towers if cfg.shared else beacon_count(b, e)))
    c.needs.append((r, count, [e]))
    return c


class Graph:
    def __init__(self, plan: Plan, cfg: Settings, *, strict=False):
        self.strict = strict
        self.p = plan
        self.cfg = cfg
        self.cells = []
        self.edges = []
        self.pending = defaultdict(list)
        self.external = []
        self._memo = {}
        self._capacity = {}

    def add(self, c, enqueue=True):
        c.index = len(self.cells)
        self.cells.append(c)
        for t in c.inputs + c.outputs:
            t.owner = c.index
        if enqueue:
            for t in c.inputs:
                self.pending[t.item].append(t)
        return c

    def connect(self, a, b):
        if a.rate != b.rate or a.item != b.item:
            raise ValueError(f"rate mismatch {a} {b}")
        self.edges.append((a, b))

    def _split_to(self, source, targets):
        if len(targets) == 1:
            self.connect(source, targets[0])
            return
        mid = len(targets) // 2
        parts = targets[:mid], targets[mid:]
        c = self.add(split(source.item, [sum(t.rate for t in ts) for ts in parts]), False)
        self.connect(source, c.inputs[0])
        for out, ts in zip(c.outputs, parts):
            self._split_to(out, ts)

    def _item_order(self):
        """Collect solid pickup demands before partitioning their suppliers."""
        visited = set()
        order = []

        def process(item):
            if item in visited or item in FLUIDS or item not in self.p.providers:
                return
            visited.add(item)
            for recipe in self.p.providers[item]:
                for k in self.p.ingredients(recipe):
                    process(k)
            order.append(item)

        for r in self.p.runs:
            for item in REC[r]["outputs"]:
                process(item)
        return order[::-1]

    def _row(self, item, rate, recipe=None):
        from copy import copy, deepcopy

        key = item, rate, self.cfg, recipe
        if key not in self._memo:
            try:
                source = self.p
                if recipe:
                    source = copy(self.p)
                    source.providers = self.p.providers | {item: [recipe]}
                self._memo[key] = select_row(source, item, rate, self.cfg)
            except Infeasible:
                self._memo[key] = None
        return deepcopy(self._memo[key])

    def cluster(self, t):
        """Recognize a smelter fan-in before imposing one-lane decomposition."""
        if not (self.cfg.direct and self.cfg.star and self.cfg.shared) or t.rate > 110:
            return False
        from copy import deepcopy

        from fbg.synthesis.clusters import star, star_shape

        key = ("star", t.item, t.rate)
        if key not in self._memo:
            shape = star_shape(self.p, t.item)
            if not shape:
                return False
            r, part, cast, extra = shape
            z = self.p.recipe(part)
            cap = self.p.capacity(z, 7) * self.p.output(z, part)
            maximum = (3 if cast else 4) * cap / self.p.ingredients(r)[part]
            if cast:
                maximum = min(maximum, F(110) / self.p.ingredients(r)[cast])
            count = ceil(t.rate * 1.06 / (maximum * self.p.output(r, t.item)))
            if count < 1 or count > 2:
                return False
            try:
                group = star(
                    self.p,
                    t.item,
                    t.rate,
                    groups=count,
                    pitch=self.cfg.star_pitch,
                    margin=0.09,
                    rim=self.cfg.rim,
                    paired_pickups=self.cfg.paired_pickups,
                    open_core=self.cfg.open_cores,
                )
            except Infeasible:
                return False
            if not self.cfg.open_cores and min(q["ratio"] for q in group.details["allocation"]) < 1.025:
                return False
            self._memo[key] = group
        cell = self.add(deepcopy(self._memo[key]))
        self.connect(cell.outputs[0], t)
        return True

    def _partition(self, t, root=False, lookup=None):
        """Find a feasible row count by bisection before building the join tree."""
        lookup = lookup or self._row
        item = t.item
        limit = self.p.rules.belt_rate(item) / 2
        if not t.full and t.rate <= (limit if root else min(limit, self.cfg.lane)) and lookup(item, t.rate):
            return [t]

        # A full belt divides demand equally between its two lanes.
        lanes = 2 if t.full else 1
        q = t.rate / lanes
        hi = max(1, ceil(q / min(limit, self.cfg.lane)))
        lo = hi - 1
        while not lookup(item, q / hi):
            if q / hi < F(1, 1024):
                raise Infeasible(f"cannot subdivide {t}")
            lo, hi = hi, 2 * hi
        while lo + 1 < hi:
            count = (lo + hi) // 2
            if lookup(item, q / count):
                hi = count
            else:
                lo = count

        def divide(port, n):
            if n == 1:
                return [port]
            left = n // 2
            rates = [port.rate * k / n for k in (left, n - left)]
            joint = self.add(merge(item, rates, side_ports=self.cfg.side_ports), False)
            self.connect(joint.outputs[0], port)
            return divide(joint.inputs[0], left) + divide(joint.inputs[1], n - left)

        return divide(t, hi * lanes)

    def _groups(self, ports, item, lookup=None):
        external = lookup is None and item in self.p.raw
        lookup = lookup or self._row
        # Best-fit decreasing exploits small compatible taps without exceeding the tested row capacity.
        if self.cfg.individual and self.cfg.shared and self.cfg.pair and self.p.single_source(item):
            from fbg.synthesis.sharing import form

            if form(self.p, item, self.cfg):
                return [(t.rate, [t]) for t in ports]
        limit = min(self.cfg.lane, self.p.rules.belt_rate(item) / 2)
        bins = []
        for t in sorted(ports, key=lambda t: -t.rate):
            chosen = None
            best = -1
            for i, (total, ts) in enumerate(bins):
                if total > best and len(ts) < self.cfg.max_taps and total + t.rate <= limit:
                    if external or lookup(item, total + t.rate):
                        chosen = i
                        best = total
            if chosen is None:
                bins.append((t.rate, [t]))
            else:
                bins[chosen][1].append(t)
                bins[chosen] = (best + t.rate, bins[chosen][1])
        return bins

    def _join_supplies(self, target, first):
        rates = [first, target.rate - first]
        junction = self.add(merge(target.item, rates, side_ports=self.cfg.side_ports), False)
        if not target.full:
            junction.details["mix"] = True
        self.connect(junction.outputs[0], target)
        return junction.inputs

    def _supply_rows(self, item, requests, recipe=None):
        cfg = self.cfg

        def lookup(name, rate):
            return self._row(name, rate, recipe)

        ports = []
        for t in requests:
            if recipe or not self.cluster(t):
                ports.extend(self._partition(t, self.cells[t.owner].kind == "goal", lookup))
        bins = self._groups(ports, item, lookup)
        if not recipe and cfg.casters and cfg.shared and cfg.direct and cfg.side_ports:
            from fbg.synthesis.flank import combine

            bins = combine(self, item, bins)
        if not recipe and cfg.islands:
            from fbg.synthesis.island import combine

            bins = combine(self, item, bins)
        if not recipe and cfg.shared and cfg.pair:
            from fbg.synthesis.sharing import combine

            bins = combine(self, item, bins)
        for q, targets in bins:
            row = lookup(item, q)
            if not row:
                raise Infeasible(f"unsatisfied {item} at {q}")
            from fbg.synthesis.branches import distribute, independent

            sections = independent(self, row, targets) if cfg.independent_feeds else None
            if sections:
                for group, target in zip(sections, targets, strict=True):
                    self.add(group)
                    self.connect(group.outputs[0], target)
                continue
            groups = distribute(self, row, targets, cfg.opposed > 1) if cfg.opposed else None
            self.add(row)
            for out, group in zip(row.outputs, groups or (targets,), strict=True):
                self._split_to(out, group)

    def lower(self):
        from fbg.synthesis.eligibility import require_layout

        p, cfg = self.p, self.cfg
        require_layout(p)
        counts = p.outlet_counts()
        for item, qty in p.outlets().items():
            if item in FLUIDS:
                outlet = Cell("goal")
                outlet.board.fluid(0, 0, item, outlet=True)
                outlet.fluids[item].append((0, 0))
                self.add(outlet, False)
                continue
            capacity = p.rules.belt_rate(item)
            count = counts[item]
            for _ in range(count):
                rate = qty / count
                local = policy(cfg, item)
                if local.shared and local.direct and local.fold and p.single_source(item):
                    from fbg.synthesis.clusters import fan, fan_shape

                    if fan_shape(p, item):
                        block = fan(
                            p,
                            item,
                            rate,
                            margin=0.03,
                            tails=cfg.fan_tails,
                            pitch=local.fan_pitch,
                            split_feeds=local.split_feeds,
                            serial_feeds=local.serial_feeds,
                            open_core=local.open_cores,
                            recessed=local.recessed_feeds,
                        )
                        self.add(block)
                        goal = self.add(merge(item, [rate], True), False)
                        self.connect(block.outputs[0], goal.inputs[0])
                        continue
                lanes = ceil(2 * rate / capacity)
                self.add(merge(item, [rate / lanes] * lanes, True))
        for recipe, rate in p.runs.items():
            outputs = REC[recipe]["outputs"]
            # Rows with a solid co-product are sized from their downstream belt demand.
            if not outputs.keys() <= FLUIDS:
                continue
            if any(k not in FLUIDS for k in self.p.ingredients(recipe)):
                item = next(iter(outputs))
                self.add(select_row(p, item, rate * p.output(recipe, item), cfg))
            else:
                proto = chemistry(p, recipe, rate, cfg)
                n = ceil(float(rate) * (1 + cfg.reserve) / proto.details["capacity"])
                for _ in range(n):
                    self.add(chemistry(p, recipe, rate / n, cfg))
        global_settings = cfg
        for item in self._item_order():
            self.cfg = cfg = policy(global_settings, item)
            if cfg.pair_bus and cfg.side_ports:
                from fbg.routing.taps import pair_bus

                pair_bus(self, item)
            requests = self.pending.pop(item, [])
            providers = p.providers.get(item, ())
            if not p.mixed_solid(item):
                self._supply_rows(item, requests)
                continue
            from fbg.synthesis.providers import assign

            amounts = {r: p.runs[r] * p.output(r, item) for r in providers}
            if item in p.inputs:
                amounts[None] = p.inputs[item]
            for recipe, consumers in assign(requests, amounts, self._join_supplies).items():
                if recipe is None:
                    self.pending[item].extend(consumers)
                else:
                    self._supply_rows(item, consumers, recipe)
        self.cfg = cfg = global_settings
        for item, ports_in in self.pending.items():
            if item not in p.raw:
                raise ValueError(f"unproduced {item}")
            for q, targets in self._groups(ports_in, item):
                if len(targets) == 1:
                    self.external.append(targets[0])
                else:
                    mid = len(targets) // 2
                    parts = targets[:mid], targets[mid:]
                    fork = self.add(split(item, [sum(t.rate for t in part) for part in parts]), False)
                    self.external.append(fork.inputs[0])
                    for out, part in zip(fork.outputs, parts):
                        self._split_to(out, part)
        if cfg.switches:
            from fbg.synthesis.switching import coalesce

            coalesce(self)
        if cfg.bank > 1 and cfg.shared:
            from fbg.synthesis.sharing import share_faces

            share_faces(self)
        from fbg.synthesis.cells import buffer_tail

        for i in cfg.buffers:
            buffer_tail(self.cells[i])
        self.audit()
        return self

    def audit(self):
        from collections import Counter

        if any(a.rate != z.rate or a.item != z.item for a, z in self.edges):
            raise ValueError("unbalanced material port")
        source = Counter(id(a) for a, b in self.edges)
        target = Counter(id(b) for a, b in self.edges)
        target.update(id(b) for b in self.external)
        for c in self.cells:
            for t in c.outputs:
                if source[id(t)] != 1:
                    raise ValueError(f"unconnected or multiply-connected producer {t}")
            for t in c.inputs:
                if target[id(t)] != 1:
                    raise ValueError(f"unconnected or multiply-connected consumer {t}")
        for item, providers in self.p.providers.items():
            if not self.p.mixed_solid(item):
                continue
            for recipe in providers:
                work = sum(q for c in self.cells for r, q, _ in c.needs if r == recipe)
                if work != self.p.runs[recipe]:
                    raise ValueError(f"incorrect supply from {recipe} for {item}")
        for k in self.p.raw:
            if k not in FLUIDS:
                actual = sum(t.rate for t in self.external if t.item == k)
                if actual != self.p.inputs.get(k, 0):
                    raise ValueError(f"raw mismatch {k}: {actual} vs {self.p.inputs.get(k)}")
