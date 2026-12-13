"""Discrete beacon placement with a separate throughput constraint per production group."""

from __future__ import annotations

from collections import defaultdict
from dataclasses import dataclass
from math import ceil, floor

from fbg.placement.poles import DEFAULT
from fbg.planning.model import MACH, installed_rate


@dataclass
class Demand:
    recipe: str
    rate: float
    machines: list
    cell: int = -1
    fixed: tuple = ()
    coupled: tuple = ()
    recipes: tuple = ()
    weights: tuple = ()
    pools: tuple = ()
    packet: float = 0.0
    upstream: tuple[int, ...] = ()

    def required_packets(self):
        return ceil(self.rate / self.packet - 1e-9)

    def stages(self):
        for producer, consumers, scale in self.coupled:
            yield (((producer,), scale), (consumers, 1.0))
        yield from self.pools

    def total(self, work):
        if not (self.coupled or self.pools):
            return sum(work)
        return sum(
            min(sum(work[i] for i in ids) * scale for ids, scale in group) for group in self.stages()
        )

    def share(self, j):
        return self.weights[j] if self.weights else 1.0

    def existing(self, j):
        return self.fixed[j] if self.fixed else 0


def release_quantum(g, cell, recipe):
    """Return the base crafts represented by one stack at a strict partial outlet."""
    item = cell.details.get("item")
    if not getattr(g, "strict", False) or item in g.p.rules.fluids:
        return 0.0
    target = g.p.outlets().get(item)
    if target is None:
        return 0.0
    if item not in g.p.rules.recipes[recipe]["outputs"] or target >= g.p.rules.belt_rate(item):
        return 0.0
    stack = min(g.p.rules.max_stack, g.p.rules.data["stack_sizes"].get(item, g.p.rules.max_stack))
    return float(stack / g.p.output(recipe, item))


def demands(g, b):
    result = []
    fixed = [(e["position"]["x"], e["position"]["y"]) for e in b.entities if e["name"] == "beacon"]
    for c in g.cells:
        start = len(result)
        for recipe, q, group in c.needs:
            machines = [
                b.occ[c.x + floor(e["position"]["x"]), c.y + floor(e["position"]["y"])] for e in group
            ]
            counts = tuple(
                sum(
                    max(abs(x - e["position"]["x"]), abs(y - e["position"]["y"]))
                    <= MACH[e["name"]]["size"] / 2 + 4
                    for x, y in fixed
                )
                for e in machines
            )
            result.append(
                Demand(recipe, float(q), machines, c.index, counts, packet=release_quantum(g, c, recipe))
            )
            for k, (rate, ids) in enumerate(c.details.get("subsets", ())):
                weights = tuple(c.details["shares"][k]) if "shares" in c.details else ()
                result.append(
                    Demand(
                        recipe,
                        rate,
                        [machines[i] for i in ids],
                        c.index,
                        tuple(counts[i] for i in ids),
                        weights=weights,
                    )
                )
        if c.details.get("flow_groups") and getattr(g.cfg, "pool_capacity", False):
            members = result[start:]
            del result[start:]
            units = []
            fixed_counts = []
            recipes = []
            pools = []
            total = 0.0
            # A directly fed machine can only consume the output of its own suppliers.
            # Independent production groups can trade capacity on the shared outlet.
            for group in c.details["flow_groups"]:
                target = members[group[0]].rate
                total += target
                stages = []
                for idx in group:
                    d = members[idx]
                    offset = len(units)
                    units.extend(d.machines)
                    fixed_counts.extend(d.fixed)
                    recipes.extend([d.recipe] * len(d.machines))
                    stages.append((tuple(range(offset, len(units))), target / d.rate))
                pools.append(tuple(stages))
            result.append(
                Demand(
                    c.details["recipe"],
                    total,
                    units,
                    c.index,
                    tuple(fixed_counts),
                    recipes=tuple(recipes),
                    pools=tuple(pools),
                )
            )
        elif c.details.get("bridge"):
            blocks = result[start:]
            del result[start:]
            units = []
            base = []
            recipes = []
            coupled = []
            target = 0.0
            for p, a in zip(blocks[::2], blocks[1::2], strict=True):
                offset = len(units)
                for d in (p, a):
                    units.extend(d.machines)
                    base.extend(d.fixed)
                    recipes.extend([d.recipe] * len(d.machines))
                coupled.append((offset, tuple(range(offset + 1, len(units))), a.rate / p.rate))
                target += a.rate
            result.append(
                Demand(
                    c.details["recipe"], target, units, c.index, tuple(base), tuple(coupled), tuple(recipes)
                )
            )
    match_dedicated_feeds(g, result)
    return result


