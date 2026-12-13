"""Discrete power coverage followed by a degree-bounded copper spanning tree."""

from itertools import combinations
from math import ceil, hypot

from fbg.board import POWER, Board, tiles
from fbg.placement.poles import DEFAULT
from fbg.planning.model import MACH


def electrical(e):
    return (
        e["name"] in MACH
        or e["name"]
        in {
            "beacon",
            "pump",
            "roboport",
            "lightning-rod",
            "decider-combinator",
            "arithmetic-combinator",
            "selector-combinator",
            POWER,
        }
        or (e["name"].endswith("inserter") and e["name"] != "burner-inserter")
    )


def distance2(a, b):
    return (a[0] - b[0]) ** 2 + (a[1] - b[1]) ** 2


def free(b, x, y, grid=DEFAULT):
    return all(pt not in b.occ and pt not in b.reserved for pt in grid.pads((x, y)))


def tree(nodes, grid=DEFAULT):
    parent = {k: k for k in nodes}
    degree = dict.fromkeys(nodes, 0)

    def find(x):
        while parent[x] != x:
            parent[x] = parent[parent[x]]
            x = parent[x]
        return x

    wires = []
    edges = [(distance2(a, c), a, c) for a, c in combinations(nodes, 2) if distance2(a, c) <= grid.reach**2]

    def priority(edge):
        dd, a, c = edge
        return (grid.adaptive and a[0] != c[0] and a[1] != c[1], dd, a, c)

    for dd, a, c in sorted(edges, key=priority):
        x, y = find(a), find(c)
        if x != y and max(degree[a], degree[c]) < 5:
            parent[x] = y
            degree[a] += 1
            degree[c] += 1
            wires.append((a, c))
    return wires, {k: find(k) for k in nodes}


class Unserved(ValueError):
    def __init__(self, a, z):
        self.bounds = a, z
        super().__init__(f"routing occupies every power pole site near {a}")


def relief(before, after, w, h, exclude, planned, grid, bounds):
    """Find a pad for an uncovered load requiring the fewest intervening route edits."""
    from fbg.placement.beacons import zone

    cores = {t for p in planned for t in zone(*p)}
    (x0, y0), (x1, y1) = bounds

    def options():
        for x in range(max(grid.size, x0 - grid.hi + 1), min(w, x1 + grid.lo + 1)):
            for y in range(max(grid.size - 1, y0 - grid.hi + 1), min(h, y1 + grid.lo + 1)):
                if not free(before, x, y, grid):
                    continue
                cells = set(grid.pads((x, y)))
                if cells & exclude or cells & cores:
                    continue
                routes = sum(2 if pt in after.net else 1 for pt in cells if pt in after.occ)
                yield routes, abs(x - x0) + abs(y - y0), (x, y)

    best = min(options(), default=None)
    if best:
        return best[-1]


def required(b, w, h, allowed, anchors, threshold=1, grid=DEFAULT):
    """Separate violated station-cover constraints for fixed and potential loads."""
    from fbg.placement.beacons import zone

    blocked = {t for p in anchors for t in zone(*p)}
    sites = {(x, y) for x in range(grid.size, w) for y in range(grid.size - 1, h) if free(b, x, y, grid)}
    usable = {p for p in sites if not blocked.intersection(grid.pads(p))}
    fixed = {
        (int(e["position"]["x"]), int(e["position"]["y"])) for e in b.entities if e["name"] == grid.pole
    }
    ids = {p: i for i, p in enumerate(allowed)}

    def loads():
        for e in b.entities:
            if electrical(e):
                cells = list(tiles(e))
                yield None, cells[0], cells[-1]
        for x, y in anchors:
            yield ids[x, y], (x - 1, y - 1), (x + 1, y + 1)

    for key, (x0, y0), (x1, y1) in loads():
        if any(x0 - grid.hi < x <= x1 + grid.lo and y0 - grid.hi < y <= y1 + grid.lo for x, y in fixed):
            continue
        spots = []
        count = 0
        for x in range(x0 - grid.hi + 1, x1 + grid.lo + 1):
            for y in range(y0 - grid.hi + 1, y1 + grid.lo + 1):
                if (x, y) in sites:
                    spots.append((x, y))
                    count += int((x, y) in usable)
                    if count >= threshold:
                        break
            else:
                continue
            break
        else:
            if not spots and key is None:
                raise Unserved((x0, y0), (x1, y1))
            yield key, tuple(spots)


def protect(b, w, h, exclude, planned, threshold=12, grid=DEFAULT):
    """Reserve station sites for loads with few choices before routing."""
    from fbg.placement.beacons import zone

    forbidden = set(b.occ) | b.reserved | set(exclude)
    overlap = {t: p for p in planned for t in zone(*p)}
    sites = {
        (x, y)
        for x in range(grid.size, w)
        for y in range(grid.size - 1, h)
        if not forbidden.intersection(grid.pads((x, y)))
    }
    penalty = {p: len({overlap[q] for q in grid.pads(p) if q in overlap}) for p in sites}
    loads = [list(tiles(e)) for e in b.entities if electrical(e)]
    needs = {}
    gain = {}
    for i, group in enumerate(loads):
        options = [
            (x, y)
            for x in range(group[0][0] - grid.hi + 1, group[-1][0] + grid.lo + 1)
            for y in range(group[0][1] - grid.hi + 1, group[-1][1] + grid.lo + 1)
            if (x, y) in sites
        ]
        count = sum(not penalty[p] for p in options)
        if count >= threshold:
            continue
        needs[i] = (count, options)
        for p in options:
            gain[p] = gain.get(p, 0) | (1 << i)
    guards = []
    remaining = sum(1 << i for i in needs)
    for i, (count, options) in sorted(needs.items(), key=lambda t: t[1][0]):
        if not (remaining >> i) & 1:
            continue

        def key(p):
            x, y = p
            return (
                penalty[p],
                -(gain[p] & remaining).bit_count(),
                abs(x - group[0][0]) + abs(y - group[0][1]),
                p,
            )

        group = loads[i]
        best = min((p for p in options if p in sites), key=key, default=None)
        if not best:
            raise ValueError(f"no power pole site for {group[0]}")
        guards.append(best)
        remaining &= ~gain[best]
        sites.difference_update(zone(*best) if grid.size == 2 else [best])
    return guards


