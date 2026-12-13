"""Assign demand to exchangeable outputs, including the leaves of splitter trees."""

from collections import defaultdict

from fbg.board import move, tiles
from fbg.planning.model import MACH, REC, installed_rate
from fbg.routing.junctions import estimate
from fbg.synthesis.cells import arm_data, hand_candidates


def growth(g, c):
    """Compute proportional headroom common to all machines and direct transfers."""
    if c.inputs:
        return 1.0
    limit = float("inf")
    for r, work, units in c.needs:
        capacity = sum(installed_rate(r, g.cfg.towers, m) for m in units)
        limit = min(limit, float(capacity / work) / (1 + g.cfg.reserve))
    if not c.details.get("chain"):
        return limit
    capacities = defaultdict(float)
    for hand in c.board.entities:
        if not hand["name"].endswith("inserter"):
            continue
        tile = next(tiles(hand))
        direction = hand.get("direction", 0)
        src = c.board.occ.get(move(tile, direction), {})
        dst = c.board.occ.get(move(tile, direction, -1), {})
        if src.get("name") in MACH and dst.get("name") in MACH:
            key = hand["name"], hand.get("quality", "normal")
            capacities[src["recipe"]] += arm_data()[key]["direct"] * g.cfg.hand_use
    demand = c.needs[0][1]
    for item in c.details["chain"]:
        q = demand * REC[c.details["recipe"]]["inputs"][item]
        limit = min(limit, capacities[g.p.recipe(item)] / float(q))
    return limit


def reassign(g, allowance):
    """Keep splitter cardinalities and total item demand fixed, then reprice the supply."""
    from fbg.placement.floorplan import real

    if not 0 < allowance <= 1:
        raise ValueError("rebalance must be in (0,1]")
    sources = defaultdict(list)
    successors = defaultdict(list)
    for i, (src, dst) in enumerate(g.edges):
        c = g.cells[src.owner]
        successors[src.owner].append(i)
        if (
            c.kind == "row"
            and c.details.get("branches")
            and g.p.single_source(src.item)
            and not c.details.get("switch")
            and "|" not in src.item
        ):
            sources[src.item].append(i)

    def terminals(index):
        dst = g.edges[index][1]
        if g.cells[dst.owner].kind == "fork":
            for child in successors[dst.owner]:
                yield from terminals(child)
        else:
            yield index

    def goals(t):
        if g.cells[t.owner].kind in ("join", "fork"):
            for i in successors[t.owner]:
                yield from goals(g.edges[i][1])
        else:
            pin = real(g, t)
            yield pin.x, pin.y, pin.d

    def attach(i, taps):
        src, dst = g.edges[i]
        if g.cells[dst.owner].kind == "fork":
            total = sum(attach(k, taps) for k in successors[dst.owner])
            src.rate = dst.rate = total
        else:
            dst = next(taps)
            g.edges[i] = (src, dst)
            src.rate = dst.rate
        return src.rate

    for item, indices in sources.items():
        ports = [g.edges[i][0] for i in indices]
        sizes = [len(list(terminals(i))) for i in indices]
        targets = [g.edges[j][1] for i in indices for j in terminals(i)]
        if len(indices) < 2 or max(sizes) == 1 and len({p.owner for p in ports}) == 1:
            continue
        end = [list(goals(t)) for t in targets]
        cost = []
        groups = defaultdict(list)
        for idx, (port, size) in enumerate(zip(ports, sizes, strict=True)):
            groups[port.owner].append(idx)
            origin = real(g, port)
            p = origin.x, origin.y, origin.d
            cost.append([sum(estimate(p, q) for q in ends) / len(ends) / size for ends in end])
        capacities = []
        for port in ports:
            count = hand_candidates("extract", port.rate, 8, g.cfg)[2]
            speed = arm_data()["stack-inserter", "legendary"]["extract"] * g.cfg.hand_use
            capacities.append(max(float(port.rate), min(g.cfg.lane, count * speed)))
        limits = {}
        for owner, slots in groups.items():
            c = g.cells[owner]
            work = sum(ports[i].rate for i in slots)
            upper = min(1 + allowance, max(1, growth(g, c)))
            limits[owner] = (float(work) * (1 - allowance), float(work) * upper)
        answer = assignment(cost, sizes, capacities, [float(t.rate) for t in targets], groups, limits)
        if answer is None:
            continue
        original = {k: sum(ports[i].rate for i in slots) for k, slots in groups.items()}
        for i, taps in zip(indices, answer, strict=True):
            attach(i, iter(targets[k] for k in taps))
        for owner, slots in groups.items():
            c = g.cells[owner]
            updated = sum(ports[i].rate for i in slots)
            ratio = updated / original[owner]
            if c.inputs and ratio != 1:
                raise ValueError("fixed producer flow changed")
            c.needs = [(r, rate * ratio, units) for r, rate, units in c.needs]
            c.details = c.details | dict(rate=float(updated), branches=[float(t.rate) for t in c.outputs])
    g.audit()


def assignment(cost, sizes, capacities, rates, groups, limits):
    import numpy as np
    from scipy.optimize import LinearConstraint, milp

    n, m = len(sizes), len(rates)
    same = np.eye(n)
    taps = np.tile(np.eye(m), (1, n))
    count = np.repeat(same, m, axis=1)
    load = count * np.tile(rates, n)
    rows = [
        LinearConstraint(taps, 1, 1),
        LinearConstraint(count, sizes, sizes),
        LinearConstraint(load, 0, capacities),
    ]
    for k, ix in groups.items():
        rows.append(LinearConstraint(load[ix].sum(axis=0), *limits[k]))
    result = milp(
        np.array(cost).ravel(),
        integrality=1,
        constraints=rows,
        options={"time_limit": 1.5, "mip_rel_gap": 0.0001},
    )
    if result.x is None:
        return None
    return [list(np.flatnonzero(row > 0.5)) for row in result.x.reshape(n, m)]
