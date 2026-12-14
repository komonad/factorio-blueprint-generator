"""Search a portfolio of local graph rewrites and physical placements."""

from __future__ import annotations

from collections import Counter
from dataclasses import dataclass, replace
from math import ceil, sqrt
from random import Random
from statistics import median

from fbg.board import move
from fbg.objectives import priorities
from fbg.placement.beacons import candidates, demands, headroom
from fbg.placement.floorplan import place
from fbg.placement.packing import core
from fbg.planning.model import RULES
from fbg.reports.metrics import direct_count, hardware, transport_length
from fbg.routing.router import RoutingError, route
from fbg.runtime import write_json
from fbg.solver.discharge import prepare
from fbg.synthesis.graph import Graph
from fbg.synthesis.motifs import alter, alternatives, kind


@dataclass
class Proposal:
    design: object
    floor: object
    strategy: object
    origin: str
    estimate: dict | None = None
    id: int = 0


def scores(job, metrics):
    """Rank drafts in tile equivalents. Acceptance uses final physical quantities."""
    m = metrics
    order = dict(priorities(job.optimize))
    wire_focus = any(
        k in order
        for k in (
            "wiring",
            "belts",
            "surface_belts",
            "belt_entities",
            "underground_pairs",
            "underground_ends",
            "pipes",
            "pipe_entities",
        )
    ) or job.objective in ("wiring", "underground", "entities")
    wire = m["minimum_belt_length"] + 0.50 * m["pipe_span"] + 13 * m["splitters"]
    cost = wire * (1.3 if wire_focus else 0.75)
    area_focus = job.objective in ("area", "occupancy") or "area" in order or "occupancy" in order
    cost += m["area"] * (0.72 if area_focus else 0.10)
    if "interface_width" in order:
        cost += m["height"] * 24
    cost += m["arms"] * (12 if "arms" in order or job.objective == "arms" else 4)
    cost -= m["direct"] * (3 if "direct" in order else 1)
    if "machines" in order or job.objective in ("cost", "machines"):
        cost += m["machines"] * 8
    cost += m["pressure"] * 1.25 + 65 * m["tight"]
    cost += max(0, m["pressure"] - 6 * m["links"]) * 2.1
    if job.objective == "area":
        cost = m["area"] + 0.025 * wire + 0.10 * m["pressure"] + 45 * m["tight"]
    return round(cost, 3)


def outline(g, ft, job):
    """Aspect-based row count using the physical span of every production core."""
    dims = [core(c) for c in g.cells if c.kind not in ("fork", "join", "goal")]
    pitch = median(h for _, _, w, h in dims) + 3
    area = sum((w + ft.gap) * max(pitch, h + 3) for _, _, w, h in dims)
    aspect = min(ft.aspect, job.constraints.get("max_aspect_ratio", ft.aspect))
    rows = max(1, round(sqrt(area / (pitch * pitch * aspect))))
    height = job.constraints.get("max_interface_width", job.max_interface)
    depth = job.constraints.get("max_depth", job.max_depth)
    if height:
        rows = min(rows, max(1, int((height - 2 * ft.border + 3) / pitch)))
    if depth:
        rows = max(rows, ceil(area / (pitch * depth)))
    return min(len(dims), rows)


