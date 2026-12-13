"""Fit nonuniform Cartesian power axes and adjust production-cell origins together."""

from collections import defaultdict
from dataclasses import dataclass
from functools import lru_cache
from itertools import combinations

from fbg.board import move
from fbg.placement.grid import bits


@dataclass
class Domain:
    bounds: tuple
    moves: list
    masks: list
    original: dict


def domains(points, w, h, power, reach=2):
    """Encode blocked station columns for each row of a movable production cell."""
    result = []
    for c, x, y, _, _ in points:
        a, t, u, v = c.bounds()
        bounds = x + a, y + t, x + u, y + v
        pads = set(c.board.occ) | c.board.reserved
        for ports, sign in ((c.inputs, -1), (c.outputs, 1)):
            pads.update(move(p.pin.at(), p.pin.d, sign) for p in ports)
        blocked = defaultdict(int)
        for i, j in pads:
            for m in range(power.size):
                blocked[j + y + m] |= ((1 << power.size) - 1) << max(0, i + x)
        moves = []
        masks = []
        for dx in range(-reach, reach + 1):
            for dy in range(-reach, reach + 1):
                if abs(dx) + abs(dy) > reach + 1:
                    continue
                if not (1 <= x + a + dx and x + u + dx < w and 0 <= y + t + dy and y + v + dy <= h):
                    continue
                moves.append((dx, dy))
                masks.append({r + dy: (q << dx if dx >= 0 else q >> -dx) for r, q in blocked.items()})
        if not moves:
            raise ValueError("no origin for production cell")
        result.append(Domain(bounds, moves, masks, dict(blocked)))
    return result


def intervals(groups, lo, hi, w, h, power, width=16):
    """Beam over horizontal axes, using the exact column cover for each partial grid."""
    import numpy as np

    step = min(int(power.reach), power.hi + power.lo)
    full = ((1 << (hi + 1)) - 1) ^ ((1 << lo) - 1)
    fixed = [0] * h
    hard = [0] * h
    for g in groups:
        for y, mask in g.original.items():
            if not 0 <= y < h:
                continue
            fixed[y] |= mask
            certain = mask
            for other in g.masks:
                certain &= other.get(y, 0)
            hard[y] |= certain

    @lru_cache(maxsize=None)
    def reachable(mask):
        x = power.lo - step
        while x < w - power.hi:
            last = (mask & ((1 << (x + step + 1)) - 1)).bit_length() - 1
            if last <= x or last < 0:
                return False
            x = last
        return True

    valid = [y for y in range(power.size - 1, h) if reachable(full & ~hard[y])]
    if not valid:
        return
    cost = np.zeros((h, w), dtype=np.int32)
    for y in valid:
        for x in bits((fixed[y] | hard[y]) & full):
            cost[y, x] = 100000 if hard[y] & (1 << x) else 270

    def rank(candidates):
        # Vectorized shortest path. Each window contains a station on every selected axis.
        weight = np.array([v[2] for v in candidates])
        score = np.stack([v[0] for v in candidates]) + weight[:, None] * 90
        out = np.full_like(score, 10000000)
        for x in range(lo, hi + 1):
            if x <= power.lo:
                out[:, x] = score[:, x]
            else:
                out[:, x] = score[:, x] + out[:, max(lo, x - step) : x].min(axis=1)
        return out[:, w - power.hi : hi + 1].min(axis=1)

    layers = {}
    final = []
    for y in valid:
        states = []
        if y <= power.lo:
            states.append((cost[y], (y,), 1, full & ~hard[y], 0))
        for prev in range(max(0, y - step), y - power.size + 1):
            for z, ys, n, allowed, loss in layers.get(prev, ()):
                after = allowed & ~hard[y]
                if not reachable(after):
                    continue
                states.append((z + cost[y], ys + (y,), n + 1, after, loss + (step - y + prev) ** 2))
        if not states:
            continue
        values = rank(states)
        ordered = sorted(zip(values, states), key=lambda v: (int(v[0]) + v[1][4], v[1][1]))
        layers[y] = [v for _, v in ordered[:width]]
        if y >= h - power.hi:
            final.extend((int(q) + s[4], s[1]) for q, s in ordered[:width])
    for _, ys in sorted(final):
        yield ys


def separations(groups):
    """Preserve the order of neighbouring cells and their common beacon strips."""
    for i, j in combinations(range(len(groups)), 2):
        left = groups[i].bounds
        right = groups[j].bounds
        options = []
        for d in (0, 1):
            for a, b, x, y in ((i, j, left, right), (j, i, right, left)):
                gap = y[d] - x[d + 2]
                options.append((gap, d, a, b))
        gap, d, a, b = max(options)
        if gap >= 8:
            continue
        yield a, b, d, gap


