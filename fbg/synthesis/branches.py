"""Partition a producer's output face into independently fed conveyor lanes."""

from itertools import combinations

from fbg.board import QUALITY, STACK, E, S, W, tiles
from fbg.planning.model import crafts
from fbg.routing.peephole import ahead, ground
from fbg.synthesis.cells import Pin, arm_data


def distribute(g, c, taps, allow_extra=False):
    """Consider cuts between adjacent output hands, including a shared boundary machine."""
    if len(taps) < 2 or len(c.outputs) != 1 or len(c.needs) != 1 or c.board.wires:
        return
    if c.kind != "row" or not c.details.get("centers") or c.details.get("bridge"):
        return
    recipe, total, machines = c.needs[0]
    port = c.outputs[0]
    item = port.item
    if port.pin.d != E or item in g.p.targets or len(taps) > 6:
        return
    b = c.board
    y = port.pin.y
    handmap = {}
    available = []
    for i, unit in enumerate(machines):
        for x, v in tiles(unit):
            if v != y - 2:
                continue
            hand = b.occ.get((x, y - 1))
            belt = b.occ.get((x, y))
            if hand and hand["name"] == STACK and ground(belt) and ahead(belt) == E:
                handmap[x] = i
            elif not hand and (belt is None or ground(belt) and ahead(belt) == E):
                available.append(x)
    if not handmap or max(handmap) != port.pin.x:
        return
    speed = arm_data()[STACK, QUALITY]["extract"] * g.cfg.hand_use
    unit_rate = float(g.p.output(recipe, item) * crafts(recipe, g.cfg.towers, machines[0]["name"])) / (
        1 + g.cfg.reserve
    )
    options = []
    for j in range(1, len(taps)):
        for first in combinations(range(len(taps)), j):
            groups = ([taps[k] for k in first], [t for k, t in enumerate(taps) if k not in first])
            demand = [sum(t.rate for t in group) for group in groups]
            if max(demand) > 120:
                continue
            for extra in [None] + (available if allow_extra else []):
                owners = dict(handmap)
                if extra is not None:
                    owners[extra] = next(i for i, m in enumerate(machines) if (extra, y - 2) in tiles(m))
                xs = sorted(owners)
                for split in range(1, len(xs)):
                    sides = (xs[:split], xs[split:])
                    if extra is not None and owners[extra] not in set(owners[x] for x in sides[0]) & set(
                        owners[x] for x in sides[1]
                    ):
                        continue
                    caps = [
                        sum(
                            min(unit_rate, speed * sum(owners[x] == i for x in side))
                            for i in set(owners[x] for x in side)
                        )
                        for side in sides
                    ]
                    if any(float(q) > cap for q, cap in zip(demand, caps)):
                        continue
                    # The total and both subset inequalities bound the shared machine.
                    available_total = sum(
                        min(unit_rate, speed * sum(v == i for v in owners.values()))
                        for i in set(owners.values())
                    )
                    if float(port.rate) > available_total:
                        continue
                    reserved = any((x, y) in b.reserved or (x, y - 1) in b.reserved for x in xs)
                    if reserved:
                        continue
                    score = (
                        int(extra is not None),
                        max(float(q) / cap for q, cap in zip(demand, caps)),
                        sum(max(side) - min(side) for side in sides),
                        max(xs) - min(xs),
                    )
                    options.append((score, extra, groups, demand, sides, owners))
    if not options:
        return
    _, extra, groups, demand, sides, owners = min(options, key=lambda t: t[0])
    if extra is not None:
        b.arm(extra, y - 1, S, STACK)
        if (extra, y) not in b.occ:
            b.belt(extra, y)
    remove = set()
    for x in range(max(sides[0]) + 1, min(sides[1])):
        e = b.occ.pop((x, y))
        remove.add(e["entity_number"])
    b.entities = [e for e in b.entities if e["entity_number"] not in remove]
    for i, e in enumerate(b.entities, 1):
        e["entity_number"] = i
    b.tags["hands"] = [
        (anchors, slots)
        for anchors, slots in b.tags.get("hands", ())
        if all(v != y - 1 for u, v in anchors)
    ]
    c.outputs.clear()
    needs = []
    for direction, side, q in zip((W, E), sides, demand):
        for x in range(min(side), max(side) + 1):
            b.occ[x, y]["direction"] = direction
        edge = min(side) if direction == W else max(side)
        c.outlet(item, q, Pin(edge, y, direction))
        ids = sorted({owners[x] for x in side})
        needs.append((float(q / g.p.output(recipe, item)), ids))
    if set(needs[0][1]).isdisjoint(needs[1][1]):
        c.needs = [(recipe, rate, [machines[i] for i in ids]) for rate, ids in needs]
    else:
        c.details["subsets"] = needs
        # Each output hand competes for the same stack buffer. At simultaneous
        # demand, reserve a fraction of the producer's time for every outlet.
        c.details["shares"] = [
            [sum(owners[x] == i for x in side) / sum(v == i for v in owners.values()) for i in ids]
            for side, (_, ids) in zip(sides, needs, strict=True)
        ]
    c.details["opposed"] = [float(q) for q in demand]
    c.details["extra_hand"] = extra is not None
    return groups


def independent(g, c, taps):
    """Split independent output loads at the producer if all input joins disappear.

    A downstream row competing for one ingredient with another output can be
    starved during transit inventory filling. Separate the two inlets when each
    half can use its own lanes at no increase in machine count.
    """
    if len(taps) < 2 or not any(t.full and t.item not in g.p.raw for t in c.inputs):
        return
    if c.kind != "row" or len(c.outputs) != 1 or len(c.needs) != 1 or c.board.wires:
        return
    item = c.outputs[0].item
    if item in g.p.targets:
        return
    cells = [g._row(item, t.rate) for t in taps]
    if not all(cells) or any(t.full for r in cells for t in r.inputs):
        return
    old = c.board.metrics()
    sizes = [r.board.metrics() for r in cells]
    if sum(m["machines"] for m in sizes) > old["machines"] or sum(m["arms"] for m in sizes) > old["arms"]:
        return
    if sum(len({t.pin.at() for t in r.inputs}) for r in cells) > len(c.inputs) + len(taps) - 1:
        return
    for r in cells:
        r.details["independent_feeds"] = len(taps)
    return cells
