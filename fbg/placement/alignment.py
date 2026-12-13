"""Adapt pole axes to fixed loads, route clearance and the dimensions of the site."""

from collections import Counter, defaultdict
from copy import deepcopy

from fbg.board import tiles
from fbg.placement.grid import bits, span
from fbg.placement.power import electrical, electrify


def guide(b, w, h, excluded, planned, power):
    """Alternate two interval DPs over a common cost field for candidate intersections."""
    import numpy as np
    from scipy.ndimage import distance_transform_edt

    from fbg.placement.beacons import zone

    occupied = set(b.occ) | b.reserved | set(excluded)
    for p in planned:
        occupied.update(zone(*p))
    xs = range(power.size, w)
    ys = range(power.size - 1, h)
    clear = np.zeros((w, h), dtype=bool)
    for x in xs:
        for y in ys:
            if not occupied.intersection(power.pads((x, y))):
                clear[x, y] = True
    cost = 1 + np.minimum(7, distance_transform_edt(~clear)) * 1.8

    def path(coords, prices, length):
        picked = span(coords, prices, length, power)
        if picked is None:
            raise ValueError("insufficient space for pole axes")
        return list(picked[1])

    best = None
    for first in (0, 1):
        xx = path(xs, cost.mean(axis=1) if first else np.ones(w), w)
        yy = path(ys, cost.mean(axis=0) if not first else np.ones(h), h)
        for _ in range(4):
            for axis in (first, 1 - first):
                if axis:
                    yy = path(ys, cost[xx, :].mean(axis=0), h)
                else:
                    xx = path(xs, cost[:, yy].mean(axis=1), w)
            choice = (round(cost[np.ix_(xx, yy)].sum(), 6), xx, yy)
            if best is None or choice < best:
                best = choice
    _, xx, yy = best
    sites = [(x, y) for x in xx for y in yy if clear[x, y]]
    return dict(columns=xx, rows=yy, sites=sites)


def layout(b, power):
    pts = {
        e["entity_number"]: (int(e["position"]["x"]), int(e["position"]["y"]))
        for e in b.entities
        if e["name"] == power.pole
    }
    wires = [(pts[i], pts[j]) for i, a, j, z in b.wires if a == z == 5]
    nx = len({x for x, y in pts.values()})
    ny = len({y for x, y in pts.values()})
    aligned = sum(x == u or y == v for (x, y), (u, v) in wires)
    return dict(
        poles=len(pts),
        columns=nx,
        rows=ny,
        wires=len(wires),
        straight=aligned,
        diagonal=len(wires) - aligned,
        straight_fraction=aligned / max(1, len(wires)),
    )


def coverage(b, sites, power):
    """A powered building needs at least one supplied tile in its footprint."""
    xmask = defaultdict(int)
    ymask = defaultdict(int)
    for i, (x, y) in enumerate(sites):
        for a in range(x - power.lo, x + power.hi):
            xmask[a] |= 1 << i
        for a in range(y - power.lo, y + power.hi):
            ymask[a] |= 1 << i
    needs = set()
    for e in b.entities:
        if electrical(e):
            mask = 0
            for x, y in tiles(e):
                mask |= xmask[x] & ymask[y]
            if not mask:
                raise ValueError(f"no electrical coverage at {e['position']}")
            needs.add(mask)
    keep = []
    for k in sorted(needs, key=lambda v: (v.bit_count(), v)):
        if not any(u & k == u for u in keep):
            keep.append(k)
    return keep


