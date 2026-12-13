"""Regularize beacon runs while preserving each machine's exact effect count."""

from collections import defaultdict
from math import ceil, floor

from fbg.board import tiles
from fbg.placement.beacons import zone
from fbg.planning.model import MACH
from fbg.reports.analytics import overlaps


def centers(b):
    return {
        (floor(e["position"]["x"]), floor(e["position"]["y"])): e
        for e in b.entities
        if e["name"] == "beacon"
    }


def joins(points):
    """Nearby beacons share a stripe when their transverse projections overlap."""
    for x, y in sorted(points):
        for length in (3, 4, 5):
            for offset in range(-2, 3):
                for q in ((x + length, y + offset), (x + offset, y + length)):
                    if q in points:
                        yield (x, y), q, abs(offset), length


def regularity(points):
    straight = stagger = contacts = 0
    for _, _, offset, distance in joins(points):
        if offset:
            stagger += 1
        else:
            straight += 1
            contacts += int(distance == 3)
    return dict(beacon_joins=straight, beacon_touching=contacts, beacon_stagger=stagger)


def influence(b):
    covered = defaultdict(set)
    for e in b.entities:
        if e["name"] not in MACH:
            continue
        x, y = e["position"]["x"] - 0.5, e["position"]["y"] - 0.5
        r = MACH[e["name"]]["size"] / 2 + 4
        for u in range(ceil(x - r), floor(x + r) + 1):
            for v in range(ceil(y - r), floor(y + r) + 1):
                covered[u, v].add(e["entity_number"])
    return covered


def options(b, power, old, limit):
    """All moves have the same set of recipients, including the recipe-controlled machines."""
    x_min, t, r, z = b.bounds()
    buildings = {p for p, e in b.occ.items() if e["name"] != "beacon"}
    occupied = buildings | b.reserved
    heaters = {p for p, e in b.occ.items() if e["name"] in ("heat-pipe", "heat-interface")}
    covered = set()
    for e in b.entities:
        if e["name"] == power.pole:
            x, y = map(floor, (e["position"]["x"], e["position"]["y"]))
            covered.update(
                (u, v) for u in range(x - power.lo, x + power.hi) for v in range(y - power.lo, y + power.hi)
            )
    links = influence(b)
    wired = {n for i, _, j, _ in b.wires for n in (i, j)}
    # Keep tunnels with surface obstructions covered throughout the exchange.
    constraints = []
    for (x, y, d, tier), (a, k) in b.jumps.items():
        if tier == "pipe" or (x, y) != a:
            continue
        inside = {
            (i, j)
            for i in range(min(x, k[0]), max(x, k[0]) + 1)
            for j in range(min(y, k[1]), max(y, k[1]) + 1)
        } - {a, k}
        if inside and inside.isdisjoint(buildings) and any(p in b.occ for p in inside):
            constraints.append(inside)
    choices = {}
    for p, e in old.items():
        x, y = p
        choices[p] = [p]
        if e["entity_number"] in wired:
            continue
        for u in range(max(x_min + 2, x - limit), min(r - 2, x + limit + 1)):
            for v in range(max(t + 1, y - limit), min(z - 1, y + limit + 1)):
                q = u, v
                if q == p or links.get(p) != links.get(q):
                    continue
                pad = zone(u, v)
                if heaters and not any(
                    (i, j) in heaters for i in range(u - 2, u + 3) for j in range(v - 2, v + 3)
                ):
                    continue
                if occupied.isdisjoint(pad) and not covered.isdisjoint(pad):
                    choices[p].append(q)
    return choices, constraints


