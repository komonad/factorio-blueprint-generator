"""Build acyclic raw-material feeds from the residual capacity of pickup lines."""

from __future__ import annotations

from collections import Counter, defaultdict
from dataclasses import dataclass
from fractions import Fraction as F
from itertools import combinations

from fbg.board import move
from fbg.planning.model import BELT_CAPACITY
from fbg.routing.junctions import estimate
from fbg.routing.taps import outlet
from fbg.synthesis.cells import Port
from fbg.synthesis.graph import merge


@dataclass(frozen=True)
class Tail:
    at: tuple
    capacity: int


def banks(ready, free, amount, lane, collect=True):
    """Pack up to two independent tails onto each side of a receiving belt."""
    from itertools import chain

    for i in ready:
        if free[i] >= amount:
            yield (i,), (free[i],)
    partial = [i for i in ready if 0 < free[i] < amount]
    for i, j in combinations(partial, 2):
        sizes = min(lane, free[i]), min(lane, free[j])
        if sum(sizes) >= amount:
            yield (i, j), sizes
    if not collect or len(partial) < 3 or amount <= lane:
        return

    # A second side-load collects a pair of streams into one final lane.
    # Rates remain proportional within each lane, including when the lane binds.
    def shares(ids):
        total = sum(free[i] for i in ids)
        return tuple(free[i] * min(lane, total) / total for i in ids)

    for group in chain(combinations(partial, 3), combinations(partial, 4)):
        if sum(free[i] for i in group) < amount:
            continue
        if any(min(lane, free[i]) + min(lane, free[j]) >= amount for i, j in combinations(group, 2)):
            continue
        for left in combinations(group, 2):
            if len(group) == 4 and left[0] != group[0]:
                continue
            right = tuple(i for i in group if i not in left)
            sizes = shares(left) + shares(right)
            if sum(sizes) >= amount:
                yield left + right, sizes


def forest(need, starts, tails, count, *, beam=80, reserve=0.02, collect=False, capacity=BELT_CAPACITY):
    """Each expansion replaces a source by either a through feed or two side feeds.

    A terminal is selected at most once as a parent. The remaining capacity
    describes the entire upstream tree, so subsequent joins cannot allocate
    the same spare lane twice. All final rates are recovered in exact arithmetic.
    """
    n = len(need)
    if not 0 < count < n or len(tails) != n or len(starts) != n:
        return ()
    lane = capacity // 2
    total = sum(need)
    if total > count * capacity:
        return ()
    # Retain most of the average headroom on every root of a saturated bank.
    cap = max(
        F(capacity) * (1 - F(str(reserve))),
        F(total, count) + F(1, 4) * (capacity - F(total, count)),
    )

    def head(i):
        return min(cap, tails[i].capacity) if tails[i] else F(0)

    def initial(i):
        return max(F(0), head(i) - need[i])

    initial_state = tuple(initial(i) for i in range(n))
    states = [(0, (), initial_state, 0)]
    best = ()
    cost = {}

    def length(indices, j):
        key = indices, j
        if key in cost:
            return cost[key]
        destination = starts[j]
        if len(indices) == 1:
            distance = estimate(tails[indices[0]].at, destination)
        else:
            points = [tails[i].at for i in indices] + [destination]
            distance = sum(max(a) - min(a) for a in list(zip(*points))[:2]) + 9
            for i in range(0, len(indices) - 1, 2) if len(indices) > 2 else ():
                a, z = tails[indices[i]].at, tails[indices[i + 1]].at
                distance += 0.55 * (abs(a[0] - z[0]) + abs(a[1] - z[1])) + 5
        value = distance - destination[0]
        cost[key] = value
        return value

    for _ in range(n - count):
        options = {}
        for price, actions, free, used in states:
            ready = [i for i, v in enumerate(free) if v > 0]
            for j, amount in enumerate(need):
                if used & (1 << j):
                    continue
                usable = [i for i in ready if i != j]
                if collect and len(usable) > 7:
                    usable = sorted(usable, key=lambda i: length((i,), j))[:7]
                for ids, sizes in banks(usable, free, amount, lane, collect):
                    received = sum(sizes)
                    remaining = list(free)
                    for i in ids:
                        remaining[i] = 0
                    remaining[j] = max(F(0), min(received, head(j)) - amount)
                    mask = used | (1 << j) | sum(1 << i for i in ids)
                    score = price + length(ids, j) + 4 * (len(ids) - 1)
                    if collect:
                        # A partial upstream merge propagates phase variation to every later tap.
                        score += sum(
                            float(need[t]) for sources, t, _ in actions if t in ids and len(sources) > 1
                        )
                    key = (mask, tuple(remaining))
                    if key not in options or score < options[key][0]:
                        options[key] = (score, actions + ((ids, j, sizes),), key[1], mask)
        if not options:
            break
        states = sorted(options.values(), key=lambda s: s[0])[:beam]
        price, actions, *_ = states[0]
        if len(actions) == n - count or price < 16 * len(actions):
            best = actions
    return best