def match_dedicated_feeds(graph, groups):
    """Link a guarded consumer to the production group that drains its sole outlet."""
    main = {}
    for i, group in enumerate(groups):
        main.setdefault(group.cell, i)
    cells = {c.index: c for c in graph.cells}
    for src, dst in getattr(graph, "edges", ()):
        if src.owner not in main or dst.owner not in main:
            continue
        producer, consumer = cells[src.owner], cells[dst.owner]
        if not producer.details.get("switch") or len(producer.outputs) != 1:
            continue
        if sum(p.item == src.item for p in consumer.inputs) != 1:
            continue
        i = main[src.owner]
        supply, drain = groups[i], groups[main[dst.owner]]
        if len(supply.machines) != 1 or src.item not in graph.p.ingredients(drain.recipe):
            continue
        # The common edge rate cancels when both sides are divided by their planned craft rates.
        drain.upstream += (i,)


def zone(x, y):
    return [(x + i, y + j) for i in (-1, 0, 1) for j in (-1, 0, 1)]


def candidates(groups, b, rect, exclude):
    x0, y0, x1, y1 = rect
    occupied = set(b.occ) | b.reserved | set(exclude)
    closed = set()
    for x, y in occupied:
        closed.update(zone(x, y))
    coverage = defaultdict(list)
    for i, d in enumerate(groups):
        for j, e in enumerate(d.machines):
            k = MACH[e["name"]]["size"] / 2 + 4
            x, y = e["position"]["x"], e["position"]["y"]
            for u in range(max(x0 + 1, ceil(x - k - 0.5)), min(x1 - 1, floor(x + k - 0.5) + 1)):
                for v in range(max(y0 + 1, ceil(y - k - 0.5)), min(y1 - 1, floor(y + k - 0.5) + 1)):
                    if (u, v) not in closed:
                        coverage[u, v].append((i, j))
    return coverage


def independent_limit(points):
    """Upper bound from disjoint covers by 3x3 cliques of candidate centers."""
    if not points:
        return 0
    bound = len(points)
    for axis in (0, 1):
        for sign in (1, -1):
            bands = []
            edge = -(10**9)
            for u, v in sorted((sign * p[axis], p[1 - axis]) for p in points):
                if u > edge:
                    edge = u + 2
                    bands.append([])
                bands[-1].append(v)
            n = 0
            for band in bands:
                end = -(10**9)
                for value in sorted(band):
                    if value > end:
                        n += 1
                        end = value + 2
            bound = min(n, bound)
    return bound


def headroom(groups, coverage):
    """Optimistic rates with every machine allowed its own beacon packing."""
    spots = defaultdict(list)
    for pt, incidents in coverage.items():
        for pair in incidents:
            spots[pair].append(pt)
    capped = defaultdict(list)
    from fbg.planning.model import RULES

    profile = len(RULES["beacon"]["profile"])
    for (i, j), centers in spots.items():
        number = min(profile - groups[i].existing(j), independent_limit(centers))
        for n in range(number):
            capped[n].append((i, j))
    return capacities(groups, capped, capped)