def regularize(b, power, limit=3, seconds=1.5):
    """Joint assignment with linearized pair rewards and lazy cuts on parallel bands."""
    import numpy as np
    from scipy.optimize import Bounds, LinearConstraint, milp
    from scipy.sparse import coo_matrix

    old = centers(b)
    before = regularity(old)
    info = dict(moved=0, before=before, after=before)
    if len(old) < 2:
        return info
    moves, tunnels = options(b, power, old, limit)
    fixed = set()
    while True:
        frozen = {p for p, ps in moves.items() if len(ps) == 1}
        if frozen == fixed:
            break
        fixed = frozen
        blocked = {t for p in fixed for t in zone(*p)}
        for p, sites in moves.items():
            if p not in fixed:
                moves[p] = [q for q in sites if blocked.isdisjoint(zone(*q))]
    if len(fixed) == len(old):
        return info
    cost = []
    edges = defaultdict(list)
    by_site = defaultdict(list)
    cells = defaultdict(list)
    rows, columns, values, lower, upper = [], [], [], [], []

    def add(terms, lo, hi):
        for k, v in terms:
            rows.append(len(lower))
            columns.append(k)
            values.append(v)
        lower.append(lo)
        upper.append(hi)

    for p in sorted(old):
        for q in moves[p]:
            k = len(cost)
            edges[p].append((q, k))
            by_site[q].append(k)
            cost.append(0.001 * (abs(p[0] - q[0]) + abs(p[1] - q[1])))
            for pos in zone(*q):
                cells[pos].append(k)
        add(((i, 1) for _, i in edges[p]), 1, 1)
    for clique in sorted({tuple(v) for v in cells.values() if len(v) > 1}):
        add(((i, 1) for i in clique), 0, 1)
    for tunnel in tunnels:
        cover = set(i for t in tunnel for i in cells[t])
        if not cover:
            raise ValueError("missing underground cover")
        add(((i, 1) for i in cover), 1, np.inf)
    aligned = []
    staggered = []
    for p, q, offset, d in joins(by_site):
        if p in fixed and q in fixed:
            continue
        k = len(cost)
        if offset:
            cost.append(1.0)
            staggered.append(k)
            add([(i, 1) for i in by_site[p] + by_site[q]] + [(k, -1)], -np.inf, 1)
        else:
            cost.append(-2.0 - (d == 3))
            aligned.append(k)
            for site in (p, q):
                add([(i, 1) for i in by_site[site]] + [(k, -1)], 0, np.inf)
    # An equivalent layout is always feasible. Avoid reducing the number of
    # straight neighbors just to remove an offset pair by separating it.
    static = regularity(fixed)
    add(((i, 1) for i in aligned), before["beacon_joins"] - static["beacon_joins"], np.inf)
    add(((i, 1) for i in staggered), 0, before["beacon_stagger"] - static["beacon_stagger"])
    parallel = sum(r - x_min for x_min, _, r, _ in overlaps(old))
    integrality = np.ones(len(cost))
    for _ in range(5):
        matrix = coo_matrix((values, (rows, columns)), shape=(len(lower), len(cost))).tocsc()
        solution = milp(
            cost,
            integrality=integrality,
            bounds=Bounds(0, 1),
            constraints=LinearConstraint(matrix, lower, upper),
            options={"time_limit": seconds},
        )
        if solution.x is None:
            break
        selected = {p: q for p in edges for q, i in edges[p] if solution.x[i] > 0.5}
        after = regularity(set(selected.values()))
        if (
            len(selected) != len(old)
            or len(set(selected.values())) != len(old)
            or after["beacon_stagger"] > before["beacon_stagger"]
            or after["beacon_joins"] < before["beacon_joins"]
        ):
            break
        runs = list(overlaps(set(selected.values())))
        if sum(r - x_min for x_min, _, r, _ in runs) > parallel:
            for x, y, u, v in runs:
                sites = [q for q in selected.values() if x - 1 <= q[0] <= u and q[1] in (y + 1, v - 2)]
                if sites and not all(p in old for p in sites):
                    add(((i, 1) for p in sites for i in by_site[p]), 0, len(sites) - 1)
            continue
        if before == after:
            break
        changed = {p: q for p, q in selected.items() if p != q}
        for p in changed:
            for t in tiles(old[p]):
                del b.occ[t]
        for p, (x, y) in changed.items():
            e = old[p]
            e["position"] = dict(x=x + 0.5, y=y + 0.5)
            for t in tiles(e):
                if t in b.occ:
                    raise ValueError("beacon exchange overlap")
                b.occ[t] = e
        info.update(moved=len(changed), after=after)
        break
    return info