def apply(g, b, nodes, width, height, inlets, *, saturated_only=False, collect=False):
    """Replace external terminals before placing free junctions and the inlet bank."""
    from fbg.placement.floorplan import real

    groups = defaultdict(list)
    for t in g.external:
        groups[t.item].append(t)
    reserved = Counter(
        (c.x + x, c.y + y) for c in g.cells if c.kind not in ("join", "fork") for x, y in c.board.reserved
    )
    blocked = set()
    for c in g.cells:
        if c.kind in ("join", "fork", "goal"):
            continue
        for pins, sign in ((c.inputs, -1), (c.outputs, 1)):
            for pin in pins:
                pt = real(g, pin)
                blocked.add(move(pt.at(), pt.d, sign))
    report = {}
    for item, ports in sorted(groups.items()):
        count = inlets.get(item, len(ports))
        if len(ports) <= count:
            continue
        capacity = g.p.rules.belt_rate(item)
        if saturated_only and sum(t.rate for t in ports) * (1 + g.cfg.reserve) <= capacity * count:
            continue
        pins = [real(g, t) for t in ports]
        outputs = {}
        escapes = {}
        for i, t in enumerate(ports):
            c = g.cells[t.owner]
            if c.kind in ("join", "fork", "goal"):
                continue
            opt = outlet(c, t, True)
            if not opt:
                continue
            pin, limit = opt
            end = pin.at(c.x, c.y)
            escape = move(end, pin.d)
            if not (0 < escape[0] < width - 1 and 0 <= escape[1] < height):
                continue
            if escape in b.occ or escape in blocked or escape in escapes.values():
                continue
            if escape in b.reserved and (
                reserved[escape] != 1 or move(pin.at(), pin.d) not in c.board.reserved
            ):
                continue
            outputs[i] = pin, Tail((*end, pin.d), limit)
            escapes[i] = escape
        need = [t.rate for t in ports]
        plan = forest(
            need,
            [(*p.at(), p.d) for p in pins],
            [outputs[i][1] if i in outputs else None for i in range(len(ports))],
            count,
            collect=collect,
            capacity=capacity,
        )
        if not plan:
            continue
        removed = {id(ports[j]) for ids, j, sizes in plan}
        g.external = [t for t in g.external if id(t) not in removed]
        transfers = []
        for ids, j, sizes in reversed(plan):
            destination = ports[j]
            rates = [destination.rate * q / sum(sizes) for q in sizes]

            def combine(flow, out):
                if len(flow) == 1:
                    return [out]
                mid = 2 if len(flow) > 2 else 1
                first, second = flow[:mid], flow[mid:]
                join = g.add(merge(item, [sum(first), sum(second)], side_ports=True), False)
                join.details = dict(residual=True, branches=len(flow))
                nodes.append(join)
                g.connect(join.outputs[0], out)
                return combine(first, join.inputs[0]) + combine(second, join.inputs[1])

            targets = combine(rates, destination)
            for i, target in zip(ids, targets, strict=True):
                t = ports[i]
                c = g.cells[t.owner]
                pin, _ = outputs[i]
                b.reserved.discard(escapes[i])
                blocked.add(escapes[i])
                forward = Port(item, target.rate, pin, owner=c.index)
                c.outputs.append(forward)
                t.rate += target.rate
                g.connect(forward, target)
                transfers.append(
                    dict(
                        source=t.owner,
                        inlet=t.pin.at(c.x, c.y),
                        outlet=pin.at(c.x, c.y),
                        draw_s=float(need[i]),
                        forward_s=float(target.rate),
                        receiver=destination.owner,
                        side_load=len(ids) > 1,
                        branches=len(ids),
                    )
                )
        report[item] = dict(initial=len(ports), roots=len(ports) - len(plan), transfers=transfers)
    g.audit()
    return report
