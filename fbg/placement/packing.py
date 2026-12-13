"""Pack machine cores in strips. The gaps between the strips admit shared beacons."""

from collections import defaultdict
from functools import lru_cache
from math import ceil, floor, sqrt
from random import Random

from fbg.planning.model import MACH


def core(c):
    left, top, right, bottom = c.bounds()
    # Small inlet elbows may extend one square into the tower band.
    if c.kind == "row" and c.needs:
        m = c.needs[0][2][0]
        center = floor(m["position"]["y"])
        lo = center - MACH[m["name"]]["size"] // 2
        top = max(top, min(lo - 2, top + 1))
    return left, top, right - left, bottom - top


def boundary_weights(g):
    """Propagate physical terminal demand through logical split and merge nodes."""
    sources = defaultdict(list)
    dest = defaultdict(list)
    for a, z in g.edges:
        sources[z.owner].append(a)
        dest[a.owner].append(z)

    def measure(points, adjacency):
        mass = defaultdict(float)

        def visit(t, weight):
            c = g.cells[t.owner]
            if c.kind in ("fork", "join"):
                ports = adjacency[t.owner]
                for other in ports:
                    visit(other, weight / len(ports))
            else:
                mass[c.index] += weight

        for p in points:
            visit(p, 0.5 + float(p.rate) / 240)
        return mass

    raw = measure(g.external, dest)
    exits = measure((a for a, z in g.edges if g.cells[z.owner].kind == "goal"), sources)
    return raw, exits


