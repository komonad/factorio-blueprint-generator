"""Bound surplus inventory in a production branch using the belt's stock signal."""

from collections import defaultdict, deque
from math import ceil, dist

from fbg.board import move, tiles
from fbg.routing.flow import capacity, successors
from fbg.routing.peephole import ahead, fed, ground


def outlets(g, indices):
    """The first consuming row defines which producers can cover one another."""
    children = defaultdict(set)
    for a, z in g.edges:
        children[a.owner].add(z.owner)
    todo = deque(indices)
    visited = set(indices)
    result = set()
    while todo:
        for j in children[todo.popleft()]:
            if j in visited:
                continue
            visited.add(j)
            if g.cells[j].kind in ("join", "fork"):
                todo.append(j)
            else:
                result.add(j)
    return result


def path(b, start):
    """Accumulate free-flow travel time until a side load, split, or terminal."""
    seen = set()
    t = 0.0
    p = start
    while p not in seen:
        seen.add(p)
        e = b.occ.get(p)
        if not e or not e["name"].endswith("belt"):
            break
        if ground(e) and sum(fed(b, p, d) for d in (0, 4, 8, 12)) > 1:
            break
        yield p, t
        nexts = {q for q, _ in successors(b, p, 0)}
        if len(nexts) != 1:
            break
        q = next(iter(nexts))
        t += dist(p, q) * 16 / capacity(e)
        p = q


def gate(b, c):
    """Return an unwired, single-product outlet with a measurable conveyor."""
    if len(c.needs) != 1 or len(c.outputs) != 1 or c.details.get("switch"):
        return
    source = c.outputs[0]
    targets = {(c.x + x, c.y + y) for u in c.needs[0][2] for x, y in tiles(u)}
    hands = []
    landing = []
    wired = {k for a, _, z, _ in b.wires for k in (a, z)}
    for e in b.entities:
        if not e["name"].endswith("inserter"):
            continue
        p = next(tiles(e))
        n = 2 if e["name"] == "long-handed-inserter" else 1
        if move(p, ahead(e), n) not in targets:
            continue
        if "control_behavior" in e or e["entity_number"] in wired:
            return
        hands.append(p)
        landing.append(move(p, ahead(e), -n))
    if not landing:
        return
    segments = [dict(path(b, p)) for p in landing]
    if not all(segments):
        return
    span = max(segments, key=len)
    if not set(landing) <= span.keys():
        return
    candidates = []
    for p in span:
        e = b.occ[p]
        if ground(e) and "control_behavior" not in e and e["entity_number"] not in wired:
            reach = [dist(h, p) for h in hands]
            if max(reach) <= 9:
                candidates.append((sum(reach), max(reach), p))
    if not candidates:
        return
    lead = max(span.values()) + 16 / capacity(b.occ[next(reversed(span))])
    # A moving belt holds throughput times transit time. Reserve one swing
    # already in flight and another one for replenishment per output hand.
    flight = ceil(lead * float(source.rate))
    reserve = max(32 * len(hands), ceil(2 * float(source.rate)))
    return dict(
        cell=c.index,
        meter=min(candidates)[2],
        hands=hands,
        item=source.item,
        transit_s=round(lead, 5),
        in_flight=flight,
        limit=flight + reserve,
    )


def candidates(b, g, diagnosis):
    """Restrict stock controls to oversupplying branches with independent consumers."""
    options = {}
    for reason in diagnosis["shortages"]:
        if reason["product_inventory_change"] <= 0:
            continue
        row = reason["path"][-1]["cell"]
        missing = outlets(g, [row])
        for i in reason["excess_cells"]:
            if i in options or outlets(g, [i]) & missing:
                continue
            option = gate(b, g.cells[i])
            if option:
                options[i] = option
    return sorted(options.values(), key=lambda v: (-v["in_flight"], v["cell"]))


def install(b, options):
    for option in options:
        meter = b.occ[tuple(option["meter"])]
        if not ground(meter) or "control_behavior" in meter:
            raise ValueError("incompatible inventory meter")
        meter["control_behavior"] = dict(circuit_read_hand_contents=True, circuit_contents_read_mode=2)
        for p in option["hands"]:
            arm = b.occ[tuple(p)]
            if "control_behavior" in arm or not arm["name"].endswith("inserter"):
                raise ValueError("incompatible inventory control")
            condition = dict(
                first_signal=dict(name=option["item"]), comparator="<", constant=option["limit"]
            )
            arm["control_behavior"] = dict(circuit_enabled=True, circuit_condition=condition)
            b.wire(meter, arm)
