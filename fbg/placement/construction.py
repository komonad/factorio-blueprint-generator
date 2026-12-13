"""Tile-accurate construction coverage and connected roboport placement."""

from collections import defaultdict

from fbg.placement.poles import Grid

RANGE = 55
LOGISTICS = 25
SIZE = 4


def pads(p):
    x, y = p
    return [(u, v) for u in range(x - 2, x + 2) for v in range(y - 2, y + 2)]


def axes(rect, points, radius=RANGE):
    """A tile's center must be inside the port square. Edges are half-open."""
    for k in (0, 1):
        start, end = rect[k], rect[k + 2]
        masks = [0] * (end - start)
        for i, p in enumerate(points):
            bit = 1 << i
            for v in range(max(start, p[k] - radius), min(end, p[k] + radius)):
                masks[v - start] |= bit
        yield masks


def missing(rect, points, radius=RANGE):
    from collections import Counter

    xs, ys = map(Counter, axes(rect, points, radius))
    return sum(nx * ny for x, nx in xs.items() for y, ny in ys.items() if not x & y)


def components(points):
    remaining = set(range(len(points)))
    while remaining:
        group = set()
        frontier = {remaining.pop()}
        while frontier:
            i = frontier.pop()
            group.add(i)
            x, y = points[i]
            adjacent = {
                j for j in remaining if max(abs(x - points[j][0]), abs(y - points[j][1])) <= 2 * LOGISTICS
            }
            frontier.update(adjacent)
            remaining -= adjacent
        yield sorted(group)