def strips(g, f, cells, goals, distance, inlet_height):
    rng = Random(f.seed)
    dims = {c.index: core(c) for c in cells}
    weights = {i: w + f.gap for i, (_, _, w, h) in dims.items()}
    spans = {i: ceil((h + f.aisle) / (8 + f.aisle)) if h > 11 else 1 for i, (_, _, w, h) in dims.items()}
    if f.contour:
        pitch = sorted(h + 3 for _, _, _, h in dims.values())[len(dims) // 2]
        spans = {i: max(1, round((h + 3) / pitch)) for i, (_, _, w, h) in dims.items()}
    length = sum(w * spans[i] for i, w in weights.items())
    count = f.rows or round(sqrt(length / (f.aspect * (7 + f.aisle))))
    count = max(max(spans.values()), min(len(cells), count))
    target = length / count
    fill = [0] * count
    levels = [0] * count
    ends = [[0] * count, [0] * count]
    heavy = []
    bands = [[] for _ in range(count)]
    jitter = {c.index: rng.uniform(-0.8, 0.8) if f.seed else 0 for c in cells}
    raw, exits = boundary_weights(g)

    def side(c):
        i = c.index
        if f.regional:
            return int(raw[i] <= exits[i])
        return int(exits[i] > 0 or raw[i] == 0)

    # Place inflexible long spans first. The height term favors aligned contacts across the band.
    for c in sorted((c for c in cells if spans[c.index] > 1), key=lambda c: -weights[c.index]):
        i = c.index
        span = spans[i]
        end = side(c)
        _, fy = distance(i)

        def capacity(j):
            offset = max(ends[end][j : j + span])
            cost = max(fill[k] + offset - ends[end][k] for k in range(j, j + span))
            return (cost + abs(j + span / 2 - count * fy) * 5, j)

        j = min(range(count - span + 1), key=capacity)
        offset = max(ends[end][j : j + span])
        for k in range(j, j + span):
            fill[k] += offset + weights[i] - ends[end][k]
            ends[end][k] = offset + weights[i]
            levels[k] = max(levels[k], 7)
        heavy.append((c, end, j, span, offset))
    if f.supply_order and heavy and not f.regional:
        # Reorder multi-row blocks only where their strip intervals overlap.
        mass = defaultdict(float)
        raw = defaultdict(list)
        for a, z in g.edges:
            raw[a.owner].append(z)

        def feed(t):
            if g.cells[t.owner].kind in ("fork", "join"):
                for pin in raw[t.owner]:
                    feed(pin)
            else:
                mass[t.owner] += float(t.rate)

        for t in g.external:
            feed(t)
        arranged = []
        claims = [[0] * count, [0] * count]
        for c, end, j, span, unused in sorted(
            heavy, key=lambda row: (1 if row[1] else -1) * mass[row[0].index]
        ):
            offset = max(claims[end][j : j + span])
            arranged.append((c, end, j, span, offset))
            for k in range(j, j + span):
                claims[end][k] = offset + weights[c.index]
        if max(sum(v) for v in zip(*claims)) <= max(fill):
            heavy = arranged
            ends = claims
            fill = list(map(sum, zip(*claims)))
    order = sorted(
        (c for c in cells if spans[c.index] == 1),
        key=lambda c: (
            -dims[c.index][3] if f.align else 0,
            -weights[c.index],
            distance(c.index)[0],
            jitter[c.index],
        ),
    )
    for c in order:
        i = c.index
        depth, fy = distance(i)
        if c.kind == "fluid":
            fy = 0.6
        _, _, w, h = dims[i]
        desired = (count * fy - 0.5) + jitter[i]

        def score(j):
            gap = max(0, fill[j] + weights[i] - target)
            height = max(0, h - levels[j]) if bands[j] else 0
            if f.align:
                mismatch = 0 if levels[j] == h and bands[j] else 1 if not bands[j] else 2
                return (gap * 16 + fill[j] * 0.11 + abs(j - desired) * 1.8 + 45 * mismatch, j)
            return (gap * 7 + fill[j] * 0.45 + abs(j - desired) * 8 + height * 6, j)

        j = min(range(count), key=score)
        fill[j] += weights[i]
        levels[j] = max(levels[j], h)
        bands[j].append(c)
    # Pairwise exchanges reduce peak strip length while preserving flow direction.
    for _ in range(8):
        j = max(range(count), key=lambda j: fill[j])
        best = None
        for a in bands[j]:
            for k in range(count):
                if k == j or fill[k] >= fill[j] - 1:
                    continue
                for b in [None] + bands[k]:
                    if f.align and (
                        dims[a.index][3] > levels[k] or b is not None and dims[b.index][3] > levels[j]
                    ):
                        continue
                    delta = weights[a.index] - (weights[b.index] if b else 0)
                    if delta <= 0 or fill[k] + delta >= fill[j]:
                        continue
                    loss = abs(fill[j] - fill[k] - 2 * delta)
                    loss += 4 * abs(j - k) + 3 * max(0, dims[a.index][3] - levels[k])
                    if best is None or best[0] > loss:
                        best = loss, a, b, k, delta
        if best is None:
            break
        _, a, b, k, delta = best
        bands[j].remove(a)
        bands[k].append(a)
        if b is not None:
            bands[k].remove(b)
            bands[j].append(b)
        fill[j] -= delta
        fill[k] += delta
    levels = [max((dims[c.index][3] for c in band), default=7) for band in bands]
    for c, end, j, span, offset in heavy:
        shortage = dims[c.index][3] - sum(levels[j : j + span]) - f.aisle * (span - 1)
        for step in range(shortage):
            levels[j + step % span] += 1
    longest = max(fill)
    for band in bands:
        band.sort(key=lambda c: -100 if c.kind == "fluid" else -distance(c.index)[0])
    shift, extend, parts = split_bands(bands, weights, ends, longest, f.inset)
    longest += extend
    width = longest - f.gap + 2 * f.border + 8
    height = max(sum(levels) + f.aisle * (count - 1) + 2 * f.border, len(goals) * 4 + 4, inlet_height)
    coords = []
    y = f.border
    for c, end, j, span, offset in heavy:
        left, t, w, h = dims[c.index]
        x = width - f.border - 6 - w - offset - shift if end else f.border + 2 + offset
        top = f.border + sum(levels[:j]) + j * f.aisle
        top += (sum(levels[j : j + span]) + f.aisle * (span - 1) - h) // 2
        coords.append((c, x - left, top - t, x + w // 2, top + h // 2))
    boxes = []
    members = []
    for j, band in enumerate(bands):
        start = f.border + 2 + ends[0][j]
        capacity = longest - ends[0][j] - ends[1][j]
        if j in parts:
            members.append([c for c in band if c.index not in parts[j]])
            members.append([c for c in band if c.index in parts[j]])
            boxes.append((start, y, capacity - shift, levels[j]))
            boxes.append((f.border + 2 + longest - shift, y, shift, levels[j]))
        else:
            boxes.append((start, y, capacity, levels[j]))
            members.append(band)
        y += levels[j] + f.aisle
    if f.anneal:
        members = anneal(g, f, dims, members, boxes, coords, goals, width, height)
    for (start, y, capacity, level), band in zip(boxes, members):
        free = capacity - sum(weights[c.index] for c in band)
        if free < 0:
            raise ValueError("strip exceeds capacity")
        x = start + (free // 2 if len(band) == 1 else 0)
        for k, c in enumerate(band):
            left, t, w, h = dims[c.index]
            offset = (level - h) // 2
            coords.append((c, x - left, y - t + offset, x + w // 2, y + offset + h // 2))
            x += weights[c.index]
            if len(band) > 1:
                x += (k + 1) * free // (len(band) - 1) - k * free // (len(band) - 1)
    if f.squeeze or f.stitch:
        coords, height = compact(coords, dims, f, inlet_height, len(goals))
        if f.stitch:
            coords = stitch(coords, dims, f, height)
    return width, height, coords


def split_bands(bands, weights, ends, longest, inset):
    """Insert a multi-row block between two stretches of ordinary cells.

    Subset sums bound the extra horizontal space required to create a common cut.
    """
    if not inset or not any(ends[1]):
        return 0, 0, {}
    options = {}
    for j, end in enumerate(ends[1]):
        if not end:
            continue
        states = {0: ()}
        for c in reversed(bands[j]):
            for length, ids in list(states.items()):
                states.setdefault(length + weights[c.index], ids + (c.index,))
        options[j] = states
    bound = min(longest - ends[0][j] - ends[1][j] for j in options)
    answer = None
    for shift in range(12, bound - 6):
        parts = {}
        extend = 0
        for j, states in options.items():
            chosen = max(k for k in states if k <= shift)
            parts[j] = set(states[chosen])
            slack = longest - ends[0][j] - ends[1][j] - max(states)
            extend = max(extend, shift - chosen - slack)
        cost = abs(shift - inset * longest) + 9 * extend
        if answer is None or cost < answer[0]:
            answer = (cost, shift, extend, parts)
    return answer[1:] if answer else (0, 0, {})


def separations(order, dims):
    """Vertical cuts retain a shared tower band only between working faces.

    Cell-local towers and remote terminal stubs occupy their actual columns.
    A long feeder can pass through the recess of an adjacent cell.
    """
    from fbg.board import move

    outlines = []
    cores = []
    for c, x, _, _, _ in order:
        left, t, w, h = dims[c.index]
        local = set(c.board.occ) | c.board.reserved
        for ports, sign in ((c.inputs, -1), (c.outputs, 1)):
            local.update(move(p.pin.at(), p.pin.d, sign) for p in ports)
        hard = defaultdict(list)
        for u, v in local:
            hard[x + u].append(v - t)
        outlines.append({u: (min(v), max(v)) for u, v in hard.items()})
        faces = []
        for e in c.board.entities:
            if e["name"] in MACH:
                center = e["position"]["y"] - t
                half = MACH[e["name"]]["size"] * 0.5
                faces.extend((int(center - half) - 2, int(center + half) + 1))
        if faces:
            lo, hi = max(0, min(faces)), min(h - 1, max(faces))
        else:
            lo, hi = 0, h - 1
        cores.append((x + left, x + left + w, lo, hi))
    arcs = {}
    for i, (a, b, lower, _) in enumerate(cores):
        for j, (x_min, r, _, upper) in enumerate(cores[:i]):
            shared = outlines[i].keys() & outlines[j].keys()
            clearance = max((outlines[j][k][1] + 1 - outlines[i][k][0] for k in shared), default=0)
            if x_min <= b and a <= r:
                clearance = max(clearance, upper + 4 - lower)
            if clearance > 0:
                arcs[j, i] = clearance
    return arcs


def interlock(coords, dims, f, channels, goals):
    order = sorted(coords, key=lambda p: p[2] + dims[p[0].index][1])
    arcs = separations(order, dims)
    top = [f.border] * len(order)
    for (j, i), span in arcs.items():
        top[i] = max(top[i], top[j] + span)
    height = max(y + dims[c.index][3] for y, (c, *_) in zip(top, order))
    return [
        (c, x, y - dims[c.index][1], cx, y + dims[c.index][3] // 2)
        for y, (c, x, _, cx, _) in zip(top, order)
    ], max(height + f.border, channels, 4 * goals + 4)


def compact(coords, dims, f, channels, goals):
    """The longest path of vertical separations defines a feasible lower contour."""
    if f.interlock:
        return interlock(coords, dims, f, channels, goals)
    bottom = defaultdict(lambda: f.border)
    points = []
    for c, x, y, cx, cy in sorted(coords, key=lambda p: p[2] + dims[p[0].index][1]):
        left, t, w, h = dims[c.index]
        span = range(x + left, x + left + w)
        top = max(bottom[i] for i in span)
        points.append((c, x, top - t, cx, top + h // 2))
        for i in range(x + left - 1, x + left + w + 1):
            bottom[i] = max(bottom[i], top + h + 3)
    return points, max(max(bottom.values()) - 3 + f.border, channels, 4 * goals + 4)


def stitch(coords, dims, f, height):
    """Exchange vertical slack between shelves without increasing the bounding rectangle.

    Each arc enforces non-overlap. An additional upper bound activates a reward
    when a common beacon center exists between the two machine faces.
    """
    import numpy as np
    from scipy.optimize import Bounds, LinearConstraint, milp
    from scipy.sparse import coo_matrix

    n = len(coords)
    bounds = []
    units = []
    arcs = {}
    for i, (c, x, y, _, _) in enumerate(coords):
        left, t, w, h = dims[c.index]
        bounds.append((x + left, x + left + w, y + t, h))
        units.append(
            [
                (
                    x + e["position"]["x"] - 0.5,
                    e["position"]["y"] - t - 0.5,
                    MACH[e["name"]]["size"] / 2 + 4,
                )
                for e in c.board.entities
                if e["name"] in MACH
            ]
        )
        for j, (u, v, _, other) in enumerate(bounds[:i]):
            if u <= x + left + w and x + left <= v:
                arcs[j, i] = other + 3
    if f.interlock:
        arcs = separations(coords, dims)
    if n < 2:
        return coords
    # Earliest and latest feasible starts give a tight relaxation for each indicator.
    lower = [f.border] * n
    upper = [height - f.border - h for _, _, _, h in bounds]
    for (i, j), gap in arcs.items():
        lower[j] = max(lower[j], lower[i] + gap)
    for (i, j), gap in reversed(arcs.items()):
        upper[i] = min(upper[i], upper[j] - gap)
    if lower == upper or any(a > z for a, z in zip(lower, upper)):
        return coords
    values = [0.001] * n
    rr, cc, coef, rhs = [], [], [], []

    def le(terms, high):
        for k, v in terms:
            rr.append(len(rhs))
            cc.append(k)
            coef.append(v)
        rhs.append(high)

    for (i, j), gap in arcs.items():
        le([(i, 1), (j, -1)], -gap)
        bonus = defaultdict(float)
        for x, y, r in units[i]:
            for u, v, s in units[j]:
                overlap = min(floor(x + r), floor(u + s)) - max(ceil(x - r), ceil(u - s)) + 1
                limit = floor(y + r) - ceil(v - s)
                if overlap >= 2 and max(gap, lower[j] - upper[i]) <= limit < upper[j] - lower[i]:
                    bonus[limit] += min(1, overlap / 6)
        for limit, gain in bonus.items():
            aux = len(values)
            values.append(-gain)
            lower.append(0)
            upper.append(1)
            change = upper[j] - lower[i] - limit
            le([(j, 1), (i, -1), (aux, change)], limit + change)
    if len(values) == n:
        return coords
    matrix = coo_matrix((coef, (rr, cc)), shape=(len(rhs), len(values))).tocsc()
    result = milp(
        values,
        integrality=np.ones(len(values)),
        bounds=Bounds(lower, upper),
        constraints=LinearConstraint(matrix, -np.inf, rhs),
        options={"time_limit": 0.25},
    )
    if result.x is None:
        return coords
    shifts = [round(result.x[i]) - bounds[i][2] for i in range(n)]
    return [(c, x, y + s, cx, cy + s) for (c, x, y, cx, cy), s in zip(coords, shifts)]


@lru_cache(maxsize=128)
def order_for(program, payload):
    """Share an immutable annealing result between screening, cropping and rerouting."""
    import json
    import subprocess

    result = subprocess.run(
        [str(program)], input=payload.encode(), capture_output=True, check=True, timeout=30
    )
    return float(result.stderr), tuple(tuple(v) for v in json.loads(result.stdout))


def anneal(g, f, dims, bands, boxes, placed, goals, width, height):
    from fbg.routing.router import executable

    pos = {c.index: (x, y) for c, x, y, _, _ in placed}
    pos.update({c.index: (width - 5, int((j + 0.5) * height / len(goals))) for j, c in enumerate(goals)})
    adjacency = defaultdict(list)
    for a, z in g.edges:
        adjacency[a.owner].append((a, z))
        if g.cells[a.owner].kind == "fan" and z.owner in pos:
            pos[z.owner] = (width - 5, pos[a.owner][1] + a.pin.y)
    from fbg.reports.metrics import transport_weights

    values = transport_weights(g.p) if f.inventory else {}
    nets = []
    interchangeable = defaultdict(list)
    banks = defaultdict(list)
    pins = []

    def paths(a, z, weight, exchangeable=True):
        if g.cells[z.owner].kind in ("fork", "join"):
            for t, u in adjacency[z.owner]:
                paths(a, u, weight * (0.75 if len(adjacency[z.owner]) > 1 else 0.86), False)
        else:
            if a is None:
                row = (len(g.cells), z.owner, z.pin.x, 0)
            else:
                row = (a.owner, z.owner, z.pin.x - a.pin.x, z.pin.y - a.pin.y)
            if a and exchangeable and g.cells[z.owner].kind != "goal":
                interchangeable[a.item, a.rate].append(len(nets))
            pins.append(
                (a.pin.x, a.pin.y, a.pin.d // 4, z.pin.d // 4) if a else (0, z.pin.y, 1, z.pin.d // 4)
            )
            nets.append((*row, round(100 * weight)))

    for a, z in g.edges:
        if g.cells[a.owner].kind not in ("fork", "join"):
            paths(a, z, values.get(a.item, 1.0))
    for t in g.external:
        first = len(nets)
        paths(None, t, 0.75 + f.locality * 0.5 + f.intake * (0.65 + float(t.rate) / 240))
        banks[t.item].extend(range(first, len(nets)))
    fluids = defaultdict(list)
    for c in g.cells:
        for name, points in c.fluids.items():
            fluids[name].extend((c.index, x, y) for x, y in points)
    data = [[f.seed, f.anneal, f.gap, len(g.cells)]]
    for i in range(len(g.cells)):
        data.append((*dims.get(i, (0, 0, 0, 0)), *pos.get(i, (0, 0))))
    data.append([len(boxes)])
    for box, group in zip(boxes, bands, strict=True):
        data.append([*box, len(group), *(c.index for c in group)])
    data.extend([[len(nets)], *nets, [len(fluids)]])
    for entries in fluids.values():
        data.append([len(entries), *(n for xyz in entries for n in xyz)])
    data.append([len(goals) if f.free_outputs else 0])
    if f.free_outputs:
        for goal in goals:
            feeds = [
                (a.owner, a.pin.y - z.pin.y)
                for a, z in g.edges
                if z.owner == goal.index and a.owner in dims
            ]
            data.append([goal.index, len(feeds), *(n for edge in feeds for n in edge)])
    data.append([round(f.locality * 100), len(fluids), *(int(k in g.p.raw) for k in fluids)])
    if f.exchange:
        groups = [v for v in interchangeable.values() if len(v) > 1]
        data.append([round(f.exchange * 100), len(groups)])
        data.extend([len(v), *v] for v in groups)
        data.extend(pins)
    else:
        data.append([0])
    if f.spines:
        if not f.exchange:
            raise ValueError("terminal offsets required for routing-aware annealing")
        data.append([round(100 * f.spines), len(banks)])
        data.extend([len(v), *v] for v in banks.values())
    best = None
    for run in range(f.restarts):
        data[0][0] = f.seed + 9277 * run
        payload = "\n".join(" ".join(map(str, v)) for v in data)
        score, order = order_for(executable("anneal"), payload)
        if best is None or score < best[0]:
            best = score, order
    return [[g.cells[i] for i in group] for group in best[1]]


def fit_frame(points, width, height, short_outlets=False):
    """Bring protruding footprints and mandatory exits inside a contracted rectangle."""
    from fbg.board import move
    from fbg.routing.router import RoutingError

    anchors = {}
    occupancy = defaultdict(set)
    profiles = {}
    limit = width - (3 if short_outlets else 2)
    for c, x, y, cx, cy in points:
        i = c.index
        local = set(c.board.occ) | c.board.reserved
        local.update(move(a.pin.at(), a.pin.d) for a in c.outputs)
        local.update(move(a.pin.at(), a.pin.d, -1) for a in c.inputs)
        profile = {(x + u, y + v) for u, v in local}
        profiles[i] = profile
        anchors[i] = (0, 0)
        for pt in profile:
            occupancy[pt].add(i)
    for i, profile in sorted(profiles.items(), key=lambda it: -len(it[1])):
        xs, ys = zip(*profile)
        west, east = 1 - min(xs), limit - max(xs)
        north, south = -min(ys), height - 1 - max(ys)
        if west <= 0 <= east and north <= 0 <= south:
            continue
        shifts = [
            (dx, dy)
            for dx in range(max(-8, west), min(8, east) + 1)
            for dy in range(max(-6, north), min(6, south) + 1)
        ]
        for dx, dy in sorted(shifts, key=lambda v: (abs(v[0]) + abs(v[1]), abs(v[1]), v)):
            moved = {(x + dx, y + dy) for x, y in profile}
            if any(occupancy.get(pt, set()) - {i} for pt in moved):
                continue
            for p in profile:
                occupancy[p].remove(i)
            for p in moved:
                occupancy[p].add(i)
            anchors[i] = (dx, dy)
            break
        else:
            raise RoutingError(f"cannot fit cell {i} inside contracted rectangle")
    result = []
    for c, x, y, cx, cy in points:
        dx, dy = anchors[c.index]
        result.append((c, x + dx, y + dy, cx + dx, cy + dy))
    return result


def horizontal(points, width, f):
    """Compress a fixed order with row-by-row profiles and reserved port escapes.

    Acyclic difference constraints give both extreme placements. Projecting
    proportional displacements onto the intervals redistributes unused clearance.
    """
    from fbg.board import V, move

    order = sorted(points, key=lambda p: p[1] + p[0].bounds()[0])
    profiles = []
    predecessors = defaultdict(list)
    successors = defaultdict(list)
    starts = []
    ends = []
    for j, (c, x, y, _, _) in enumerate(order):
        outline = defaultdict(list)

        def include(p):
            u, v = p
            outline[y + v].append(x + u)

        for p in set(c.board.occ) | c.board.reserved:
            include(p)
        for t in c.inputs:
            include(move(t.pin.at(), t.pin.d, -1))
        for t in c.outputs:
            include(move(t.pin.at(), t.pin.d))
        for pts in c.fluids.values():
            for p in pts:
                for d in V:
                    include(move(p, d))
        profile = {k: (min(xs), max(xs)) for k, xs in outline.items()}
        left = min(t[0] for t in profile.values())
        right = max(t[1] for t in profile.values())
        starts.append(min(0, max(2, f.border) - left))
        ends.append(max(0, width - 7 - right))
        for i, prior in enumerate(profiles):
            shared = profile.keys() & prior.keys()
            if not shared:
                continue
            gap = min(profile[k][0] - prior[k][1] - 1 for k in shared)
            # A protruding elbow can already sit in a neighbouring recess.
            bound = max(0, gap - 1)
            predecessors[j].append((i, bound))
            successors[i].append((j, bound))
            starts[j] = max(starts[j], starts[i] - bound)
        profiles.append(profile)
    trim = max(0, min(f.trim, min(v - u for u, v in zip(starts, ends))))
    for i in reversed(range(len(order))):
        ends[i] -= trim
        for j, bound in successors[i]:
            ends[i] = min(ends[i], ends[j] + bound)
    shifts = {}
    for j, (c, x, y, cx, _) in enumerate(order):
        lo = max([starts[j]] + [shifts[order[i][0].index] - gap for i, gap in predecessors[j]])
        if lo > ends[j]:
            raise ValueError("inconsistent horizontal spacing")
        shifts[c.index] = min(ends[j], max(lo, -round(trim * cx / width)))
    return width - trim, [
        (c, x + shifts[c.index], y, cx + shifts[c.index], cy) for c, x, y, cx, cy in points
    ]
