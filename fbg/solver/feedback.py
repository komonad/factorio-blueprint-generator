"""Convert live ingredient shortages into bounded splitter priority experiments."""

from collections import Counter, defaultdict, deque
from math import floor

from fbg.board import LOAD, move, tiles
from fbg.planning.model import MACH
from fbg.routing.flow import network, successors
from fbg.routing.peephole import ahead, contacts


def branches(b, splitter, hands, *, through=False):
    """Trace each outgoing path up to its next junction or final pickup."""
    d = ahead(splitter)
    a, z = tiles(splitter)
    if move(a, (d + 4) % 16) != z:
        a, z = z, a
    for p in (a, z):
        todo = deque(t for t, _ in successors(b, p, 0))
        seen = set()
        loads = set()
        while todo:
            q = todo.popleft()
            if q in seen:
                continue
            seen.add(q)
            if b.occ[q]["name"].endswith("splitter"):
                if through:
                    for t in tiles(b.occ[q]):
                        todo.extend(u for u, _ in successors(b, t, 0))
                continue
            for arm, entity, sign in hands.get(q, ()):
                if sign != 1:
                    continue
                n = 2 if entity["name"] == "long-handed-inserter" else 1
                consumer = b.occ.get(move(arm, ahead(entity), -n))
                if consumer and consumer["name"] in MACH:
                    loads.add(tuple(floor(consumer["position"][k]) for k in ("x", "y")))
            todo.extend(t for t, _ in successors(b, q, 0))
        yield loads


def trials(b, case, *, limit=2):
    """A change must support a measured shortage on a single-material raw input."""
    from fbg.planning.model import REC

    needed = {o["name"] for o in case["outputs"] if not o["passed"]}
    while True:
        extra = {k for t in REC.values() if needed.intersection(t["outputs"]) for k in t["inputs"]}
        if extra <= needed:
            break
        needed.update(extra)
    lacking = defaultdict(Counter)
    for m in case["machines"]:
        recipe = m.get("recipe")
        if recipe not in REC or not needed.intersection(REC[recipe]["outputs"]):
            continue
        location = tuple(floor(m["position"][k]) for k in ("x", "y"))
        for item, amount in (m.get("lacking") or {}).items():
            if amount >= 60:
                lacking[item][location] += amount
    sources = defaultdict(list)
    for e in b.entities:
        if e["name"] == LOAD and e.get("type") == "output":
            sources[e["filters"][0]["name"]].append(next(tiles(e)))
    hands = contacts(b)
    options = []
    for item in sorted(lacking.keys() & sources.keys()):
        _, reached = network(b, sources[item])
        splitters = {
            b.occ[p]["entity_number"]: b.occ[p] for p, _ in reached if b.occ[p]["name"].endswith("splitter")
        }
        for e in splitters.values():
            if e.get("filter") or e.get("filters"):
                continue
            samples = list(branches(b, e, hands))
            waits = [sum(lacking[item][m] for m in sites) for sites in samples]
            if max(waits) == 0 or waits[0] == waits[1]:
                continue
            side = "left" if waits[0] > waits[1] else "right"
            old = e.get("output_priority")
            for mode in [side, None] if old else [side]:
                if mode == old:
                    continue
                score = (max(waits) - min(waits)) * (1 if mode else 0.65)
                pos = tuple(e["position"][k] for k in ("x", "y"))
                options.append((-score, pos, mode, item, waits))
    for _, pos, mode, item, waits in sorted(options, key=lambda t: t[:2])[:limit]:
        yield dict(position=pos, output_priority=mode, item=item, wait_ticks=waits)


def path(b, g, issue):
    """Propagate a priority through all single-material splits upstream of a weak group."""
    k = issue["item"]
    row = issue["path"][-1]
    c = g.cells[row["cell"]]
    goals = {
        (c.x + floor(m["position"]["x"]), c.y + floor(m["position"]["y"]))
        for recipe, _, machines in c.needs
        if recipe == row["recipe"]
        for m in machines
    }
    goals = set(map(tuple, issue.get("machines", ()))) or goals
    sources = [
        next(tiles(e))
        for e in b.entities
        if e["name"] == LOAD and e.get("type") == "output" and {v["name"] for v in e["filters"]} == {k}
    ]
    if not goals or not sources:
        return []
    _, seen = network(b, sources)
    arms = contacts(b)
    changes = []
    splitters = {
        b.occ[p]["entity_number"]: b.occ[p] for p, _ in seen if b.occ[p]["name"].endswith("splitter")
    }
    for _, e in sorted(splitters.items()):
        if e.get("filter") or e.get("filters"):
            continue
        left, right = (bool(reached & goals) for reached in branches(b, e, arms, through=True))
        if left == right:
            continue
        side = "left" if left else "right"
        if e.get("output_priority") != side:
            changes.append(
                dict(position=tuple(e["position"][i] for i in ("x", "y")), output_priority=side, item=k)
            )
    return changes