def select(groups, ys, lo, hi, w, power, *, limit=1.5, obstacles=(), guard=2):
    """For fixed rows, choose every column and one translation per cell by MILP."""
    import numpy as np
    from scipy.optimize import Bounds, LinearConstraint, milp
    from scipy.sparse import coo_matrix

    cost = []
    bounds = []
    rows, cols, coeff, rhs = [], [], [], []

    def var(price):
        cost.append(float(price))
        bounds.append(1)
        return len(cost) - 1

    def le(terms, b):
        for i, c in terms:
            if c:
                rows.append(len(rhs))
                cols.append(i)
                coeff.append(c)
        rhs.append(b)

    xs = {x: var(1 + 0.0001 * abs(2 * x - w)) for x in range(lo, hi + 1)}
    step = min(int(power.reach), power.hi + power.lo)
    if hi < w - power.hi or lo > power.lo:
        return
    for x in range(power.lo, w - power.hi + step):
        le([(xs[j], -1) for j in range(max(lo, x - step + 1), min(x, hi) + 1)], -1)
    for x in xs:
        if power.size > 1:
            le([(xs[j], 1) for j in range(x, min(hi + 1, x + power.size))], 1)
    indices = []
    for a, g in enumerate(groups):
        offsets = defaultdict(list)
        moves = []
        for (dx, dy), masks in zip(g.moves, g.masks, strict=True):
            k = var(0.13 * abs(dx) + 0.22 * abs(dy))
            moves.append((k, dx, dy))
            mask = 0
            for y in ys:
                mask |= masks.get(y, 0)
            for x in bits(mask):
                if x in xs:
                    offsets[x].append(k)
        indices.append(moves)
        le([(k, 1) for k, _, _ in moves], 1)
        le([(k, -1) for k, _, _ in moves], -1)
        for x, blocked in offsets.items():
            if len(blocked) == len(moves):
                bounds[xs[x]] = 0
            else:
                le([(xs[x], 1)] + [(k, 1) for k in blocked], 1)
    for i, j, d, gap in separations(groups):
        terms = [(r[0], r[d + 1]) for r in indices[i]] + [(r[0], -r[d + 1]) for r in indices[j]]
        keep = 3 if d else 2
        le(terms, gap - min(gap, guard, keep))
        if gap >= keep and guard < keep:
            extra = var(1.75)
            le(terms + [(extra, -keep)], gap - keep)
    for x in obstacles:
        if x in xs:
            bounds[xs[x]] = 0
    mat = coo_matrix((coeff, (rows, cols)), shape=(len(rhs), len(cost))).tocsc()
    solution = milp(
        cost,
        integrality=1,
        bounds=Bounds(0, bounds),
        constraints=LinearConstraint(mat, -np.inf, rhs),
        options={"time_limit": limit, "mip_rel_gap": 0.015, "node_limit": 32},
    )
    if solution.x is None:
        return
    columns = [x for x, k in xs.items() if solution.x[k] > 0.5]
    shifts = [next((dx, dy) for k, dx, dy in row if solution.x[k] > 0.5) for row in indices]
    return float(solution.fun), columns, shifts


def fit(points, w, h, power, *, reach=2, attempts=10, guard=2, index=0):
    groups = domains(points, w, h, power, reach)
    lo = min(power.lo, max(5, power.size))
    hi = max(w - power.hi, w - 4)
    tried = 0
    for ys in intervals(groups, lo, hi, w, h, power):
        solution = select(groups, ys, lo, hi, w, power, guard=guard)
        tried += 1
        if solution:
            if not index:
                _, xs, shifts = solution
                moved = [
                    (c, x + dx, y + dy, u + dx, v + dy)
                    for (dx, dy), (c, x, y, u, v) in zip(shifts, points, strict=True)
                ]
                return moved, [(x, y) for x in xs for y in ys]
            index -= 1
        if tried >= attempts:
            break
    raise ValueError("no common axes after moving production cells")


def register(g, points, w, h, f, power):
    """Freeze translations for previews, reroutes and bank placement retries."""
    from fbg.placement.grid import grid

    if not hasattr(g, "_grids"):
        g._grids = {}
    key = (
        power,
        w,
        h,
        f.grid_freedom,
        f.grid_variant,
        tuple(
            (c.index, x, y, tuple((t.pin.x, t.pin.y, t.pin.d) for t in c.inputs + c.outputs))
            for c, x, y, _, _ in points
        ),
    )
    if key not in g._grids:
        if w <= power.lo + power.hi or h <= power.lo + power.hi:
            from fbg.board import Board
            from fbg.placement.floorplan import append

            b = Board()
            blocked = set()
            for c, x, y, _, _ in points:
                append(b, c, x, y)
                for ports, sign in ((c.inputs, -1), (c.outputs, 1)):
                    blocked.update(move(p.pin.at(x, y), p.pin.d, sign) for p in ports)
            stations = grid(b, w, h, blocked, [], power=power)
            result = points
        else:
            result, stations = fit(points, w, h, power, reach=f.grid_freedom, index=f.grid_variant, guard=3)
        shifts = [(x - a, y - b) for (_, x, y, _, _), (_, a, b, _, _) in zip(result, points, strict=True)]
        g._grids[key] = (shifts, stations)
    shifts, stations = g._grids[key]
    moved = [
        (c, x + dx, y + dy, u + dx, v + dy)
        for (dx, dy), (c, x, y, u, v) in zip(shifts, points, strict=True)
    ]
    return moved, stations