def select(b, sites, power, axes, *, bias=None, seconds=2.0, orientation=None):
    """Minimum cost cover with penalties for missing the dominant rows and columns."""
    import numpy as np
    from scipy.optimize import Bounds, LinearConstraint, milp
    from scipy.sparse import csc_matrix

    needs = coverage(b, sites, power)
    rr, cc, coeff, rhs = [], [], [], []

    def le(indices, sign, limit):
        for i in indices:
            rr.append(len(rhs))
            cc.append(i)
            coeff.append(sign)
        rhs.append(limit)

    taken = defaultdict(int)
    for i, p in enumerate(sites):
        for q in power.pads(p):
            taken[q] |= 1 << i
    for mask in sorted(set(taken.values())):
        if mask.bit_count() > 1:
            le(bits(mask), 1, 1)
    for mask in needs:
        le(bits(mask), -1, -1)

    def cost(x, y):
        dx = min(abs(x - a) for a in axes["columns"])
        dy = min(abs(y - a) for a in axes["rows"])
        extra = 0 if not bias else bias.get((x, y), 0)
        return 1 + 0.20 * (dx > 0) + 0.38 * (dy > 0) + 0.025 * (dx + dy) + extra

    prices = [cost(*p) for p in sites]
    if orientation is not None:
        from scipy.spatial import cKDTree

        # Earlier neighbours provide a cycle-free upper bound on the number
        # of diagonal wires needed when spanning a partial row or column.
        x_min, t, r, z = b.bounds()
        dx, dy = orientation
        origin = (x_min + dx * (r - x_min), t + dy * (z - t))

        def rank(p):
            x, y = p
            return (abs(x - origin[0]) + abs(y - origin[1]), x, y)

        ranks = list(map(rank, sites))
        neighbors = cKDTree(sites).query_ball_tree(cKDTree(sites), power.reach)

        def incentive(i, ids, tax):
            if not ids:
                prices[i] += tax
                return
            slack = len(prices)
            prices.append(tax)
            for j in ids + [slack, i]:
                rr.append(len(rhs))
                cc.append(j)
                coeff.append(1 if j == i else -1)
            rhs.append(0)

        for i, (x, y) in enumerate(sites):
            legal = [
                j
                for j in neighbors[i]
                if ranks[j] < ranks[i] and max(abs(sites[j][0] - x), abs(sites[j][1] - y)) >= power.size
            ]
            incentive(i, [j for j in legal if sites[j][0] == x or sites[j][1] == y], 1.35)
            incentive(i, legal, 1.8)
    mat = csc_matrix((coeff, (rr, cc)), shape=(len(rhs), len(prices)))
    result = milp(
        prices,
        integrality=[1] * len(sites) + [0] * (len(prices) - len(sites)),
        bounds=Bounds(0, 1),
        constraints=LinearConstraint(mat, -np.inf, rhs),
        options={"time_limit": seconds, "mip_rel_gap": 0.015, "node_limit": 8},
    )
    if result.x is None:
        raise ValueError("no electrical cover found")
    return [p for p, x in zip(sites, result.x[: len(sites)], strict=True) if x > 0.5]


def components(active, neighbours):
    """Yield bit sets of pole sites in the induced connection graph."""
    while active:
        row = active & -active
        seen = row
        while row:
            first = row & -row
            reachable = neighbours[first.bit_length() - 1] & active & ~seen
            row = (row ^ first) | reachable
            seen |= reachable
        active ^= seen
        yield seen


def settle(b, sites, power, start, passes=4):
    """Relocate or remove one station at a time, keeping all loads connected.

    The number of straight components minus one bounds the diagonal links of
    every copper tree. Test this inexpensive bound before rebuilding the tree.
    """
    from scipy.spatial import cKDTree

    if not start:
        return []
    ids = {p: i for i, p in enumerate(sites)}
    chosen = sum(1 << ids[p] for p in start)
    needs = coverage(b, sites, power)
    block = []
    links = []
    straight = []
    rows = defaultdict(int)
    columns = defaultdict(int)
    tree = cKDTree(sites)
    for i, group in enumerate(tree.query_ball_tree(tree, power.reach)):
        x, y = sites[i]
        block.append(
            sum(1 << j for j in group if max(abs(x - sites[j][0]), abs(y - sites[j][1])) < power.size)
        )
        links.append(sum(1 << j for j in group))
        straight.append(sum(1 << j for j in group if x == sites[j][0] or y == sites[j][1]))
        rows[y] |= 1 << i
        columns[x] |= 1 << i
    all_points = (1 << len(sites)) - 1

    def union(indices, sets):
        result = 0
        for j in bits(indices):
            result |= sets[j]
        return result

    for step in range(passes):
        last = chosen
        for i in sorted(bits(chosen), reverse=step % 2 == 1):
            live = chosen ^ (1 << i)
            if not live:
                break
            legal = all_points ^ union(live, block)
            optional = True
            for mask in needs:
                if not mask & live:
                    legal &= mask
                    optional = False
            if legal == 1 << i and not optional:
                continue
            parts = list(components(live, links))
            for component in parts:
                legal &= union(component, links)
            straight_reach = [union(c, straight) for c in components(live, straight)]

            def penalty(j):
                x, y = sites[j]
                return (
                    100
                    + 28 * (not live & columns[x])
                    + 46 * (not live & rows[y])
                    + 135 * (1 - sum(bool(q & (1 << j)) for q in straight_reach))
                )

            current = penalty(i)
            best_score, move = (0, None) if optional and len(parts) == 1 else (current, i)
            # A relay with no exclusive loads can reconnect two collinear runs.
            # A site isolated from every straight run cannot improve this bound.
            if optional and len(parts) == 1:
                legal &= union(live, straight)
            for j in bits(legal):
                value = penalty(j)
                if value < best_score:
                    best_score, move = value, j
            if best_score < current:
                chosen = live if move is None else live | (1 << move)
        if last == chosen:
            break
    return [sites[i] for i in bits(chosen)]