def mandatory_tiles(groups, coverage, anchors):
    """Tiles whose loss violates a capacity bound even with independent tower packing.

    Only tiles in the incumbent's pads need testing. Non-overlap between
    different recipients is deliberately relaxed, so a successful bound
    still requires joint allocation.
    """
    from fbg.planning.model import RULES

    options = defaultdict(list)
    tested = defaultdict(set)
    for center, links in coverage.items():
        for pair in links:
            options[pair].append(center)
    for center in anchors:
        for i, j in coverage[center]:
            tested[i].update(zone(*center))
    result = set()
    for i, points in tested.items():
        d = groups[i]
        base = []
        losses = defaultdict(list)
        for j, e in enumerate(d.machines):
            spots = options[i, j]

            def output(n):
                name = d.recipes[j] if d.recipes else d.recipe
                return d.share(j) * float(installed_rate(name, n + d.existing(j), e))

            upper = min(len(RULES["beacon"]["profile"]) - d.existing(j), independent_limit(spots))
            base.append(output(upper))
            by_mask = defaultdict(set)
            for x, y in spots:
                by_mask[x, y] = set(zone(x, y)) & points
            impacted = defaultdict(list)
            for p, tiles in by_mask.items():
                for t in tiles:
                    impacted[t].append(p)
            cache = {}
            for t, mask in impacted.items():
                key = tuple(mask)
                if key not in cache:
                    available = [p for p in spots if p not in mask]
                    cache[key] = min(upper, independent_limit(available))
                if cache[key] < upper:
                    losses[t].append((j, output(cache[key])))
        if d.total(base) < d.rate * 0.99999:
            continue
        for t, edits in losses.items():
            values = base.copy()
            for j, amount in edits:
                values[j] = amount
            if d.total(values) < d.rate * 0.99999:
                result.add(t)
    return result


def preferences(groups, coverage, share):
    """Reward sites reaching the working faces of machines on both sides."""
    if not share:
        return {}
    costs = {}
    for (u, v), incidents in coverage.items():
        ys = []
        for i, j in incidents:
            m = groups[i].machines[j]
            ys.append(m["position"]["y"] - v - 0.5)
        shared = min(ys) <= -3 and max(ys) >= 3
        costs[u, v] = -share * (0.74 * shared + 0.26 * min(len(ys), 8) / 8)
    return costs


def capacities(groups, coverage, positions, margin=0):
    count = defaultdict(int)
    for p in positions:
        for k in coverage[p]:
            count[k] += 1
    result = []
    for i, d in enumerate(groups):
        towers = [count[i, j] + d.existing(j) for j in range(len(d.machines))]
        work = [
            d.share(j) * float(installed_rate(d.recipes[j] if d.recipes else d.recipe, t, e))
            for j, (t, e) in enumerate(zip(towers, d.machines))
        ]
        rate = d.total(work)
        batches = {}
        if d.packet:
            whole = sum(floor(v / d.packet + 1e-9) for v in work)
            batches = dict(
                packet_crafts=d.packet, whole_packets=whole, required_packets=d.required_packets()
            )
        result.append(
            dict(
                cell=d.cell,
                recipe=d.recipe,
                target=d.rate,
                capacity=rate,
                ratio=rate / d.rate,
                beacons=towers,
                slack=rate - d.rate * (1 + margin),
                **batches,
            )
        )
    for d, row in zip(groups, result, strict=True):
        if d.upstream:
            row["feed_ratio"] = max(result[i]["ratio"] for i in d.upstream)
            row["backpressure"] = row["feed_ratio"] > row["ratio"] + 1e-8
    return result


def vulnerable(groups, coverage, positions, margin):
    """Measure how much capacity disappears if a routed line takes a particular site."""
    planned = capacities(groups, coverage, positions)
    vital = set()
    for p in positions:
        for i in {i for i, j in coverage[p]}:
            d = groups[i]
            towers = planned[i]["beacons"].copy()
            for k, j in coverage[p]:
                if k == i:
                    towers[j] -= 1
            work = [
                d.share(j) * float(installed_rate(d.recipes[j] if d.recipes else d.recipe, t, e))
                for j, (t, e) in enumerate(zip(towers, d.machines))
            ]
            rate = d.total(work)
            if rate < d.rate * (1 + margin):
                vital.add(p)
                break
    return vital