def bridge(nodes, component, open_sites, grid=DEFAULT):
    """Find a relay path around obstructions even when a straight link is blocked."""
    from collections import Counter, deque

    from scipy.spatial import cKDTree

    sizes = Counter(component.values())
    start = min(sizes, key=sizes.get)
    points = [*nodes, *open_sites]
    tree_ = cKDTree(points)
    q = deque(p for p in nodes if component[p] == start)
    prev = dict.fromkeys(q)
    while q:
        p = q.popleft()
        for j in sorted(tree_.query_ball_point(p, grid.reach)):
            t = points[j]
            if t in prev:
                continue
            if t in component:
                if p in nodes:
                    continue
                while prev[p] not in nodes:
                    p = prev[p]
                return p
            prev[t] = p
            q.append(t)
    raise ValueError(f"unreachable power network component at {start}")


def electrify(b: Board, *, margin=0, grid=DEFAULT):
    left, top, right, bottom = b.bounds()
    left, top, right, bottom = (
        left + grid.size - 1 - margin,
        top + grid.size - 1 - margin,
        right + margin,
        bottom + margin,
    )
    spots = [(x, y) for y in range(top, bottom) for x in range(left, right) if free(b, x, y, grid)]
    loads = [list(tiles(e)) for e in b.entities if electrical(e)]
    mask_x = dict.fromkeys(range(left, right), 0)
    mask_y = dict.fromkeys(range(top, bottom), 0)
    for i, cells in enumerate(loads):
        bit = 1 << i
        for masks, axis, lo, hi in [(mask_x, 0, left, right), (mask_y, 1, top, bottom)]:
            a = cells[0][axis] - grid.hi + 1
            z = cells[-1][axis] + grid.lo + 1
            for j in range(max(lo, a), min(hi, z)):
                masks[j] |= bit
    cover = {(x, y): mask_x[x] & mask_y[y] for x, y in spots if free(b, x, y, grid)}
    needed = (1 << len(loads)) - 1
    nodes = {
        (int(e["position"]["x"]), int(e["position"]["y"])): e for e in b.entities if e["name"] == grid.pole
    }
    for x, y in nodes:
        needed &= ~(mask_x[x] & mask_y[y])

    def put(p):
        nodes[p] = grid.add(b, p)
        if grid.size == 1:
            cover.pop(p, None)
            return
        for i in range(p[0] - 1, p[0] + 2):
            for j in range(p[1] - 1, p[1] + 2):
                cover.pop((i, j), None)

    sites_by_load = [[] for _ in loads]
    for p, mask in cover.items():
        while mask:
            low = mask & -mask
            sites_by_load[low.bit_length() - 1].append(p)
            mask ^= low
    for i in sorted(range(len(loads)), key=lambda i: len(sites_by_load[i])):
        if not (needed >> i) & 1 or len(sites_by_load[i]) > 12:
            continue
        p = max(
            (k for k in sites_by_load[i] if k in cover),
            key=lambda k: (cover[k] & needed).bit_count(),
            default=None,
        )
        if p is None:
            raise Unserved(loads[i][0], loads[i][-1])
        needed &= ~cover[p]
        put(p)
    while needed:
        candidate = max(cover, key=lambda k: (cover[k] & needed).bit_count(), default=None)
        if candidate is None or not needed & cover[candidate]:
            cells = loads[needed.bit_length() - 1]
            raise Unserved(cells[0], cells[-1])
        needed &= ~cover[candidate]
        put(candidate)
    for _ in range(200):
        links, component = tree(nodes, grid)
        if len(links) == len(nodes) - 1:
            if not any(e["name"] == POWER for e in b.entities):

                def powered(q):
                    return any(grid.covers(p, t) for p in nodes for t in DEFAULT.pads(q))

                left_edge = left - grid.size + 1
                upper_edge = top - grid.size + 1
                site = next(
                    (
                        p
                        for p in sorted(spots)
                        if p[0] > left_edge and p[1] > upper_edge and free(b, *p) and powered(p)
                    ),
                    None,
                )
                if not site:
                    raise ValueError("no powered accumulator site")
                b.add(POWER, *site)
            for p, q in links:
                b.wire(nodes[p], nodes[q], 5)
            return
        dd, a, c = min(
            (distance2(a, c), a, c) for a, c in combinations(nodes, 2) if component[a] != component[c]
        )
        steps = ceil(dd**0.5 / grid.reach)
        target = tuple(x + (y - x) / steps for x, y in zip(a, c))
        candidates = [p for p in cover if distance2(a, p) <= grid.reach**2 and distance2(c, p) < dd]
        if not candidates:
            put(bridge(nodes, component, cover, grid))
            continue
        put(
            min(
                candidates,
                key=lambda p: (
                    max(0, hypot(p[0] - c[0], p[1] - c[1]) - (steps - 1) * grid.reach),
                    distance2(p, target),
                    p,
                ),
            )
        )
    raise ValueError("power tree did not converge")
