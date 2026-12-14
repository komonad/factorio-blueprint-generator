"""Synthesize local rows from recipe rates, machine footprints, available faces and arm measurements."""

from __future__ import annotations

import csv
from collections import defaultdict
from dataclasses import dataclass, field
from fractions import Fraction as F
from functools import lru_cache
from itertools import combinations
from math import ceil, floor

from fbg.board import BULK, QUALITY, STACK, Board, E, N, S, W, move
from fbg.planning.model import FLUIDS, MACH, REC, RULES, belt_rate, installed_rate
from fbg.runtime import RESOURCES


@dataclass(frozen=True)
class Settings:
    objective: str = "balanced"
    reserve: float = 0.08
    hand_use: float = 0.83
    lane: float = 104
    max_taps: int = 3
    towers: int = 8
    buffers: tuple[int, ...] = ()
    direct: bool = True
    switches: bool = False
    compact: bool = True
    shared: bool = False
    fold: bool = True
    fan_tails: tuple[int, ...] = ()
    fan_pitch: int = 14
    split_feeds: bool = False
    serial_feeds: bool = False
    recessed_feeds: bool = False
    paired_pickups: bool = False
    open_cores: bool = False
    star: bool = True
    star_pitch: int = 10
    bridge: int = 0
    rim: int = 0
    islands: bool = False
    casters: int = 0
    pair: bool = False
    share_targets: bool = False
    supplement: bool = False
    flexible: bool = True
    side_ports: bool = False
    bank: int = 1
    outlets: int = 2
    bulk_outlets: int = 2
    seed: int = 0
    choices: tuple = ()
    individual: bool = False
    opposed: int = 0
    pool_capacity: bool = False
    pair_bus: bool = False
    independent_feeds: bool = False
    feed_mode: str = "forward"


@dataclass(frozen=True)
class Pin:
    x: int
    y: int
    d: int = E

    def at(self, dx=0, dy=0):
        return self.x + dx, self.y + dy


@dataclass
class Port:
    item: str
    rate: F
    pin: Pin
    full: bool = False
    owner: int = -1


@dataclass
class Cell:
    kind: str
    board: Board = field(default_factory=Board)
    inputs: list[Port] = field(default_factory=list)
    outputs: list[Port] = field(default_factory=list)
    fluids: dict[str, list] = field(default_factory=lambda: defaultdict(list))
    details: dict = field(default_factory=dict)
    needs: list = field(default_factory=list)
    x: int = 0
    y: int = 0
    index: int = -1

    def bounds(self):
        return self.board.bounds()

    def inlet(self, item, rate, pin, full=False):
        self.inputs.append(Port(item, rate, pin, full))

    def outlet(self, item, rate, pin):
        self.outputs.append(Port(item, rate, pin))

    def pipe(self, name, x, y):
        self.board.pipe(x, y, name)
        self.fluids[name].append((x, y))


@dataclass(frozen=True)
class Track:
    items: tuple
    tier: str
    full: bool = False


class Infeasible(ValueError):
    pass


@lru_cache
def arm_data():
    with (RESOURCES / "inserters.csv").open(encoding="utf-8") as f:
        return {
            (r["arm"], r["quality"]): {
                k: float(v) for k, v in r.items() if k not in ("quality", "arm") and v
            }
            for r in csv.DictReader(f)
        }


def hand_load(mode, kind, rate, cfg, mixed, loads):
    """Fractional hand count including extra swings for items with small stacks."""
    speed = arm_data()[kind, QUALITY][mode] * cfg.hand_use * (0.76 if mixed else 1)
    payload = {STACK: 16, BULK: 12}.get(kind, 3)
    effort = float(rate)
    for item, amount in loads:
        limit = RULES["stack_sizes"].get(item, payload)
        if limit < payload:
            effort += float(amount) * (payload / limit - 1)
    return effort / speed


