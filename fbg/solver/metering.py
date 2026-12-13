"""Meter a fractional contribution where two solid production routes share a pickup."""

from fractions import Fraction
from itertools import combinations
from math import dist

from fbg.board import E, S, belt_tier, move, opposite, tiles
from fbg.routing.peephole import ahead, contacts, fed, ground, sidefeed

CREDIT = dict(type="virtual", name="signal-T")
# A pulse can contain two stacks. Leave room for delayed pulses and the credit cap in int32.
MAX_DENOMINATOR = (1 << 24) - 1
BURST = 32


def clock(rate):
    per_tick = Fraction(rate) / 60
    step = per_tick.limit_denominator(MAX_DENOMINATOR)
    if step <= 0 or step > 2 or abs(step - per_tick) > per_tick / 1_000_000:
        raise ValueError(f"unrepresentable side-load rate {rate}")
    return step.numerator, step.denominator


def _sites(free, contact):
    """Each combinator connects to the other and to the belt."""
    nearby = {p for p in free if dist(p, contact) <= 8}
    slots = []
    for p in sorted(nearby):
        for d in (E, S):
            q = move(p, d, -1)
            if q in nearby:
                slots.append((p, q, d))
    slots.sort(key=lambda t: dist(t[0], contact) + dist(t[1], contact))
    for a, b in combinations(slots, 2):
        if all(0 < dist(p, q) <= 8 for p in a[:2] for q in b[:2]):
            return a, b


def _connect(board, belt, item, rate, sites):
    step, cost = clock(rate)
    (p, _, d), (q, _, e) = sites
    # A backed-up line discards accumulated credit once it reaches BURST items.
    account = dict(
        conditions=[dict(first_signal=CREDIT, comparator="<", constant=BURST * cost)],
        outputs=[
            dict(signal=CREDIT, copy_count_from_input=True),
            dict(signal=CREDIT, copy_count_from_input=False, constant=step),
        ],
    )
    charge = dict(
        first_signal=dict(type="item", name=item),
        second_constant=-cost,
        operation="*",
        output_signal=CREDIT,
    )
    add = board.add("decider-combinator", *p, d, control_behavior=dict(decider_conditions=account))
    debit = board.add("arithmetic-combinator", *q, e, control_behavior=dict(arithmetic_conditions=charge))
    belt["control_behavior"] = dict(
        circuit_read_hand_contents=True,
        circuit_contents_read_mode=0,
        circuit_enabled=True,
        circuit_condition=dict(first_signal=CREDIT, constant=0, comparator=">"),
    )
    # Red carries the balance. Green carries the opening signal and the belt's item pulses.
    board.wire(add, add, 3, 1)
    board.wire(debit, add, 3, 1)
    board.wire(add, belt, 4, 2)
    board.wire(belt, debit, 2, 2)
    return dict(item=item, rate_s=str(rate), step=step, cost=cost)


def _preferred_lane(board, p, hands):
    """Trace lane order through bends until a side load or a near-side pickup."""
    d = ahead(board.occ[p])
    seen = set()
    while p not in seen:
        seen.add(p)
        p = move(p, d)
        e = board.occ.get(p)
        if ground(e):
            turn = (ahead(e) - d) % 16
            if turn in (4, 12) and (fed(board, p, opposite(d)) or fed(board, p, ahead(e))):
                # Turning right into a side load drains the incoming left lane first.
                return turn
            d = ahead(e)
        elif e and e["name"].endswith("underground-belt") and e.get("type") == "input":
            key = (*p, d % 8, belt_tier(e["name"]))
            if key not in board.jumps:
                break
            p = board.jumps[key][1]
        else:
            break
        for _, arm, sign in hands.get(p, ()):
            if sign == 1 and (ahead(arm) - d) % 16 in (4, 12):
                return (ahead(arm) - d) % 16


def _gate_contacts(board, position, hands):
    """Trace a serial run back to a controllable tile without crossing another transfer."""
    visited = set()
    while position not in visited and position not in hands:
        visited.add(position)
        belt = board.occ.get(position)
        if not belt or "control_behavior" in belt:
            return
        direction = ahead(belt)
        if ground(belt):
            yield position, belt
        elif belt["name"].endswith("underground-belt"):
            if sidefeed(board, position, direction):
                return
            if belt.get("type") == "output":
                key = (*position, direction % 8, belt_tier(belt["name"]))
                if key not in board.jumps:
                    return
                position = board.jumps[key][0]
                continue
        else:
            return
        inbound = [
            d for d in (direction, (direction + 4) % 16, (direction - 4) % 16) if fed(board, position, d)
        ]
        if len(inbound) != 1:
            return
        position = move(position, inbound[0], -1)


def _inlets(board, cell, hands):
    out = cell.outputs[0].pin
    p = out.at(cell.x, cell.y)
    lane = _preferred_lane(board, p, hands)
    for t in sorted(cell.inputs, key=lambda v: v.rate):
        entry = t.pin.at(cell.x, cell.y)
        # Fixed junctions include the final bend. Pivoting junctions have one tile.
        contact = move(entry, t.pin.d, -1 if p == entry else 1)
        belt = board.occ.get(contact)
        if not belt or move(contact, ahead(belt)) != p:
            continue
        if lane is None or (ahead(belt) - out.d) % 16 == lane:
            for point, candidate in _gate_contacts(board, contact, hands):
                yield t, point, candidate


def install(board, graph, grid):
    """Install after belt edits, before reserving space for heating and lightning rods."""
    mixes = [cell for cell in graph.cells if cell.details.get("mix")]
    if not mixes:
        return
    hands = contacts(board)
    for cell in mixes:
        free = grid.vacancies(board)
        for port, contact, belt in _inlets(board, cell, hands):
            if sites := _sites(free, contact):
                data = _connect(board, belt, port.item, port.rate, sites)
                board.tags.setdefault("regulators", []).append(dict(data, tile=contact))
                break
        else:
            raise ValueError(
                f"no powered site for {cell.outputs[0].item} supply regulator at {(cell.x, cell.y)}"
            )


def probes(blueprint):
    """Recover each controlled belt and its pulse ratio from the exchange string."""
    entities = {e["entity_number"]: e for e in blueprint["entities"]}
    for e in entities.values():
        control = e.get("control_behavior", {})
        if not ground(e) or control.get("circuit_condition", {}).get("first_signal") != CREDIT:
            continue
        n = e["entity_number"]
        neighbors = {}
        for i, a, j, b in blueprint.get("wires", ()):
            if (i, a) == (n, 2):
                neighbors[b] = entities[j]
            elif (j, b) == (n, 2):
                neighbors[a] = entities[i]
        try:
            debit = neighbors[2]["control_behavior"]["arithmetic_conditions"]
            timer = neighbors[4]["control_behavior"]["decider_conditions"]
            step = timer["outputs"][1]["constant"]
            cost = -debit["second_constant"]
            item = debit["first_signal"]["name"]
        except (KeyError, IndexError, TypeError) as exc:
            raise ValueError("incomplete supply regulator") from exc
        if (
            not control.get("circuit_read_hand_contents")
            or control.get("circuit_contents_read_mode") != 0
            or debit["operation"] != "*"
            or timer["conditions"][0]["constant"] != BURST * cost
            or min(step, cost) <= 0
        ):
            raise ValueError("invalid supply regulator")
        yield dict(tile=list(next(tiles(e))), item=item, step=step, cost=cost, belt=e["name"])
