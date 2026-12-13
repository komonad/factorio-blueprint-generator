"""Find a Cartesian grid of common pole coordinates with full floor coverage."""

from collections import defaultdict
from math import ceil

from fbg.board import POWER, tiles
from fbg.placement.poles import DEFAULT
from fbg.placement.power import electrical, free


def bits(mask):
    while mask:
        bit = mask & -mask
        yield bit.bit_length() - 1
        mask -= bit


def span(xs, prices, width, power=DEFAULT):
    """Cheapest left-to-right path whose wire and supply intervals both overlap."""
    step = min(int(power.reach), power.lo + power.hi)
    best = {}
    for j, x in enumerate(xs):
        prior = (0, ()) if x <= power.lo else None
        for i in range(j - 1, -1, -1):
            y = xs[i]
            if x - y > step:
                break
            if x - y < power.size or y not in best:
                continue
            v, path = best[y]
            candidate = (v + 0.001 * (x - y - step) ** 2, path)
            if prior is None or candidate < prior:
                prior = candidate
        if prior:
            best[x] = (prior[0] + prices[x], prior[1] + (x,))
    return min((v for x, v in best.items() if x >= width - power.hi), default=None)


def rectangular(masks, values, w, h, power=DEFAULT):
    """Intersect legal columns as each row is selected, pruning disconnected intervals."""
    step = min(int(power.reach), power.lo + power.hi)

    def reachable(mask):
        x = power.lo - step
        while x < w - power.hi:
            end = (mask & ((1 << (x + step + 1)) - 1)).bit_length() - 1
            if end <= x or end < 0:
                return False
            x = end
        return True

    # A feasible first/last row and overlapping supply intervals can require
    # additional rows when interior machines block the minimum-cardinality grid.
    eligible = [y for y, mask in sorted(masks.items()) if reachable(mask)]
    states = {}
    options = []
    floor_rows = max(1, 1 + ceil((h - power.hi - power.lo) / step))
    for y in eligible:
        paths = {}
        if y <= power.lo:
            paths[masks[y]] = (0.0, (y,))
        for last, old in states.items():
            if not power.size <= y - last <= step:
                continue
            for cols, (cost, ys) in old.items():
                new = cols & masks[y]
                if not reachable(new):
                    continue
                path = ys + (y,)
                score = cost + 1 + 0.001 * (step - y + last) ** 2
                if new not in paths or (score, path) < paths[new]:
                    paths[new] = (score, path)
        # Keep diverse common-column sets. An identical set with fewer rows
        # has the same future reachability and leaves more room for towers.
        states[y] = dict(
            sorted(paths.items(), key=lambda kv: (len(kv[1][1]), -kv[0].bit_count(), kv[1]))[:192]
        )
        if y >= h - power.hi:
            options.extend(
                (len(ys), cost, -mask.bit_count(), ys, mask) for mask, (cost, ys) in states[y].items()
            )
    best = None
    for n, penalty, _, ys, mask in sorted(options)[:256]:
        if best is not None and n * ceil(w / step) > best[0]:
            break
        xs = list(bits(mask))
        prices = {x: sum(1 + values.get((x, y), 0) for y in ys) for x in xs}
        solution = span(xs, prices, w, power)
        if solution:
            option = (solution[0] + penalty - (floor_rows - 1), solution[1], ys)
            if best is None or option < best:
                best = option
    if best is None:
        raise ValueError("no aligned power grid within the reserved ports")
    return sorted((x, y) for x in best[1] for y in best[2])


def grid(b, w, h, exclude, towers, *, scale=5, regular=True, power=DEFAULT):
    from fbg.placement.beacons import zone

    occupied = set(b.occ) | b.reserved | set(exclude)
    planned = {pt for p in towers for pt in zone(*p)}
    values = {}
    masks = {}
    for y in range(power.size - 1, h):
        mask = 0
        for x in range(power.size, w):
            footprint = power.pads((x, y))
            if not occupied.intersection(footprint):
                mask |= 1 << x
                if planned.intersection(footprint):
                    values[x, y] = scale
                # A station flush with the top or bottom leaves a full strip
                # immediately inside the perimeter for the outer beacon row.
                if y in (power.size - 1, h - 1):
                    values[x, y] = values.get((x, y), 0) - 0.08
        masks[y] = mask
    return rectangular(masks, values, w, h, power)


def install(b, positions, power=DEFAULT):
    stations = {p: power.add(b, p) for p in positions}
    for axis in (0, 1):
        groups = defaultdict(list)
        for p in positions:
            groups[p[axis]].append(p)
        for row in groups.values():
            row.sort()
            for u, v in zip(row, row[1:]):
                if abs(u[1 - axis] - v[1 - axis]) <= power.reach:
                    b.wire(stations[u], stations[v], 5)


def finish(b, w, h, positions, power=DEFAULT):
    if not any(e["name"] == POWER for e in b.entities):
        site = next(((x, y) for x in range(2, w) for y in range(1, h) if free(b, x, y)), None)
        if not site:
            raise ValueError("no accumulator site")
        b.add(POWER, *site)
    for e in b.entities:
        if electrical(e) and not any(power.covers(p, t) for t in tiles(e) for p in positions):
            raise ValueError("unpowered load on aligned grid")


def verify(b, power=DEFAULT):
    """Validate the complete Cartesian product and its orthogonal copper wiring."""
    return verify_power(b, power, rectangular=True)


def verify_power(b, power=DEFAULT, *, rectangular=False):
    """Validate copper connectivity, degree, range and every individual load."""
    stations = {
        e["entity_number"]: tuple(e["position"][k] for k in ("x", "y"))
        for e in b.entities
        if e["name"] == power.pole
    }
    if not stations:
        raise ValueError("no electrical poles")
    points = set(stations.values())
    xs, ys = map(set, zip(*points))
    if rectangular and len(points) != len(xs) * len(ys):
        raise ValueError("missing intersection on aligned grid")
    adjacent = defaultdict(set)
    for a, i, z, j in b.wires:
        if i != 5 and j != 5:
            continue
        if i != j or a not in stations or z not in stations:
            raise ValueError("invalid copper connection")
        x, y = stations[a]
        u, v = stations[z]
        if a == z or z in adjacent[a]:
            raise ValueError("invalid or duplicate copper wire")
        if (x - u) ** 2 + (y - v) ** 2 > power.reach**2:
            raise ValueError("overlong grid wire")
        if rectangular and x != u and y != v:
            raise ValueError("non-orthogonal grid wire")
        adjacent[a].add(z)
        adjacent[z].add(a)
    seen = set()
    todo = {next(iter(stations))}
    while todo:
        i = todo.pop()
        seen.add(i)
        todo.update(adjacent[i] - seen)
    if len(seen) != len(stations):
        raise ValueError("disconnected grid")
    if any(len(ids) > 5 for ids in adjacent.values()):
        raise ValueError("too many copper wires on a pole")
    from math import floor

    covered = {
        (a, c)
        for x, y in points
        for a in range(floor(x) - power.lo, floor(x) + power.hi)
        for c in range(floor(y) - power.lo, floor(y) + power.hi)
    }
    for e in b.entities:
        if electrical(e) and covered.isdisjoint(tiles(e)):
            raise ValueError(f"no power for {e['name']} at {e['position']}")
    return sorted(xs), sorted(ys)