def hand_candidates(mode, rate, available, cfg, *, mixed=False, loads=()):
    """A hand carrying mixed inputs must be able to release a partial stack."""
    if available < 1:
        raise Infeasible("no exposed tiles")
    kinds = [STACK] if mode == "extract" else [BULK, STACK, "fast-inserter", "inserter"]
    if mixed:
        kinds.remove(STACK)
    choices = []
    for k in kinds:
        speed = arm_data()[k, QUALITY][mode]
        count = max(1, ceil(hand_load(mode, k, rate, cfg, mixed, loads) - 1e-12))
        if count > available:
            continue
        price = {"inserter": 1, "fast-inserter": 2, BULK: 4, STACK: 9}[k]
        score = (count * price, count, -speed) if cfg.objective == "cost" else (count, k == STACK, -speed)
        choices.append((score, k, QUALITY, count))
    if not choices:
        raise Infeasible(f"{mode} {float(rate):.2f} on {available} tiles")
    return min(choices)[1:]


def tracks(flows, raw, limit=104):
    """All legal assignments of up to four streams to one turbo and one express belt."""
    names = tuple(sorted(flows))
    if not names:
        return [()]
    plans = []
    for n in (1, 2):
        for pair in combinations(names, n):
            rest = tuple(k for k in names if k not in pair)
            if len(rest) > 2:
                continue
            assignment = []
            for items, tier, cap in ((pair, "turbo", limit), (rest, "express", limit * 0.75)):
                if not items:
                    continue
                limits = {k: min(cap, belt_rate(k, tier) / 2) for k in items}
                full = len(items) == 1 and float(flows[items[0]]) > limits[items[0]]
                if any(float(flows[k]) > limits[k] * (2 if full else 1) + 1e-9 for k in items):
                    break
                assignment.append(Track(items, tier, full))
            else:
                plans.append(tuple(assignment))
    return sorted(
        plans,
        key=lambda p: (
            len(p),
            sum(t.full and t.items[0] not in raw for t in p),
            sum(t.full for t in p),
            max(sum(flows[k] for k in t.items) for t in p),
            str(p),
        ),
    )


def _mix(c, track, flows, x, y, direction=E):
    """End a one- or two-stream inlet on the straight tile (x, y)."""
    b = c.board
    if len(track.items) == 1:
        k = track.items[0]
        c.inlet(k, flows[k], Pin(x, y, direction), track.full)
    else:
        for k, dy in zip(track.items, (-1, 1)):
            if b.tags.get("side_ports"):
                c.inlet(k, flows[k], Pin(x, y, S if dy < 0 else N))
            else:
                c.inlet(k, flows[k], Pin(x - 1, y + dy))
                b.belt(x - 1, y + dy, E, track.tier)
                b.belt(x, y + dy, S if dy < 0 else N, track.tier)
    b.belt(x, y, direction, track.tier)


def input_tracks(c, groups, flows, left, right, y, phase, windows=(), mode="forward"):
    if not groups:
        return []
    b = c.board
    if len(groups) == 1:
        start = left - (int(len(groups[0].items) > 1) if c.details.get("shared") else 6)
        _mix(c, groups[0], flows, start, y)
        b.path((start + 1, y), (right + 1, y))
        b.reserved.add((right + 1, y))
        return [set(range(left, right + 1))]
    from fbg.routing.weave import materialize, schedule

    a, btrack = groups
    x = left - phase - (0 if c.details.get("shared") else 6)
    if c.details.get("shared") and b.tags.get("side_ports") and mode != "forward":
        from fbg.routing.weave import DORMANT

        opposite_feed = mode == "counter"
        initial = (0, DORMANT) if opposite_feed else (0, 2)
        pattern = schedule(x, right, tuple(windows), initial, through=1 if opposite_feed else None)
        if pattern is not None:

            def inlet(track, contact, join, direction):
                if len(track.items) > 1:
                    _mix(c, track, flows, join, y, direction)
                else:
                    k = track.items[0]
                    c.inlet(k, flows[k], Pin(contact, y, direction), track.full)

            if opposite_feed:
                inlet(a, x, x - 1, E)
                inlet(btrack, right, right + 1, W)
                exposed = materialize(b, x, y, pattern, initial, (E, W))
                ends = (max(exposed[0]) + 1, min(exposed[1]) - 1)
            else:
                # A single stream can enter a tunnel directly. A lane join needs a
                # straight tile before the mouth so both side loads remain exposed.
                inlet(btrack, x - 2, x - 3, E)
                if len(a.items) == 1:
                    c.inlet(a.items[0], flows[a.items[0]], Pin(x - 1, y, N), a.full)
                    b.belt(x - 1, y, E, a.tier)
                else:
                    _mix(c, a, flows, x - 1, y)
                exposed = materialize(b, x, y, pattern, initial)
                ends = tuple(max(run) + 1 for run in exposed)
            for u in ends:
                if (u, y) not in b.occ:
                    b.reserved.add((u, y))
            c.details["feed_mode"] = mode
            return exposed
    pattern = schedule(x, right, tuple(windows))
    if pattern is None:
        raise Infeasible("no nonoverlapping belt contacts")
    _mix(c, btrack, flows, x - 4, y)
    _mix(c, a, flows, x - 1, y)
    available = materialize(b, x, y, pattern)
    for track in available:
        pos = (max(track) + 1, y)
        if pos not in b.occ:
            b.reserved.add(pos)
    return available