def report(rect, points):
    x_min, t, r, b = rect
    area = (r - x_min) * (b - t)
    return dict(
        roboports=len(points),
        construction_missing=missing(rect, points),
        logistics_missing=missing(rect, points, LOGISTICS),
        robot_networks=sum(1 for _ in components(points)),
        perimeter_missing=max(0, r - x_min - 2 * (RANGE - SIZE // 2))
        * max(0, b - t - 2 * (RANGE - SIZE // 2)),
        construction_area=area,
    )


def switches(b):
    return [
        (e["position"]["x"], e["position"]["y"])
        for e in b.entities
        if e.get("control_behavior", {}).get("set_recipe")
    ]


def distance(p, q):
    return max(abs(p[0] - q[0]), abs(p[1] - q[1]))


def service(points, targets):
    return [min((distance(p, q) for p in points), default=float("inf")) for q in targets]


def inspect(b):
    pts = [
        (int(e["position"]["x"]), int(e["position"]["y"])) for e in b.entities if e["name"] == "roboport"
    ]
    distances = service(pts, switches(b))
    return dict(
        report(b.bounds(), pts),
        switch_count=len(distances),
        switches_in_network=sum(d <= LOGISTICS for d in distances),
        switch_distances=distances if pts else [],
    )


def replacement_window(rect, others):
    """A single new construction square must contain both projections of every uncovered tile."""
    xs, ys = axes(rect, others)
    bounds = []
    for low, high, axis, cross in zip(rect[:2], rect[2:], (xs, ys), (ys, xs)):
        masks = set(cross)
        exposed = {bits for bits in set(axis) if any(not bits & v for v in masks)}
        vacant = [low + i for i, mask in enumerate(axis) if mask in exposed]
        bounds.append((vacant[-1] + 1 - RANGE, vacant[0] + RANGE) if vacant else (low, high))
    return bounds


def improve(rect, points, choices, targets):
    """Exchange sites under exact construction and network cuts, then serve isolated controls."""
    points = list(points)
    if not points or not targets:
        return points
    options = sorted(set(choices) | set(points))

    def score(trial):
        distances = service(trial, targets)
        # Count uncovered control centers first. A tile of shorter flight has the
        # value of a one-tile strip along a logistics square.
        effort = missing(rect, trial, LOGISTICS) + 2 * LOGISTICS * sum(distances)
        return sum(d > LOGISTICS for d in distances), effort

    def legal(others, window):
        (x0, x1), (y0, y1) = window
        groups = list(components(others))
        for p in options:
            if not (x0 <= p[0] <= x1 and y0 <= p[1] <= y1):
                continue
            ds = [distance(p, q) for q in others]
            if any(d < SIZE for d in ds):
                continue
            if all(any(ds[i] <= 2 * LOGISTICS for i in group) for group in groups):
                yield p

    for _ in range(3):
        changed = False
        best = score(points)
        for i in range(len(points)):
            remaining = points[:i] + points[i + 1 :]
            window = replacement_window(rect, remaining)
            for p in legal(remaining, window):
                key = score(remaining + [p])
                if key < best:
                    points[i] = p
                    best = key
                    changed = True
        if not changed:
            break
    window = [(rect[i], rect[i + 2]) for i in (0, 1)]
    while True:
        gaps = [t for t, d in zip(targets, service(points, targets)) if d > LOGISTICS]
        if not gaps:
            break
        nearby = (p for p in legal(points, window) if any(distance(p, t) <= LOGISTICS for t in gaps))
        site = min(nearby, key=lambda p: score(points + [p]), default=None)
        if site is None:
            break
        points.append(site)
    return points


def service_ports(b, grid):
    """Use free powered footprints, keeping the boundary columns clear."""
    from copy import copy

    existing = [e for e in b.entities if e["name"] == "roboport"]
    points = [(int(e["position"]["x"]), int(e["position"]["y"])) for e in existing]
    targets = switches(b)
    if not targets or not points:
        return points
    free = copy(b)
    free.occ = {p: e for p, e in b.occ.items() if e["name"] != "roboport"}
    revised = improve(b.bounds(), points, sites(free, grid, True), targets)
    if revised != points:
        if missing(b.bounds(), revised) or len(list(components(revised))) != 1:
            raise ValueError("incomplete roboport exchange")
        b.remove(existing, support=True)
        for p in revised:
            b.add("roboport", *p)
    return revised


def sites(b, grid, powered):
    x_min, t, r, z = b.bounds()
    occupied = set(b.occ) | b.reserved
    supply = set()
    if powered:
        for e in b.entities:
            if e["name"] == grid.pole:
                x = int(e["position"]["x"])
                y = int(e["position"]["y"])
                supply.update(
                    (u, v) for u in range(x - grid.lo, x + grid.hi) for v in range(y - grid.lo, y + grid.hi)
                )
    for x in range(x_min + 3, r - 2):
        for y in range(t + 2, z - 1):
            if (x, y) in occupied:
                continue
            pad = pads((x, y))
            if not occupied.intersection(pad) and (not powered or supply.intersection(pad)):
                yield (x, y)


def bits(mask):
    while mask:
        low = mask & -mask
        yield low.bit_length() - 1
        mask -= low


def demands(rect, points, connected):
    xs, ys = axes(rect, points)
    constraints = {u & v for u in set(xs) for v in set(ys)}
    if connected:
        # Any cut between the first and last possible covering ports must
        # be spanned by a logistic link along the corresponding axis.
        for axis in (0, 1):
            for k in range(rect[axis] + RANGE, rect[axis + 2] - RANGE):
                constraints.add(
                    sum(1 << i for i, p in enumerate(points) if k - 2 * LOGISTICS < p[axis] <= k)
                )
    if 0 in constraints:
        raise ValueError("no connected roboport cover" if connected else "incomplete construction coverage")
    minimal = []
    for q in sorted(constraints, key=lambda x: (x.bit_count(), x)):
        if not any(q & v == v for v in minimal):
            minimal.append(q)
    return minimal


def chain(rect, points, cost):
    """Find a minimum cost path of full-span squares along a narrow rectangle."""
    axis = int(rect[3] - rect[1] > rect[2] - rect[0])
    cross = 1 - axis
    if rect[cross + 2] - rect[cross] > 2 * RANGE:
        return
    ids = sorted(
        (i for i, p in enumerate(points) if rect[cross + 2] - RANGE <= p[cross] <= rect[cross] + RANGE),
        key=lambda i: points[i][axis],
    )
    paths = {}
    for i in ids:
        p = points[i]
        choices = []
        if p[axis] <= rect[axis] + RANGE:
            choices.append((0, ()))
        for j, v in paths.items():
            q = points[j]
            if SIZE <= p[axis] - q[axis] <= 2 * LOGISTICS and abs(p[cross] - q[cross]) <= 2 * LOGISTICS:
                choices.append(v)
        if choices:
            value, path = min(choices)
            paths[i] = (value + cost[i], path + (i,))
    end = min((v for i, v in paths.items() if points[i][axis] >= rect[axis + 2] - RANGE), default=None)
    if end:
        return [points[i] for i in end[1]]


def connected_cover(points, required, cost):
    """Grow a connected set cover by shortest paths to unmet coverage constraints."""
    n = len(points)
    all_sites = (1 << n) - 1
    reach = []
    overlap = []
    # Range intersections factor into independent masks for x and y.
    for radius in (2 * LOGISTICS, SIZE - 1):
        axes_masks = []
        for values in zip(*points):
            at = defaultdict(int)
            for i, x in enumerate(values):
                at[x] |= 1 << i
            axes_masks.append({x: sum(v for u, v in at.items() if abs(x - u) <= radius) for x in at})
        xs, ys = axes_masks
        values = [xs[x] & ys[y] for x, y in points]
        (reach if radius == 2 * LOGISTICS else overlap).extend(values)
    adj = [a & ~b for a, b in zip(reach, overlap)]
    covered = [0] * n
    for k, mask in enumerate(required):
        for i in bits(mask):
            covered[i] |= 1 << k
    all_need = (1 << len(required)) - 1

    def advance(mask):
        nxt = 0
        for j in bits(mask):
            nxt |= adj[j]
        return nxt

    def valid(ids):
        covered_mask = 0
        seen = 0
        for i in ids:
            covered_mask |= covered[i]
            if overlap[i] & seen:
                return False
            seen |= 1 << i
        if covered_mask != all_need or not seen:
            return False
        pending = seen & -seen
        while pending:
            seen &= ~pending
            pending = advance(pending) & seen
        return not seen

    def grow(first):
        chosen = [first]
        connected = adj[first]
        allowed = all_sites & ~overlap[first]
        need = all_need & ~covered[first]
        while need:
            best = None
            front = connected & allowed
            visited = 0
            layers = []
            while front:
                layers.append(front)
                for i in bits(front):
                    gain = (covered[i] & need).bit_count()
                    if not gain:
                        continue
                    key = (gain / (len(layers) + cost[i] - 1), -cost[i], -i)
                    if best is None or key > best[0]:
                        best = (key, i, len(layers))
                visited |= front
                front = advance(front) & allowed & ~visited
            if not best:
                return
            _, i, depth = best
            for step in reversed(range(depth)):
                chosen.append(i)
                connected |= adj[i]
                allowed &= ~overlap[i]
                need &= ~covered[i]
                if step:
                    options = adj[i] & layers[step - 1] & allowed
                    if not options:
                        return
                    i = min(bits(options), key=lambda j: (-(need & covered[j]).bit_count(), cost[j], j))
        for i in sorted(chosen, key=lambda j: -cost[j]):
            smaller = [j for j in chosen if j != i]
            if valid(smaller):
                chosen = smaller
        if valid(chosen):
            return sum(cost[i] for i in chosen), chosen

    starts = {
        min(bits(mask), key=lambda i: (cost[i] / max(1, covered[i].bit_count()), i))
        for mask in required[:12]
    }
    best = min((v for i in sorted(starts) if (v := grow(i))), default=None)
    if best:
        return [points[i] for i in best[1]]


def select(rect, points, connected=True, cost=None):
    """Set cover with lazily separated components and overlapping-footprint cliques."""
    import numpy as np
    from scipy.optimize import Bounds, LinearConstraint, milp
    from scipy.sparse import csc_matrix

    if not points:
        raise ValueError("no suitable roboport footprints")
    n = len(points)
    if cost is None:
        cost = [1.0] * n
    fallback = chain(rect, points, cost) if connected else None
    if fallback:
        span = max(rect[2] - rect[0], rect[3] - rect[1])
        minimum = 1 + max(0, (span - 2 * RANGE + 2 * LOGISTICS - 1) // (2 * LOGISTICS))
        if len(fallback) == minimum and max(cost) == min(cost):
            return fallback
    required = demands(rect, points, connected)
    if connected and not fallback:
        fallback = connected_cover(points, required, cost)
    if fallback:
        span = max(rect[2] - rect[0], rect[3] - rect[1])
        minimum = 1 + max(0, (span - 2 * RANGE + 2 * LOGISTICS - 1) // (2 * LOGISTICS))
        if len(fallback) == minimum and max(cost) == min(cost):
            return fallback
    targets = defaultdict(int)
    for i, p in enumerate(points):
        for tile in pads(p):
            targets[tile] |= 1 << i
    rows, cols, coeff, upper = [], [], [], []

    def put(terms, rhs):
        for k, v in terms:
            rows.append(len(upper))
            cols.append(k)
            coeff.append(v)
        upper.append(rhs)

    for mask in required:
        put(((i, -1) for i in bits(mask)), -1)
    for mask in sorted(set(targets.values())):
        if mask.bit_count() > 1:
            put(((i, 1) for i in bits(mask)), 1)
    for _ in range(5 if fallback else 24):
        a = csc_matrix((coeff, (rows, cols)), shape=(len(upper), n))
        result = milp(
            cost,
            integrality=1,
            bounds=Bounds(0, 1),
            constraints=LinearConstraint(a, -np.inf, upper),
            options={"time_limit": 2.0},
        )
        if result.x is None:
            if fallback:
                return fallback
            raise ValueError("infeasible roboport network")
        ids = [i for i, v in enumerate(result.x) if v > 0.5]
        chosen = [points[i] for i in ids]
        clusters = list(components(chosen))
        if not connected or len(clusters) == 1:
            if missing(rect, chosen):
                raise ValueError("uncovered construction tiles")
            return chosen
        for group in clusters:
            selected = {ids[i] for i in group}
            mask = sum(1 << i for i in selected)
            fringe = set()
            for i in selected:
                x, y = points[i]
                fringe.update(
                    j
                    for j, (u, v) in enumerate(points)
                    if j not in selected and SIZE <= max(abs(x - u), abs(y - v)) <= 2 * LOGISTICS
                )
            for i in sorted(selected):
                lhs = [(i, 1)] + [(j, -1) for j in sorted(fringe)]
                if not all(mask & v for v in required):
                    put(lhs, 0)
                else:
                    for j in sorted(set(ids) - selected):
                        put([*lhs, (j, 1)], 1)
    if fallback:
        return fallback
    raise ValueError("roboport connectivity cuts did not converge")


def fit(b, grid, powered):
    positions = list(sites(b, grid, powered))
    groups = list(components(positions))
    available = [
        i for group in groups if not missing(b.bounds(), [positions[j] for j in group]) for i in group
    ]
    if not available:
        raise ValueError("no connected roboport component spans the factory")
    return select(b.bounds(), [positions[i] for i in sorted(available)])


def relocate(b, grid):
    from copy import copy

    from fbg.placement.power import electrify

    free = copy(b)
    free.occ = {p: e for p, e in b.occ.items() if e["name"] != grid.pole}
    positions = list(sites(free, grid, False))
    if not any(not missing(b.bounds(), [positions[i] for i in group]) for group in components(positions)):
        raise ValueError("no connected cover after moving poles")
    costs = [1 + 0.1 * len({b.occ[q]["entity_number"] for q in pads(p) if q in b.occ}) for p in positions]
    pts = select(b.bounds(), positions, cost=costs)
    moved = {b.occ[q]["entity_number"]: b.occ[q] for p in pts for q in pads(p) if q in b.occ}
    b.wires = [w for w in b.wires if w[1] != 5]
    b.remove(list(moved.values()), support=True)
    for p in pts:
        b.add("roboport", *p)
    electrify(b, grid=grid)
    return pts


def install(b, grid=None, *, powered=True):
    grid = grid or Grid.detect(b.entities)
    try:
        pts = fit(b, grid, powered)
    except ValueError:
        if not powered or grid.aligned:
            raise
        return relocate(b, grid)
    for p in pts:
        b.add("roboport", *p)
    return pts
