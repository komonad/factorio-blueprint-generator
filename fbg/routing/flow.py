"""Per-lane feasibility bounds for external solids on a routed board."""

from collections import Counter, defaultdict, deque
from dataclasses import dataclass
from itertools import combinations
from math import floor

from fbg.board import LOAD, belt_tier, move, opposite, tiles
from fbg.planning.model import MACH, REC, belt_rate, installed_rate
from fbg.routing.peephole import ahead, contacts, fed, ground
from fbg.synthesis.cells import beacon_count

# Scale down consumer demands for a conservative infeasibility certificate.
SCALE = 10000
SOURCE = "supply"
SINK = "demand"


def capacity(e, item=None):
    return belt_rate(item, belt_tier(e["name"])) / 2


def successors(b, p, lane):
    """Turns preserve left/right. A perpendicular merge writes to the adjacent lane."""
    e = b.occ[p]
    name = e["name"]
    d = ahead(e)
    if name.endswith("underground-belt") and e.get("type") == "input":
        yield b.jumps[*p, d % 8, belt_tier(name)][1], lane
        return
    target = move(p, d)
    other = b.occ.get(target)
    if not other or not other["name"].endswith(("transport-belt", "underground-belt", "splitter")):
        return
    heading = ahead(other)
    if heading == opposite(d) or (heading == d and other.get("type") == "output"):
        return
    if d != heading:
        if ground(other):
            if fed(b, target, heading) or fed(b, target, opposite(d)):
                lane = 0 if (d - heading) % 16 == 4 else 1
        else:
            # Treat uncommon side entries as free lane choice in the upper bound.
            yield target, 1 - lane
    yield target, lane


def network(b, starts, item=None):
    edges = {}
    todo = deque()
    for p in starts:
        for side in (0, 1):
            edges[SOURCE, ("in", p, side)] = capacity(b.occ[p], item)
            todo.append((p, side))
    seen = set()
    while todo:
        p, side = todo.popleft()
        if (p, side) in seen:
            continue
        seen.add((p, side))
        e = b.occ[p]
        limit = capacity(e, item)
        source = ("in", p, side)
        target = ("out", p, side)
        if e["name"].endswith("splitter"):
            shared = ("split", e["entity_number"], side)
            edges[source, shared] = limit
            for t in tiles(e):
                edges[shared, ("out", t, side)] = limit
                todo.append((t, side))
        else:
            edges[source, target] = limit
        for q, j in successors(b, p, side):
            edges[target, ("in", q, j)] = limit
            todo.append((q, j))
    return edges, seen


@dataclass
class Load:
    recipe: str
    cell: int
    at: tuple
    nominal: float
    ceiling: float
    contacts: list


def consumers(b, g, item, seen, hands):
    """Associate the actual, possibly shifted pickups with production groups."""
    machines = {}
    for c in g.cells:
        inferred = {
            tuple(u["position"][d] for d in ("x", "y")): k for k, _, units in c.needs for u in units
        }
        for e in c.board.entities:
            recipe = e.get("recipe") or inferred.get((e["position"]["x"], e["position"]["y"]))
            if recipe not in REC or item not in g.p.ingredients(recipe):
                continue
            x, y = e["position"]["x"], e["position"]["y"]
            pt = c.x + floor(x), c.y + floor(y)
            unit = b.occ.get(pt)
            if unit and unit["name"] in MACH:
                cap = float(
                    installed_rate(recipe, beacon_count(b, unit), unit) * g.p.ingredients(recipe)[item]
                )
                machines[unit["entity_number"]] = Load(recipe, c.index, pt, 0.0, cap, [])
    for p, side in sorted(seen):
        for hand, arm, sign in hands.get(p, ()):
            if sign != 1:
                continue
            distance = 2 if arm["name"] == "long-handed-inserter" else 1
            target = b.occ.get(move(hand, opposite(ahead(arm)), distance))
            if not target or target["entity_number"] not in machines:
                continue
            x, y = hand
            u, v = p
            rx, ry = move(p, (ahead(b.occ[p]) + 4) % 16)
            prefer = 1 if (x - u) * (rx - u) + (y - v) * (ry - v) > 0 else 0
            machines[target["entity_number"]].contacts.append((p, side, prefer))
    covered = Counter()
    groups = defaultdict(list)
    for c in g.cells:
        for recipe, q, units in c.needs:
            if item not in g.p.ingredients(recipe):
                continue
            coords = {(floor(e["position"]["x"]) + c.x, floor(e["position"]["y"]) + c.y) for e in units}
            affected = [t for t in machines.values() if t.at in coords and t.recipe == recipe]
            if not affected:
                continue
            weight = sum(t.ceiling for t in affected)
            need = float(q * g.p.ingredients(recipe)[item])
            for t in affected:
                t.nominal = need * t.ceiling / weight
            covered[recipe] += need
    for t in machines.values():
        if not t.nominal:
            groups[t.recipe].append(t)
    for recipe, group in groups.items():
        total = float(g.p.runs[recipe] * g.p.ingredients(recipe)[item]) - covered[recipe]
        weight = sum(t.ceiling for t in group)
        for t in group:
            t.nominal = total * t.ceiling / weight
    return list(machines.values())