def beacon_count(b, e):
    pos = e["position"]
    size = MACH[e["name"]]["size"]
    return sum(
        t["name"] == "beacon" and max(abs(t["position"][k] - pos[k]) for k in ("x", "y")) <= size / 2 + 4
        for t in b.entities
    )


def machines_per_second(b, e, recipe):
    return installed_rate(recipe, beacon_count(b, e), e)


def ports(recipe, building, d, *, all_openings=False):
    """Adjacent tile for each active fluid connection, relative to the machine anchor."""
    r = REC[recipe]
    for flag, kind in (("input", "inputs"), ("output", "outputs")):
        mats = [k for k in r[kind] if k in FLUIDS]
        sockets = [t for t in MACH[building]["fluid_ports"] if t[0] == flag]
        groups = r.get("shared_sockets", {}).get(building, {}).get(flag) if all_openings else None
        if groups is None:
            indices = r.get("socket_indices", {}).get(building, {}).get(flag, range(len(sockets)))
            groups = [[i] for i in indices]
        openings = ((item, sockets[i]) for item, ids in zip(mats, groups) for i in ids)
        for item, (_, f, x, y) in openings:
            for _ in range(d // 4):
                x, y = -y, x
            side = (f + d) % 16
            yield item, move((floor(x), floor(y)), side), side


def release_settings(plan, item, rate, cfg):
    """Bound batch latency without reducing belt stack height."""
    target = plan.outlets().get(item)
    stack = plan.rules.max_stack
    limit = plan.rules.data["stack_sizes"].get(item, 16)
    if target is None:
        # Slow upstream hands can leave the far end of a shared input belt dry for a swing.
        # Keep full hands when the planned rate fills one within two seconds.
        if min(limit, 16) <= 2 * rate:
            return {}
    elif target >= plan.rules.belt_rate(item) or rate >= 32:
        return {}
    measured = arm_data()[STACK, QUALITY]
    choices = []
    for size in range(stack, 16, stack):
        if size > limit or (size > rate / 2 and size > stack):
            continue
        if measured[f"extract-{size}"] * cfg.hand_use < rate:
            continue
        # A hand releases full loads. Prefer less rounding loss within a one-second window,
        # then take the largest payload for the same throughput.
        choices.append((floor(rate / size + 1e-9) * size, size))
    return {"override_stack_size": max(choices)[1]} if choices else {}


@dataclass(frozen=True)
class Pickup:
    kind: str
    quality: str
    item: str | None = None


def plan_pickups(loads, available, cfg):
    """Choose shared or filtered pickups and reserve exactly the contacts they use."""
    rate = sum(q for _, q in loads)
    mixed = len(loads) > 1
    try:
        kind, quality, num = hand_candidates("feed", rate, available, cfg, mixed=mixed, loads=loads)
    except Infeasible:
        if not mixed:
            raise
        shared = None
    else:
        peak = hand_load("feed", kind, rate, cfg, mixed, loads) / num
        shared = (Pickup(kind, quality),) * num, peak
        if not mixed or num < len(loads):
            return shared
        if peak * (1 + cfg.reserve) <= 1 and (cfg.objective != "arms" or num == len(loads)):
            return shared

    # Two unfiltered pickups can spend the same swing waiting on the same lane.
    # A stack inserter can wait for a full hand if the other ingredient has its own pickup.
    dedicated = []
    utilization = 0.0
    budget = len(shared[0]) if shared else available
    for item, q in sorted(loads, key=lambda pair: -pair[1]):
        need = float(q) * (1 + cfg.reserve)
        try:
            kind, quality, count = hand_candidates(
                "feed-filtered", need, budget - len(dedicated), cfg, loads=((item, need),)
            )
        except Infeasible:
            if shared:
                return shared
            raise
        dedicated.extend([Pickup(kind, quality, item)] * count)
        load = hand_load("feed-filtered", kind, q, cfg, False, ((item, q),))
        utilization = max(utilization, load / count)
    if shared and len(dedicated) == budget and shared[1] * (1 + cfg.reserve) <= 1:
        return shared
    return tuple(dedicated), utilization


def _place_hands(b, points, travel, hands, flexible, **settings):
    if len(points) < len(hands):
        raise Infeasible("fewer exposed contacts than planned pickups")
    used = points[: len(hands)]
    if flexible and travel in (N, S) and len(used) < len(points):
        b.tags.setdefault("hands", []).append((tuple(used), tuple(points)))
    for (x, y), hand in zip(used, hands, strict=True):
        filters = (hand.item,) if hand.item else ()
        b.arm(x, y, travel, hand.kind, *filters, quality=hand.quality, **settings)


def _arm_row(b, points, travel, rate, mode, cfg, *, loads=(), plan=None):
    kind, quality, num = hand_candidates(mode, rate, len(points), cfg, loads=loads)
    settings = release_settings(plan, loads[0][0], rate / num, cfg) if plan and mode == "extract" else {}
    flexible = cfg.flexible and mode in ("feed", "extract")
    _place_hands(b, points, travel, (Pickup(kind, quality),) * num, flexible, **settings)
    return num


def _towers(b, left, right, rows, phase, step=3):
    for y in rows:
        for x in range(left - 3 + phase, right + 5, step):
            b.beacon(x, y)


def buffer_tail(c):
    """Move a single discharge to a spur. The through belt crosses beneath its hand."""
    discharge = [t for t in c.outputs if "|" not in t.item]
    if c.kind != "row" or c.details.get("buffer") or len(discharge) != 1 or c.details["count"] < 2:
        raise Infeasible("row has no eligible tail")
    b = c.board
    t = discharge[0]
    x, y = c.details["centers"][-1], t.pin.y
    if any((i, y - 1) in b.occ for i in (x - 2, x - 1, x + 1, x + 2)):
        raise Infeasible("multiple discharge arms at tail")
    if not b.occ.get((x, y - 1), {}).get("name", "").endswith("inserter"):
        raise Infeasible("tail has no central hand")
    old = [b.occ[i, y] for i in range(x - 2, t.pin.x + 1)]
    b.remove(old)
    b.path((x - 2, y), (x - 2, y - 1), (x - 1, y - 1))
    b.tunnel((x - 1, y - 1), (x + 1, y - 1))
    b.reserved.add((x - 1, y))
    b.belt(x + 2, y - 1)
    b.path((x, y), (x + 2, y), (x + 2, y - 1))
    t.pin = Pin(x + 2, y - 1)
    c.details["buffer"] = (x, y - 1)


def prefer_points(xs, center):
    return sorted(xs, key=lambda x: (abs(x - center), x))


def _heated_contacts(streams, amounts):
    """Leave at least one heater site in reach of every hand between two solid faces."""
    from itertools import product

    choices = [combinations(xs, n) for xs, n in zip(streams, amounts, strict=True)]
    best = None
    for scheme in product(*choices):
        taken = set().union(*scheme)
        if any(x - 1 in taken and x + 1 in taken for x in taken):
            continue
        # A gap between pickups can carry a heat pipe across the input belt.
        adjacent = sum(x + 1 in taken for x in taken)
        if not adjacent:
            return scheme
        if best is None or adjacent < best[0]:
            best = adjacent, scheme
    if best is not None:
        return best[1]
    raise Infeasible("no heater access between face and belt")


def _row(p, item, rate, cfg, n, groups, flows, direct, phase, step):
    r = p.recipe(item)
    build = p.building(r)
    size = MACH[build]["size"]
    amount = rate / p.output(r, item)
    c = Cell("row")
    c.details = dict(
        recipe=r,
        item=item,
        rate=float(rate),
        count=n,
        chain=list(direct),
        tracks=[t.items for t in groups],
        phase=phase,
    )
    b = c.board
    b.tags["side_ports"] = cfg.side_ports
    output_fluid = item in FLUIDS
    # A solid co-product needs the south face even when the recipe takes no fluid.
    header = p.ingredients(r).keys() & FLUIDS
    if not header and not output_fluid:
        header = REC[r]["outputs"].keys() & FLUIDS
    if direct and (header or output_fluid or n > 1):
        raise Infeasible("outer face occupied")
    cold = p.surface in p.rules.data["heating"]
    gap = 3 if header and groups else int(cold)
    if cold and header and groups and cfg.feed_mode == "compact":
        # A heat pipe can pass a beacon between two fluid headers.
        gap += 1
    if direct:
        gap = 0
    pitch = size + gap
    left = -6 if direct else 0
    right = (n - 1) * pitch + size - 1 + (6 if len(direct) > 1 else 0)
    top = 1 if direct and size == 3 else 0
    low = top + size - 1
    iy, oy = top - 2, low + 2
    centers = [i * pitch + size // 2 for i in range(n)]
    c.details.update(centers=centers, shared=cfg.shared)
    machines = []
    d = N
    if header:
        # Reserve the north face for solid pickups. Fluid-only rows can use it for the header.
        port_side = next(side for fluid, _, side in ports(r, build, N) if fluid in header)
        d = ((W if groups else N) - port_side) % 16
    elif groups and output_fluid:
        port_side = next(side for _, _, side in ports(r, build, N))
        if port_side == N:
            d = S
    for cx in centers:
        cy = top + size // 2
        machines.append(b.machine(cx, cy, r, d, build, plan=p))
        for fluid, (dx, dy), side in ports(r, build, d):
            c.pipe(fluid, cx + dx, cy + dy)
    children = []
    for side, k in zip((-1, 1), direct):
        recipe = p.recipe(k)
        cx = -4 if side < 0 else size + 3
        child = b.machine(cx, 2, recipe, E if side < 0 else W, p.building(recipe), plan=p)
        needed = amount * p.ingredients(r)[k]
        children.append((child, recipe, needed / p.output(recipe, k)))
        for fluid, (dx, dy), _ in ports(recipe, child["name"], E if side < 0 else W):
            c.pipe(fluid, cx + dx, 2 + dy)
        ys = prefer_points(range(top, min(low + 1, 5)), 2)
        _arm_row(b, [(cx - 3 * side, yy) for yy in ys], E if side < 0 else W, needed, "direct", cfg)
    tower_rows = []
    if cfg.towers:
        tower_rows.append(iy - 2)
        if cfg.towers > 4:
            tower_rows.append(oy + 2)
    if not cfg.shared:
        _towers(b, left, right, tower_rows, 0, step)

    def est(m, recipe):
        if cfg.shared:
            return p.capacity(recipe, cfg.towers)
        return machines_per_second(b, m, recipe)

    safety = 1 + cfg.reserve
    cap = sum(est(m, r) for m in machines)
    if cap < amount * safety or any(est(m, z) < q * safety for m, z, q in children):
        raise Infeasible("craft capacity")
    c.details["capacity"] = float(cap * p.output(r, item))
    edge = (n - 1) * pitch + size - 1
    narrow = cfg.shared and (not direct or (len(groups) == 1 and len(groups[0].items) == 1))
    pickups = [plan_pickups(tuple((k, flows[k] / n) for k in t.items), size, cfg) for t in groups]
    counts = [len(hands) for hands, _ in pickups]
    c.details["pickup_utilization"] = max((load for _, load in pickups), default=0.0)
    windows = [(i * pitch, i * pitch + size - 1, *counts) for i in range(n)]
    exposed = input_tracks(
        c,
        groups,
        flows,
        0 if narrow else left,
        edge if cfg.shared else right,
        iy,
        phase,
        windows,
        cfg.feed_mode,
    )
    for i, cx in enumerate(centers):
        xs = range(i * pitch, i * pitch + size)
        positions = [prefer_points(set(xs) & available, cx) for available in exposed]
        if cold:
            positions = _heated_contacts(positions, counts)
        for (hands, _), available in zip(pickups, positions, strict=True):
            pts = [(xx, iy + 1) for xx in available]
            _place_hands(b, pts, S, hands, cfg.flexible)
        if not output_fluid:
            pts = [(xx, oy - 1) for xx in prefer_points(xs, cx)]
            _arm_row(b, pts, S, rate / n, "extract", cfg, loads=((item, rate / n),), plan=p)
    if not output_fluid:
        if cfg.shared:
            xs = [x for x, y in b.occ if y == oy - 1 and b.occ[x, y]["name"].endswith("inserter")]
            left, right = min(xs), max(xs)
        b.path((left, oy), (right + 1, oy))
        c.outlet(item, rate, Pin(right, oy))
    c.needs.append((r, amount, machines))
    c.needs.extend((z, q, [m]) for m, z, q in children)
    if cold:
        from fbg.placement.thermal import demand, reach

        for e in demand(b.entities, p.rules.data["heat_watts"]).values():
            if reach(e) <= b.occ.keys():
                raise Infeasible("no heater access inside row")
    return c


def chains(p, item, cfg):
    r = p.recipe(item)
    if not cfg.direct or item in FLUIDS or any(k in FLUIDS for k in p.ingredients(r)):
        return [()]
    leaves = []
    for k in p.ingredients(r):
        if not p.single_source(k):
            continue
        recipe = p.recipe(k)
        if p.building(recipe) == "foundry" and all(t in FLUIDS for t in p.ingredients(recipe)):
            leaves.append(k)
    return [t for i in range(min(2, len(leaves)), -1, -1) for t in combinations(leaves, i)]


def row_candidates(p, item, rate, cfg, only=None):
    """Enumerate direct subgraphs, lane assignments, beacon budgets and hand placements."""
    r = p.recipe(item)
    base = {k: rate * v / p.output(r, item) for k, v in p.ingredients(r).items() if k not in FLUIDS}
    nmin = max(
        1,
        ceil(rate * (1 + cfg.reserve) / (p.output(r, item) * p.capacity(r, min(10, cfg.towers + 2)))),
    )
    for direct in chains(p, item, cfg) if only is None else [only]:
        if direct and nmin > 1:
            continue
        flows = {k: q for k, q in base.items() if k not in direct}
        for groups in tracks(flows, p.raw, cfg.lane):
            for step in [3, 4, 6] if cfg.objective == "cost" and not cfg.shared else [3]:
                for n in range(nmin, 2 if direct else max(6, nmin * 3 + 4)):
                    found = False
                    for phase in range(4 if len(groups) > 1 else 1):
                        try:
                            cell = _row(p, item, rate, cfg, n, groups, flows, direct, phase, step)
                        except Infeasible:
                            continue
                        yield cell
                        found = True
                        break
                    if found:
                        break


def cost_cell(c, cfg):
    m = c.board.metrics()
    extra = sum(1 for p in c.inputs)
    score = {
        "area": m["area"] + extra * 40,
        "cost": m["counts"].get("beacon", 0) * 5 + m["machines"] * 8 + m["arms"] + extra * 7,
        "arms": m["arms"] + extra * 2.2,
        "inputs": m["area"] + extra * 55,
        "balanced": m["area"] + m["arms"] * 14 + extra * 70,
    }
    # With equal construction scores prefer enough pickup capacity for the planned reserve.
    risk = max(0.0, c.details["pickup_utilization"] * (1 + cfg.reserve) - 1)
    return score[cfg.objective], risk


def select_row(p, item, rate, cfg):
    from fbg.synthesis.perimeter import perimeter

    if cfg.feed_mode == "perimeter" and len(p.ingredients(p.recipe(item)).keys() - FLUIDS) >= 3:
        return perimeter(p, item, rate, cfg)
    if cfg.bridge:
        from fbg.synthesis.inline import options

        special = next(options(p, item, rate, cfg), None)
        if special is not None:
            return special
    candidates = list(row_candidates(p, item, rate, cfg))
    if not candidates:
        return perimeter(p, item, rate, cfg)
    return min(candidates, key=lambda c: cost_cell(c, cfg))