def solve(
    groups,
    coverage,
    margin=0,
    *,
    seconds=3,
    costs=None,
    gap=0.025,
    single=False,
    nodes=0,
    cuts=(),
    power=(),
    grid=DEFAULT,
    service=False,
    approaches=(),
):
    """Select disjoint squares. Speed increments are the concave envelope at integer counts."""
    import numpy as np
    from scipy.optimize import Bounds, LinearConstraint, milp
    from scipy.sparse import coo_matrix

    values, binary, bounds = [], [], []
    rows, cols, coeff, rhs = [], [], [], []

    def var(cost, integer=0, upper=1.0):
        values.append(cost)
        binary.append(integer)
        bounds.append(upper)
        return len(values) - 1

    def le(terms, high):
        for k, v in terms:
            rows.append(len(rhs))
            cols.append(k)
            coeff.append(v)
        rhs.append(high)

    def match_feed(upstream, sink, pieces, base):
        # An upper bound on the producer's speed would let the solver hide oversupply.
        # Select its actual beacon count, including coverage shared with other groups.
        from fbg.planning.model import RULES

        source = groups[upstream]
        m = source.machines[0]
        incident = incidents[upstream, 0]
        fixed = source.existing(0)
        maximum = min(len(RULES["beacon"]["profile"]) - fixed, len(incident))
        speed = [
            sink.rate * float(installed_rate(source.recipe, fixed + n, m)) / source.rate
            for n in range(maximum + 1)
        ]
        tiers = [var(0, integer=1) for _ in range(maximum)]
        if tiers:
            le([(k, 1) for k in tiers], 1)
            balance = [(k, n) for n, k in enumerate(tiers, 1)] + [(k, -1) for k in incident]
            le(balance, 0)
            le([(k, -v) for k, v in balance], 0)
        # Allow a blocked outlet when matching would cost two or more additional towers.
        blocked = var(2, integer=1)
        feed = [(k, speed[n] - speed[0]) for n, k in enumerate(tiers, 1)]
        le(feed + pieces + [(blocked, -max(speed))], base - speed[0])

    incidents = defaultdict(list)
    tiles = defaultdict(list)
    for center, units in coverage.items():
        cost = 1 + (costs.get(center, 0) if costs else 0)
        key = var(cost, 1)
        for t in zone(*center):
            tiles[t].append(key)
        for pair in units:
            incidents[pair].append(key)
    if power:
        stations = {}
        for demand, spots in power:
            for p in spots:
                if p not in stations:
                    site = stations[p] = var(0.001, 1)
                    for t in grid.pads(p):
                        tiles[t].append(site)
            # Fixed loads need one station. Optional beacons may be dropped.
            terms = [(stations[p], -1) for p in spots]
            if demand is None:
                le(terms, -1)
            else:
                le([*terms, (demand, 1)], 0)
    # A turning inlet may consume any one of its legal predecessors. Competing
    # inlets, beacon pads and station pads all spend the same tile capacity.
    for options in approaches:
        choices = []
        for p in options:
            key = var(0, 1)
            tiles[p].append(key)
            choices.append((key, -1))
        le(choices, -1)
    for clique in sorted({tuple(v) for v in tiles.values() if len(v) > 1}):
        le([(k, 1) for k in clique], 1)
    for cut in cuts:
        keys = [(k, 1) for k in cut]
        if keys:
            le(keys, len(keys) - 1)
    if single:
        from fbg.reports.metrics import adjacent_runs

        ids = {p: i for i, p in enumerate(coverage)}
        for run in adjacent_runs(ids):
            le([(ids[p], 1) for p in run], 3)
    for i, d in enumerate(groups):
        target = d.rate * (1 + margin)
        short = var((120 if service else 2000) * len(d.machines), 0, 1.1)
        if service:
            # Losing reserve is preferable to an actual throughput deficit.
            deficit = var(60000 * len(d.machines), 0, 1.1)
        terms = [(short, -target)]
        base = 0.0
        limits = []
        for j, m in enumerate(d.machines):
            incident = incidents[i, j]
            if len(d.machines) == 1 and not d.packet and not d.upstream:
                minimum = max(
                    0,
                    next(
                        (
                            t
                            for t in range(20)
                            if d.share(j) * float(installed_rate(d.recipe, t, m)) >= target
                        ),
                        20,
                    )
                    - d.existing(j),
                )
                if minimum:
                    le([(k, -1) for k in incident] + [(short, -minimum)], -minimum)
                    if service:
                        required = max(
                            0,
                            next(
                                (
                                    t
                                    for t in range(21)
                                    if d.share(j) * float(installed_rate(d.recipe, t, m)) >= d.rate
                                ),
                                21,
                            )
                            - d.existing(j),
                        )
                        if required:
                            le([(k, -1) for k in incident] + [(deficit, -required)], -required)
                break
            first = d.existing(j)
            recipe = d.recipes[j] if d.recipes else d.recipe
            previous = d.share(j) * float(installed_rate(recipe, first, m))
            constant = previous
            pieces = []
            upgrades = []
            for t in range(first + 1, min(20, first + len(incident)) + 1):
                speed = d.share(j) * float(installed_rate(recipe, t, m))
                step = var(0)
                pieces.append((step, previous - speed))
                upgrades.append((step, 1))
                previous = speed
            le(upgrades + [(k, -1) for k in incident], 0)
            limits.append((constant, pieces))
            if not (d.coupled or d.pools):
                base += constant
                terms.extend(pieces)
        else:
            # Leftover product fractions on separate arms cannot form a shared stack.
            if d.packet:
                count = d.required_packets()
                packets = []
                for constant, pieces in limits:
                    whole = var(0, integer=1, upper=count)
                    le([(whole, d.packet)] + pieces, constant)
                    packets.append((whole, -1))
                # This is a phase-risk estimate. Simulated outlets decide acceptance.
                missing = var(50, upper=count)
                le(packets + [(missing, -1)], -count)
            # Direct insertion couples each shared producer to its own consumers.
            # Excess capacity can move between blocks only as finished product.
            for group in d.stages():
                output = var(0, upper=target)
                terms.append((output, -1))
                for ids, mult in group:
                    effects = [term for j in ids for term in limits[j][1]]
                    le([(output, 1 / mult)] + effects, sum(limits[j][0] for j in ids))
            le(terms, base - target)
            for upstream in d.upstream:
                match_feed(upstream, d, terms[1:], base)
            if service:
                le(terms[1:] + [(deficit, -d.rate)], base - d.rate)
    if not values:
        return [], {}
    a = coo_matrix((coeff, (rows, cols)), shape=(len(rhs), len(values))).tocsc()
    opts = {"mip_rel_gap": gap, "time_limit": seconds, "presolve": True}
    if nodes:
        opts["node_limit"] = nodes
    result = milp(
        np.array(values),
        integrality=binary,
        bounds=Bounds(0, bounds),
        constraints=LinearConstraint(a, -np.inf, rhs),
        options=opts,
    )
    if result.x is None:
        raise ValueError(f"beacon allocation: {result.message}")
    positions = [p for k, p in enumerate(coverage) if result.x[k] > 0.5]
    pads_used = [p for p, k in stations.items() if result.x[k] > 0.5] if power else []
    # With no free pads only continuous slack variables remain. HiGHS omits MIP statistics.
    optimal = result.status == 0 and (result.mip_gap is None or result.mip_gap < 1e-8)
    bound = result.mip_dual_bound
    return positions, dict(
        station_sites=pads_used,
        optimal=optimal,
        nodes=int(result.mip_node_count or 0),
        gap=float(result.mip_gap or 0),
        value=float(result.fun),
        lower_bound=float(result.fun if bound is None and optimal else bound or 0),
    )