def screen(job, g, draft, probe=True):
    """Reject unusable terminals, crowded tower footprints and impossible directions."""
    ft = draft.floor
    a = draft.strategy
    from fbg.placement.poles import Grid

    power = Grid.parse(job.power)
    b, w, h, links, fluids = place(g, ft, power=power)
    counts = b.metrics()
    from fbg.board import footprint, tiles
    from fbg.planning.model import MACH

    body = [t for e in b.entities if e["name"] in MACH for t in tiles(e)]
    if body:
        x_min, t, r, z = footprint(body)
        for key, n, override in (
            ("max_interface_width", z - t, job.max_interface),
            ("max_depth", r - x_min, job.max_depth),
        ):
            limit = job.constraints.get(key, override)
            if limit and n > limit:
                raise RoutingError(f"{key} machine span {n}>{limit}")
        ratio = job.constraints.get("max_aspect_ratio")
        if ratio and max((r - x_min) / h, (z - t) / (w - 2)) > ratio:
            raise RoutingError("machine span exceeds aspect limit")
    for value, key in ((counts["arms"], "max_arms"), (counts["machines"], "max_machines")):
        limit = job.constraints.get(key)
        if limit is not None and value > limit:
            raise RoutingError(f"{key} {value}>{limit}")
    groups = demands(g, b) if g.cfg.shared else []
    cold = g.p.surface in g.p.rules.data["heating"]
    if a.joint_power or cold:
        from fbg.routing.router import approaches

        blocked, _ = approaches(b, links, w, h, turns=a.turns)
    else:
        blocked = {p for e in links for p in (move(e.a.at(), e.a.d), move(e.b.at(), e.b.d, -1))}
    if cold:
        from fbg.placement.heating import screen as screen_heat

        screen_heat(b, g.p.rules.data["heat_watts"], blocked, w)
    if power.aligned and not b.tags.get("grid"):
        from fbg.placement.grid import grid, install

        stations = grid(b, w, h, blocked, [], power=power)
        install(b, stations, power)
    cover = candidates(groups, b, (0, 0, w, h), blocked)
    limits = headroom(groups, cover)
    tight = sum(v["ratio"] < 1 + a.margin for v in limits)
    worst = min(limits, key=lambda v: v["ratio"], default=None)
    if worst and worst["ratio"] < 0.99999:
        i = worst["cell"]
        error = RoutingError(f"coverage bound {worst['recipe']} {worst['ratio']:.3f}")
        error.focus = i
        raise error
    lower = 0
    by_material = Counter()
    for link in links:
        length = max(0, abs(link.a.x - link.b.x) + abs(link.a.y - link.b.y) - 1)
        lower += length
        by_material[link.item] += length
    span = 0
    for pts in fluids.values():
        span += sum(max(axis) - min(axis) for axis in zip(*pts))
    pressure = 0
    if probe and links:
        try:
            route(
                b,
                w,
                h,
                links,
                fluids,
                rounds=1,
                compact=g.cfg.compact,
                seed=ft.seed,
                turns=a.turns,
                express=a.express,
                lock=a.lock,
            )
        except RoutingError as err:
            if err.conflicts is None:
                raise
            pressure = err.conflicts
        else:
            # An uncongested solve materializes the links. The estimate uses only local belts.
            b, *_ = place(g, ft, power=power)
    m = dict(
        width=w,
        height=h,
        area=(w - 2) * h,
        arms=counts["arms"],
        machines=counts["machines"],
        direct=direct_count(b),
        pressure=pressure,
        tight=tight,
        splitters=hardware(counts["counts"])["splitters"],
        minimum_belt_length=lower + transport_length(b)[0],
        pipe_span=span,
        links=len(links),
        longest_materials=by_material.most_common(5),
        motifs=dict(Counter(kind(c) for c in g.cells)),
        through=b.tags.get("cascades", 0),
    )
    m["score"] = scores(job, m)
    interface = job.constraints.get("max_interface_width", job.max_interface)
    if interface:
        m["score"] += 4 * w * max(0, h - interface)
    draft.estimate = m
    return draft