def solve(edges):
    """Return flow, unmet terminal arcs and a minimum cut in belt coordinates."""
    from scipy.sparse import csr_matrix
    from scipy.sparse.csgraph import breadth_first_order, maximum_flow

    index = {SOURCE: 0, SINK: 1}
    rows, cols, vals = [], [], []
    for (a, z), limit in edges.items():
        rows.append(index.setdefault(a, len(index)))
        cols.append(index.setdefault(z, len(index)))
        vals.append(max(0, int(limit * SCALE + 1e-6)))
    n = len(index)
    graph = csr_matrix((vals, (rows, cols)), shape=(n, n), dtype="int64")
    result = maximum_flow(graph, 0, 1)
    residual = graph - result.flow
    residual.eliminate_zeros()
    reach = set(breadth_first_order(residual, 0, directed=True, return_predecessors=False))
    unmet = {
        a: float(residual[index[a], 1]) / SCALE for a, z in edges if z == SINK and residual[index[a], 1] > 0
    }
    cut = []
    for a, z in edges:
        if index[a] in reach and index[z] not in reach and z != SINK:
            if isinstance(z, tuple) and z[0] in ("in", "out"):
                cut.append([*z[1], z[2]])
    return (
        result.flow_value.item() / SCALE
        if hasattr(result.flow_value, "item")
        else result.flow_value / SCALE,
        unmet,
        cut,
    )


def relaxation(edges, loads, needs):
    """A perfect scheduler may draw either lane and redistribute work within a recipe."""
    net = edges.copy()
    for arm in loads:
        for p, side, _ in arm.contacts:
            net[("out", p, side), arm.recipe] = 240
    for recipe, rate in needs.items():
        net[recipe, SINK] = rate
    return solve(net)


def schedule(edges, loads, *, bias=0.0, stress=0.0, fixed=()):
    """Probe sensitivity to asymmetric pickup and surplus work during buffer filling."""
    net = edges.copy()
    for arm in loads:
        total = arm.nominal + stress * max(0.0, arm.ceiling - arm.nominal)
        fixed_lanes = arm.cell in fixed
        for p, side, preferred in arm.contacts:
            key = ("take", arm.at, side == preferred if fixed_lanes else None)
            net[("out", p, side), key] = 240
        if fixed_lanes:
            for near, weight in ((True, 0.5 + bias / 2), (False, 0.5 - bias / 2)):
                net[("take", arm.at, near), SINK] = weight * total
        else:
            net[("take", arm.at, None), SINK] = total
    return solve(net)


def check(b, g, *, stress=True):
    hands = contacts(b)
    by_item = defaultdict(list)
    for e in b.entities:
        if e["name"] == LOAD and e.get("type") == "output":
            by_item[e["filters"][0]["name"]].append(next(tiles(e)))
    report = {}
    for item, starts in sorted(by_item.items()):
        edges, seen = network(b, starts, item)
        loads = consumers(b, g, item, seen, hands)
        needs = {
            r: float(rate * g.p.ingredients(r)[item])
            for r, rate in g.p.runs.items()
            if item in g.p.ingredients(r)
        }
        rate = sum(needs.values())
        represented = {t.recipe for t in loads}
        if set(needs) - represented or abs(float(g.p.inputs[item]) - rate) > 1.0e-6:
            report[item] = dict(
                target=rate, feasible=None, terminals=len(loads), excluded=sorted(set(needs) - represented)
            )
            continue
        bound, unmet, cut = relaxation(edges, loads, needs)
        row = report[item] = dict(
            target=rate,
            maximum=bound,
            feasible=not unmet,
            terminals=len(loads),
            missing=unmet,
            cut=cut if unmet else [],
        )
        if not stress or unmet:
            continue
        value, lack, where = schedule(edges, loads)
        row.update(
            assigned=value, assignment_deficit=sum(lack.values()), assignment_cut=where if lack else []
        )
        # Before long outgoing belts fill, independent groups can all run
        # at the speed supplied by their beacons. This is a risk estimate,
        # since backpressure may reduce the steady inlet requirement.
        total = sum(max(t.nominal, t.ceiling) for t in loads)
        peak, _, peak_cut = schedule(edges, loads, stress=1)
        row["startup"] = dict(
            requested_s=total,
            available_s=peak,
            deficit_s=round(max(0, total - peak), 3),
            cut=peak_cut[:12] if total - peak > 0.01 else [],
        )
        risks = []
        for i in sorted({a.cell for a in loads}):
            group = [a for a in loads if a.cell == i]
            total = sum(t.nominal for t in group)
            # Normalize a side preference to the physical capacity of the busiest lane.
            bias = min(0.5, max(0.0, belt_rate(item) / max(total, 0.01) - 1))
            if bias <= 0:
                continue
            v, shortage, where = schedule(edges, loads, bias=bias, fixed=(i,))
            if shortage:
                risks.append(
                    dict(
                        cell=i,
                        recipe=group[0].recipe,
                        share=0.5 + bias / 2,
                        lost=sum(shortage.values()),
                        cut=where,
                    )
                )
        row["sensitivity"] = risks
        # Two pickup groups drawing 2:1 can exhaust the same side of a shared
        # feeder even though neither group can do so alone.
        aligned = defaultdict(list)
        for t in loads:
            aligned[t.cell].append(t)
        ids = [
            i
            for i, group in sorted(aligned.items())
            if len({side for t in group for _, _, side in t.contacts}) == 1
            and 0 < sum(t.nominal for t in group) <= 180
        ]
        coupled = []
        if rate > belt_rate(item) / 2 * len(starts):
            for pair in combinations(ids, 2):
                _, shortage, where = schedule(edges, loads, bias=1 / 3, fixed=pair)
                if shortage:
                    coupled.append(dict(cells=pair, lost=sum(shortage.values()), cut=where[:12]))
        row["paired_bias"] = coupled
    return report