def avoid_parallel(groups, coverage, board, margin, **settings):
    """Separate overlapping beacon runs, including fixed and staggered centers."""
    from fbg.reports.analytics import overlaps

    fixed = {
        (floor(e["position"]["x"]), floor(e["position"]["y"]))
        for e in board.entities
        if e["name"] == "beacon"
    }
    ids = {p: i for i, p in enumerate(coverage)}
    cuts = set()
    for _ in range(6):
        centers, proof = solve(groups, coverage, margin, single=True, cuts=sorted(cuts), **settings)
        active = fixed | set(centers)
        regions = list(overlaps(active))
        proof.update(parallel_regions=len(regions), cuts=len(cuts))
        if not regions:
            return centers, proof
        previous = len(cuts)
        for x, y, u, v in regions:
            for start in range(x, u - 5):
                row = tuple(
                    sorted(
                        ids[a, z] for a, z in centers if start - 1 <= a <= start + 6 and z in (y + 1, v - 2)
                    )
                )
                if row:
                    cuts.add(row)
        if len(cuts) == previous:
            break
    return centers, proof


def allocate(b, groups, rect, margin=0, exclude=(), **settings):
    cover = candidates(groups, b, rect, exclude)
    chosen, stats = solve(groups, cover, margin, **settings)
    rates = capacities(groups, cover, chosen, margin)
    for pt in chosen:
        b.beacon(*pt)
    return dict(count=len(chosen), candidates=len(cover), groups=rates, **stats)