class Explorer:
    def __init__(self, job, plan, memo, path):
        self.job = job
        self.plan = plan
        self.memo = memo
        self.path = path
        self.rng = Random(job.seed)
        self.count = sum(ceil(rate / plan.capacity(k, 8)) for k, rate in plan.runs.items())
        self.large = self.count >= 48
        self.aligned = job.power.get("aligned") is True or job.power.get("alignment") == "strict"
        self.adaptive = job.power.get("alignment") == "adaptive"
        self.frozen = bool(job.design or job.floor or job.allocation)
        self.pending = []
        self.revisions = []
        self.history = []
        self.reasons = Counter()
        self.tried = set()
        self.last = None
        self.repairs = []
        self.draw = 0
        self.seen = set()

    def graph(self, cfg):
        if cfg not in self.memo:
            graph = Graph(self.plan, cfg, strict=self.job.strict).lower()
            if self.job.discharge == "adaptive":
                prepare(graph)
            self.memo[cfg] = graph
        return self.memo[cfg]

    def fresh(self):
        from fbg.search import settings

        j = self.job
        i = self.draw
        self.draw += 1
        r = self.rng
        cfg, ft, a = settings(j, i if not self.large else 0, self.plan)
        if not self.large:
            if i:
                ft = replace(ft, exchange=r.choice([0.8, 1.0, 0]), through=bool(i % 2))
            return Proposal(cfg, ft, replace(a, belt_price=65, negotiate=True), "sample")
        if self.aligned:
            return self.aligned_sample(cfg, ft, a)
        # Vary the fan-out of high-throughput sources separately from the number of
        # direct leaf producers. A smaller graph can force much longer cross-links.
        lean = r.random() < 0.85
        separate = lean or r.random() < 0.6
        cfg = replace(
            cfg,
            fan_pitch=1 + RULES["belts"]["turbo"]["reach"],
            split_feeds=True,
            pool_capacity=i % 3 != 1,
            pair_bus=i % 4 != 2,
            independent_feeds=i % 5 != 4,
            serial_feeds=True,
            paired_pickups=i % 3 == 1,
            casters=r.choice([0, 0, 0, 0, 1]),
            individual=separate,
            opposed=r.choice([1, 1, 1, 2]),
            outlets=r.choice([4, 5, 5, 6]),
            bulk_outlets=r.choice([5, 6, 6]),
        )
        if j.objective == "area":
            cfg = replace(
                cfg,
                individual=True,
                open_cores=i % 5 == 0,
                recessed_feeds=True,
                paired_pickups=False,
                serial_feeds=True,
                pool_capacity=True,
                bridge=cfg.bridge if i % 4 == 3 else 0,
                islands=i % 4 == 1,
                star_pitch=r.choice([9, 9, 10, 11]),
                casters=r.choice([0, 0, 2, 3]),
                reserve=r.choice([0.04, 0.06, 0.06, 0.08]),
                objective=r.choice(["arms", "area"]),
                feed_mode=r.choice(["compact", "counter", "counter", "forward"]),
            )
        if self.adaptive:
            from fbg.placement.poles import Grid

            equipment = Grid.parse(j.power)
            cfg = replace(
                cfg,
                open_cores=True,
                towers=r.choice([6, 7, 7, 8]),
                fan_pitch=min(20, max(12, cfg.fan_pitch + equipment.size - 1 + i % 2)),
                star_pitch=r.choice([9, 10, 10]),
                paired_pickups=i % 3 != 0,
            )
        graph = self.graph(cfg)
        from fbg.routing.matching import reset

        reset(graph)
        focus = dict(priorities(j.optimize))
        narrow = "interface_width" in focus
        aspect = r.uniform(2.65, 3.45) if narrow else r.uniform(2.0, 3.35)
        if "max_aspect_ratio" in j.constraints:
            cap = j.constraints["max_aspect_ratio"]
            aspect = r.uniform(max(1.0, cap * 0.8), cap)
        gap = r.choice([3, 3, 3, 4, 4]) if lean else r.choice([4, 5])
        ft = replace(ft, gap=gap, aspect=aspect)
        rows = outline(graph, ft, j)
        if j.objective == "area":
            ft = replace(ft, gap=r.choice([2, 3, 3, 3]))
            from fbg.planning.area import strip_counts

            interface = j.constraints.get("max_interface_width", j.max_interface)
            depth = j.constraints.get("max_depth", j.max_depth)
            counts = strip_counts(graph, ft, interface=interface, depth=depth)
            preferred = 3 if interface or depth else 7
            rows = counts[(i // 6) % len(counts)] if i % 6 == 0 else r.choice(counts[:preferred])
        elif "max_aspect_ratio" in j.constraints and not j.max_depth:
            rows = max(1, rows + r.choice([0, 0, 0, 1]))
        # Allow compacting each face independently. A full band carries both
        # sides' towers where the vertical intervals of the two strips intersect.
        margin = ft.border
        crop = (0, r.randrange(margin), margin + r.choice([0, 1, 1, 2]), r.randrange(1, margin + 1))
        ft = replace(
            ft,
            rows=rows,
            seed=r.getrandbits(29),
            rounds=175,
            anneal=max(26000, len(graph.cells) * 890),
            restarts=3,
            trim=r.choice([2, 4, 6]),
            exchange=r.choice([0.80, 0.85, 0.92, 1.0]),
            regional=r.random() < 0.92,
            intake=r.uniform(0.48, 0.83),
            inset=r.uniform(0.30, 0.56),
            inventory=r.random() < 0.15,
            through=r.choice([True, "full", "full", "full", False]),
            rebalance=r.choice([0.0, 0.18]),
            escape=2,
            source_capacity=r.choice([204, 210, 222]),
            source_saving=r.choice([4, 9, 14]),
            inlet_reserve=r.choice([0.015, 0.025, 0.05]) if "splitters" in focus else None,
            balance_ports=True,
            residual=("tight", "all", "tight", "all")[i % 4],
            collect=i % 4 != 3,
            spines=r.choice([0.5, 0.85, 1.2]),
            compact_sinks=True,
            crop=crop,
            bundle=0 if separate else r.choice([16, 24, 30]),
            trunk=r.choice([14, 17, 22]),
        )
        if j.objective == "area" and not self.adaptive:
            ft = replace(
                ft,
                trim=r.choice([2, 4, 5, 6, 7]),
                interlock=i % 5 == 2,
                crop=(0, r.randrange(2), margin + r.randrange(3), r.randrange(3)),
                through="full",
                restarts=2,
                anneal=max(25000, len(graph.cells) * 430),
                spines=r.choice([0, 0.5, 0.85]),
                residual="tight",
                collect=True,
                inventory=False,
            )
        if self.adaptive:
            border = r.choice([3, 4, 4, 5])
            ft = replace(
                ft,
                align=False,
                stitch=False,
                aisle=r.choice([3, 4, 4, 4, 5]),
                border=border,
                rows=outline(graph, ft, j),
                grid_freedom=2,
                crop=(0, 0, border, 0),
                inventory=False,
            )
        a = replace(
            a,
            margin=0.018,
            bend_price=46,
            early_bend=11,
            exchanges=3,
            price=550,
            share=0.40,
            nodes=1,
            repairs=1,
            relocate=2,
            service=True,
            simplify=4,
            reserve_power=3 if self.adaptive else 7,
            negotiate=True,
            pre_seconds=10,
            post_seconds=12,
            previews=1,
            pipe_passes=4,
            legalize=True,
            belt_price=62,
            extra_pairs=16,
        )
        if j.objective == "area":
            a = replace(
                a,
                previews=0,
                archive=22,
                guard_capacity=True,
                relocate=1,
                reserve_power=r.choice([4, 6, 8]),
                joint_power=i % 3 == 0,
                margin=0.014,
                pre_seconds=7,
                post_seconds=8,
            )
        return Proposal(cfg, ft, a, "sample")

    def aligned_sample(self, cfg, ft, a):
        from fbg.placement.poles import Grid
        from fbg.routing.matching import reset

        grid = Grid.parse(self.job.power)
        r = self.rng
        # A strip gap needs a tower and space for the chosen pole footprint.
        channel = 3 + grid.size
        cfg = replace(
            cfg,
            casters=r.choice([0, 0, 2]),
            fan_pitch=r.choice([12, 12, 13, 14]),
            split_feeds=True,
            serial_feeds=True,
            open_cores=True,
            paired_pickups=r.choice([True, False]),
            outlets=5,
            bulk_outlets=6,
            individual=True,
            opposed=r.choice([1, 2]),
            star_pitch=r.choice([9, 10, 10, 11]),
            towers=r.choice([7, 8, 8]),
        )
        g = self.graph(cfg)
        reset(g)
        ft = replace(
            ft,
            gap=r.choice([3, 4, 5]),
            aisle=r.choice([channel - 1, channel, channel, channel + 1]),
            aspect=3.0,
            border=channel,
            stitch=False,
        )
        nominal = outline(g, ft, self.job)
        rows = max(1, r.choice([nominal - 1, nominal, nominal, nominal + 1]))
        ft = replace(
            ft,
            rows=rows,
            seed=r.getrandbits(29),
            rounds=170,
            anneal=max(20000, len(g.cells) * 565),
            restarts=2,
            exchange=0.86,
            regional=r.choice([True, True, False]),
            inset=r.uniform(0.28, 0.55),
            inventory=False,
            through="full",
            balance_ports=True,
            residual="tight",
            rebalance=0.18,
            escape=2,
            source_capacity=210,
            source_saving=10,
            compact_sinks=True,
            crop=(0, 0, ft.border, 0),
            trim=2,
        )
        a = replace(
            a,
            margin=0.016,
            bend_price=12,
            price=780,
            share=0.41,
            nodes=1,
            repairs=2,
            relocate=2,
            negotiate=True,
            pre_seconds=14,
            post_seconds=14,
            pipe_passes=4,
            legalize=True,
            belt_price=62,
            extra_pairs=14,
        )
        return Proposal(cfg, ft, a, "aligned axes")

    def rewrite(self, draft, g, c, reason):
        edits = list(alternatives(g, c))
        if not edits:
            return
        design = self.rng.choice(edits)
        if len(design.choices) > 4:
            return
        self.revisions.append(Proposal(design, draft.floor, draft.strategy, reason))

    def feedback(self, attempt):
        if self.frozen or self.last is None:
            return
        old = self.last
        g = self.graph(old.design)
        status = attempt.get("status")
        if status == "below target":
            missing = {tuple(r["consumer"]) for r in attempt["tests"][-1].get("shortages", ())}
            revised = old.design
            for c in g.cells:
                switch = c.details.get("switch")
                if switch:
                    x, y = switch["consumer"]
                    if (x + c.x, y + c.y) in missing:
                        revised = alter(revised, c.details["item"], switches=False)
            if revised != old.design:
                self.repairs.append(Proposal(revised, old.floor, old.strategy, "buffer shortage"))
            # A deficit can originate upstream. Inspect the measured lane first.
            evidence = attempt["tests"][-1].get("diagnosis", {})
            slow = {o["item"] for o in attempt["tests"][-1]["lanes"] if any(o["misses"])}
            slow.update(t["output"] for t in evidence.get("outlets", ()))
            if old.origin != "material shortage":
                from fbg.synthesis.motifs import policy

                branches = set()
                for issue in evidence.get("shortages", ()):
                    step = issue["path"][-1]
                    product = step["product"]
                    if product in branches:
                        continue
                    branches.add(product)
                    # A counterflow pair has no free exit for the remainder
                    # of a pickup belt. A parallel pair can feed another row.
                    cfg = policy(old.design, product)
                    if step["cell"] < len(g.cells) and kind(g.cells[step["cell"]]) in ("row", "perimeter"):
                        # Long ingredient waits can limit a machine below its beacon capacity.
                        # Reserve more pickup time only on that product's machines.
                        duty = next((v for v in (0.76, 0.64) if v < cfg.hand_use), None)
                        if duty is not None:
                            design = alter(old.design, product, hand_use=duty)
                            self.repairs.append(
                                Proposal(design, old.floor, old.strategy, "pickup capacity")
                            )
                    if cfg.feed_mode == "counter":
                        design = alter(old.design, product, feed_mode="compact")
                        floor = replace(old.floor, collect=True, residual="tight", through="full")
                        self.repairs.append(Proposal(design, floor, old.strategy, "material shortage"))
                    if step["cell"] < len(g.cells):
                        self.rewrite(old, g, g.cells[step["cell"]], "upstream shortage")
            # Keep the entire floor intact while trying an alternative
            # intake fan-out before changing production cells.
            if slow and self.large and old.origin not in ("feeder rebalance", "buffer shortage"):
                ft = old.floor
                risky = any(
                    v.get("paired_bias") or v.get("assignment_deficit")
                    for v in attempt.get("supply", {}).values()
                )
                raw_wait = any(
                    t["item"] in self.plan.raw for t in attempt["tests"][-1].get("ingredient_waits", ())
                )
                if risky or raw_wait or not missing:
                    revised = replace(
                        ft,
                        through=True if ft.through == "full" else "full",
                        balance_ports=not ft.balance_ports,
                        source_capacity=220 if ft.source_capacity < 215 else 205,
                        source_saving=3 if ft.source_saving > 5 else 12,
                        inlet_reserve=None if ft.inlet_reserve else 0.04,
                        residual="off" if ft.residual != "off" and raw_wait else "all",
                    )
                    self.repairs.append(Proposal(old.design, revised, old.strategy, "feeder rebalance"))
            for c in g.cells:
                if any(t.item in slow for t in c.outputs):
                    self.rewrite(old, g, c, "measured deficit")
        if status == "infeasible":
            sites = attempt.get("conflict_sites", ())
            if sites:

                def distance(c):
                    x, y, u, v = c.bounds()
                    return min(
                        max(x + c.x - a, 0, a - u - c.x) + max(y + c.y - b, 0, b - v - c.y)
                        for a, b in sites
                    )

                nearby = sorted((c for c in g.cells if c.needs), key=distance)
                if (
                    nearby
                    and len(old.floor.repair) < 2
                    and str(attempt.get("reason", "")).startswith("tower coverage")
                ):
                    revised = replace(old.floor, repair=(*old.floor.repair, nearby[0].index))
                    self.repairs.append(
                        Proposal(old.design, revised, old.strategy, "local tower clearance")
                    )
                for c in nearby[:2]:
                    self.rewrite(old, g, c, "resource conflict")
                if not self.large and old.origin != "independent terminals":
                    # Parallel side loads can compete for the same escape tile.
                    # Change the contact face before spending more attempts on this footprint.
                    crowded = next((c for c in nearby if kind(c) == "row" and len(c.inputs) >= 3), None)
                    if crowded is not None:
                        item = crowded.details["item"]
                        n = len(crowded.inputs)
                        design = alter(old.design, item, feed_mode="perimeter", hand_use=0.76)
                        floor = replace(
                            old.floor,
                            gap=max(old.floor.gap, n + 2),
                            border=max(old.floor.border, n + 1),
                            aisle=max(old.floor.aisle, n + 3),
                            aspect=1.3,
                            anneal=max(old.floor.anneal, 20000),
                        )
                        if design != old.design:
                            self.repairs.append(
                                Proposal(design, floor, old.strategy, "independent terminals")
                            )
            if self.job.objective == "area" and old.origin != "route alternatives":
                reason = str(attempt.get("reason", ""))
                if reason.startswith("conflicts ") and int(reason.split()[1]) <= 3:
                    new = replace(
                        old.strategy,
                        previews=1,
                        price=round(old.strategy.price * 1.2),
                        repairs=2,
                        reserve_power=old.strategy.reserve_power + 4,
                    )
                    self.repairs.append(Proposal(old.design, old.floor, new, "route alternatives"))
            # Rebuild the geometry around a congested arrangement.
            f = old.floor
            relaxed = replace(
                f, gap=min(6, f.gap + 1), crop=(0, 0, max(0, f.crop[2] - 1), 0), through=not f.through
            )
            self.revisions.append(Proposal(old.design, relaxed, old.strategy, "extra clearance"))
        else:
            by_item = old.estimate["longest_materials"]
            for item, cost in by_item:
                producers = [
                    c
                    for c in g.cells
                    if any(t.item == item for t in c.outputs) and c.kind not in ("fork", "join")
                ]
                if producers:
                    self.rewrite(old, g, max(producers, key=lambda c: len(c.outputs)), "wire cost")
                    break
            f = old.floor
            if self.job.objective == "area" and status in ("verified", "unverified"):
                from fbg.planning.area import contractions

                for ft in contractions(f):
                    self.revisions.append(Proposal(old.design, ft, old.strategy, "smaller rectangle"))
            elif self.large and self.job.objective != "area":
                height = old.estimate["height"]
                n = 1 if height * height * 3 < old.estimate["area"] else -1
                ft = replace(f, rows=max(1, f.rows + n), inset=self.rng.uniform(0.23, 0.57))
                self.revisions.append(Proposal(old.design, ft, old.strategy, "aspect ratio"))

    def fill(self, n):
        limit = max(n * 12, 24) if self.large else max(10, n * 4)
        if self.aligned and self.large:
            limit = max(48, 32 * n)
        stop = len(self.pending) + n
        for _ in range(limit):
            proposal = None
            try:
                if self.revisions and self.rng.random() < 0.5:
                    proposal = self.revisions.pop(self.rng.randrange(len(self.revisions)))
                else:
                    proposal = self.fresh()
                key = (proposal.design, repr(proposal.floor))
                if key in self.seen:
                    continue
                self.seen.add(key)
                graph = self.graph(proposal.design)
                screen(self.job, graph, proposal, self.large)
            except (ValueError, ArithmeticError) as ex:
                self.reasons[" ".join(str(ex).split()[:2])] += 1
                if proposal is not None and hasattr(ex, "focus") and proposal.origin == "sample":
                    self.rewrite(proposal, graph, graph.cells[ex.focus], "coverage bound")
                    if self.job.objective == "area" and not proposal.floor.repair:
                        repair = replace(proposal.floor, repair=(ex.focus,))
                        self.revisions.append(
                            Proposal(proposal.design, repair, proposal.strategy, "local tower clearance")
                        )
                continue
            m = proposal.estimate
            unique = tuple(
                m[k]
                for k in ("width", "height", "minimum_belt_length", "links", "arms", "direct", "pressure")
            )
            if unique in self.tried:
                continue
            self.tried.add(unique)
            self.pending.append(proposal)
            proposal.id = len(self.history) + 1
            self.history.append(
                dict(
                    id=proposal.id,
                    origin=proposal.origin,
                    estimate=m,
                    changes=proposal.design.choices,
                    seed=proposal.floor.seed,
                )
            )
            if len(self.pending) >= stop:
                break
        self.pending.sort(key=lambda v: v.estimate["score"])
        self.save()

    def save(self):
        write_json(
            self.path, dict(discarded=dict(self.reasons), screened=len(self.seen), proposals=self.history)
        )

    def next(self, i):
        if self.frozen:
            from fbg.search import settings

            return Proposal(*settings(self.job, i, self.plan), "explicit")
        while self.repairs:
            fix = self.repairs.pop(0)
            try:
                screen(self.job, self.graph(fix.design), fix, self.large)
            except (ValueError, ArithmeticError):
                self.revisions.append(replace(fix, floor=replace(fix.floor, seed=self.rng.getrandbits(29))))
                continue
            fix.id = len(self.history) + 1
            self.history.append(
                dict(
                    id=fix.id,
                    origin=fix.origin,
                    estimate=fix.estimate,
                    changes=fix.design.choices,
                    seed=fix.floor.seed,
                    trial=i + 1,
                )
            )
            self.last = fix
            self.save()
            return fix
        if not self.pending:
            self.fill(min(3 if self.aligned else 5 if self.large else 3, self.job.attempts - i))
        elif self.revisions and (i % 2 or len(self.pending) < 2):
            self.fill(1)
        if not self.pending:
            self.last = None
            from fbg.search import settings

            return Proposal(*settings(self.job, i, self.plan), "unscreened")
        self.last = self.pending.pop(0)
        self.history[self.last.id - 1]["trial"] = i + 1
        self.save()
        return self.last