def refine(b, power, axes=None):
    """Freeze production and routing, then optimize the poles and their copper tree."""
    fixed = {e["entity_number"] for e in b.entities if e["name"] == power.pole}
    if not fixed or any((i in fixed or j in fixed) and a != 5 for i, a, j, z in b.wires):
        return b, {}
    before = layout(b, power)
    trial = deepcopy(b)
    trial.wires = [v for v in trial.wires if v[1] != 5]
    trial.remove([e for e in trial.entities if e["name"] == power.pole], support=True)
    x_min, t, r, z = b.bounds()
    occupied = set(trial.occ) | trial.reserved
    positions = [
        (x, y)
        for x in range(x_min + power.size, r)
        for y in range(t + power.size - 1, z)
        if not occupied.intersection(power.pads((x, y)))
    ]
    if not axes:
        axes = guide(trial, r, z, (), (), power)
    report = dict(
        before=before,
        columns=axes["columns"],
        rows=axes["rows"],
        candidates=len(positions),
        available=len(axes["sites"]),
        proposals=[],
    )

    def loss(m):
        return m["poles"] + 1.15 * m["diagonal"] + 0.24 * m["columns"] + 0.42 * m["rows"]

    best = b
    score = loss(before)
    bias = {}
    for axis in (None, (0.5, 0.5), (0, 0)):
        try:
            picked = select(trial, positions, power, axes, bias=bias, orientation=axis, seconds=3)
            attempt = deepcopy(trial)
            for p in picked:
                power.add(attempt, p)
            electrify(attempt, grid=power)
            if attempt.bounds() != b.bounds():
                raise ValueError("pole placement changes the footprint")
        except ValueError:
            continue
        current = layout(attempt, power)
        report["proposals"].append(current)
        if loss(current) < score:
            score = loss(current)
            best = attempt
        selected = {
            (int(e["position"]["x"]), int(e["position"]["y"]))
            for e in attempt.entities
            if e["name"] == power.pole
        }
        xs = Counter(x for x, y in selected)
        ys = Counter(y for x, y in selected)
        bias = {}
        for x, y in positions:
            degree = sum(
                (x == a or y == c) and 0 < abs(x - a) + abs(y - c) <= power.reach for a, c in selected
            )
            bias[x, y] = -0.32 * min(2, degree) - 0.022 * min(8, xs[x] + ys[y])
    seeds = [best, b] if b is not best else [best]
    for candidate in seeds:
        selected = {
            (int(e["position"]["x"]), int(e["position"]["y"]))
            for e in candidate.entities
            if e["name"] == power.pole
        }
        if not selected.issubset(positions):
            continue
        attempt = deepcopy(trial)
        for p in settle(trial, positions, power, selected):
            power.add(attempt, p)
        try:
            electrify(attempt, grid=power)
        except ValueError:
            continue
        current = layout(attempt, power)
        report["proposals"].append(dict(current, relocated=True))
        if attempt.bounds() == b.bounds() and loss(current) < score:
            score = loss(current)
            best = attempt
    report["after"] = layout(best, power)
    return best, report
