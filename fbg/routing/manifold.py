"""Join contiguous full-belt sources to a wider set of unequal-rate consumers."""

from dataclasses import dataclass
from fractions import Fraction
from functools import lru_cache
from math import ceil

from fbg.board import E
from fbg.planning.model import BELT_CAPACITY as CAPACITY
from fbg.synthesis.cells import Pin


@dataclass(frozen=True)
class Network:
    first: int
    count: int
    columns: tuple
    transfers: tuple

    def peak(self, demand):
        """Largest source, transfer or between-splitter load in full-stack equivalents."""
        flux = (0, *self.transfers, 0)
        columns = (0, *self.columns, 0)
        peak = max(map(abs, flux))
        for i, rate in enumerate(demand):
            source = rate + flux[i + 1] - flux[i]
            peak = max(peak, source)
            a, b = columns[i : i + 2]
            if a and b:
                midway = source + (flux[i] if a < b else -flux[i + 1])
                peak = max(peak, midway)
        return peak

    def terminals(self):
        return [max(a, b) for a, b in zip((0, *self.columns), (*self.columns, 0))]


def patterns(demand, count):
    """Place one two-way splitter per nonzero prefix imbalance.

    A positive prefix sends items to the next row. Each interior row can see
    its northern or its southern splitter first. Its intermediate rate must
    stay in [0, capacity] as well as the rates at both ends.
    """
    n = len(demand)
    if not 1 <= count <= n or any(v <= 0 or v > CAPACITY for v in demand):
        raise ValueError("invalid bank dimensions")
    rate = Fraction(sum(demand)) / count
    if rate > CAPACITY:
        raise ValueError(f"at least {ceil(sum(demand) / CAPACITY)} full inlets required")
    for first in range(n - count + 1):
        supply = [rate if first <= i < first + count else 0 for i in range(n)]
        flux = []
        carry = 0
        for incoming, need in zip(supply, demand, strict=True):
            carry += incoming - need
            flux.append(carry)
        if any(abs(v) > CAPACITY for v in flux):
            continue
        for depth in range(1, n + 1):
            # For one column of the active splitter, the prefix with least
            # occupied surface dominates all others ending in that state.
            states = {0: (0, ())}
            for i, flow in enumerate(flux):
                valid = {}
                for p, (score, cols) in states.items():
                    for q in range(1, depth + 1) if flow else [0]:
                        if p and q:
                            if p == q:
                                continue
                            mid = supply[i] + (flux[i - 1] if p < q else -flow)
                            if not 0 <= mid <= CAPACITY:
                                continue
                        cost = score + max(p, q)
                        result = (cost, cols + (q,))
                        if q not in valid or result < valid[q]:
                            valid[q] = result
                states = valid
                if not states:
                    break
            if states:
                yield Network(first, count, states[0][1][:-1], tuple(flux[:-1]))
                break


def sections(demand, count):
    """Split a bank at zero-flow seams, allowing unequal utilization.

    Only the outer runs lack sources. Interior rows can run independently
    when the two edge groups can each meet their own demand.
    """
    n = len(demand)
    if count < 2 or n == count:
        return
    for head in range(n - count + 1):
        tail = n - count - head

        def groups(skip, other, flip):
            if not skip:
                yield (0, (), ())
                return
            for k in range(1, count + 1 - bool(other)):
                width = skip + k
                items = demand[-width:] if flip else demand[:width]
                if sum(items) > CAPACITY * k:
                    continue
                first = 0 if flip else skip
                for net in patterns(items, k):
                    if net.first == first:
                        yield (width, net.columns, net.transfers)

        bottoms = list(groups(tail, head, True))
        for a, upper, upflow in groups(head, tail, False):
            for z, lower, downflow in bottoms:
                if a + z > n or max(a, z) == n:
                    continue
                zeros = (0,) * (n - 1 - len(upper) - len(lower))
                yield Network(head, count, upper + zeros + lower, upflow + zeros + downflow)


def priorities(plan, demand, i):
    """Reserve a terminal above half a belt before forwarding the surplus.

    A feeder sharing its first split with overflow from another row can
    otherwise idle behind that overflow. Keep its input work-conserving.
    """
    x = plan.columns[i]
    fields = {}
    ext = (0, *plan.columns, 0)
    fresh = range(plan.first, plan.first + plan.count)
    direct = []
    incoming = []
    for j, side, other in ((i, "left", ext[i]), (i + 1, "right", ext[i + 2])):
        upstream = 0 < other < x
        if j in fresh and not upstream:
            direct.append(side)
        if j in fresh or upstream:
            incoming.append(side)
    if len(incoming) == 2 and len(direct) == 1:
        fields["input_priority"] = direct[0]
    if len(incoming) == 1:
        for j, side, other in ((i, "left", ext[i]), (i + 1, "right", ext[i + 2])):
            if other < x and demand[j] > CAPACITY // 2:
                fields["output_priority"] = side
    return fields


def networks(demand, count, *, reverse=False):
    plans = list(patterns(demand, count))
    plans.extend(sections(demand, count))

    def score(plan):
        skew = 2 * plan.first + count - len(demand)
        flux = (0, *plan.transfers, 0)
        peak = max(q + flux[i + 1] - flux[i] for i, q in enumerate(demand))
        return (
            peak,
            max(plan.columns, default=0),
            sum(plan.terminals()),
            abs(skew),
            -skew if reverse else skew,
        )

    return sorted(plans, key=score)


def ordered(targets, count, *, reserve=None, capacity=CAPACITY):
    """Choose a feasible order with few inversions relative to destination y.

    Rows outside the contiguous intake interval receive everything through
    the interval's end splitter, whose total transfer fits one belt.
    """
    from itertools import combinations

    n = len(targets)
    # The splitter search uses full stack equivalents on all internal edges.
    rates = [t.rate * CAPACITY / capacity for t in targets]
    plans = networks(rates, count)
    if reserve is not None and n > count:
        indices, chosen = compact(tuple(rates), count, reserve)
        if chosen:
            return [targets[i] for i in indices], chosen
    if plans:
        return targets, plans
    missing = n - count
    ids = tuple(range(n))

    def feasible(size):
        if size == 0:
            yield ()
            return
        smallest = sorted(rates)
        if sum(smallest[:size]) > CAPACITY:
            return
        for group in combinations(ids, size):
            if sum(rates[i] for i in group) <= CAPACITY:
                yield group

    candidates = []
    for u in range(missing + 1):
        lower = list(feasible(missing - u))
        if not lower:
            continue
        for upper in feasible(u):
            for last in lower:
                ends = set(upper + last)
                if len(ends) != missing:
                    continue
                order = upper + tuple(i for i in ids if i not in ends) + last
                swaps = sum(j > k for pos, j in enumerate(order) for k in order[pos + 1 :])
                candidates.append((swaps, order))
    seen = set()
    for _, order in sorted(candidates):
        seq = tuple(rates[i] for i in order)
        if seq in seen:
            continue
        seen.add(seq)
        plans = networks(seq, count)
        if plans:
            return [targets[i] for i in order], plans
    return targets, []


@lru_cache(maxsize=1024)
def compact(rates, count, reserve):
    """Minimize active seams within a peak feeder budget.

    The lower bound on peak supply is total demand divided by the available
    sources. A bounded neighbourhood preserves the destination ordering.
    """
    if not 0 <= reserve < 1:
        raise ValueError("invalid inlet reserve")
    n = len(rates)
    cap = max(float(sum(rates) / count), float(CAPACITY) * (1 - reserve)) + 1e-7
    ids = tuple(range(n))

    def score(plan, seq):
        peak = float(plan.peak(seq))
        return (
            round(max(0.0, peak - cap), 4),
            sum(v > 0 for v in plan.columns),
            max(plan.columns, default=0),
            sum(plan.terminals()),
            peak,
        )

    best = None
    seen = set()

    def candidates():
        yield ids, 0
        for distance in range(1, n):
            for i in range(n - distance):
                j = i + distance
                if rates[i] == rates[j]:
                    continue
                order = list(ids)
                order[i], order[j] = order[j], order[i]
                yield tuple(order), 2 * distance - 1

    for order, crossings in candidates():
        seq = tuple(rates[i] for i in order)
        if seq in seen:
            continue
        seen.add(seq)
        if len(seen) > max(64, 4 * n):
            break
        plans = networks(seq, count)
        if not plans:
            continue
        plans.sort(key=lambda p: score(p, seq))
        excess, joints, depth, length, peak = score(plans[0], seq)
        key = (excess, 12 * joints + depth + length * 0.2 + crossings, peak, order)
        if best is None or key < best[0]:
            best = key, order, tuple(plans)
        if excess == 0 and joints == n - count:
            break
    return best[1:] if best else (ids, ())


def fits(board, start, plan):
    return all(
        (x, start + i) not in board.occ and (x, start + i) not in board.reserved
        for i, stop in enumerate(plan.terminals())
        for x in range(1, stop + 2)
    )


def place(board, item, start, demand, count, *, reverse=False, options=None):
    from fbg.planning.model import belt_rate
    from fbg.routing.router import RoutingError

    scale = Fraction(CAPACITY, belt_rate(item))
    demand = [v * scale for v in demand]
    plans = options if options is not None else networks(demand, count, reverse=reverse)
    for plan in plans:
        if not fits(board, start, plan):
            continue
        rows = plan.terminals()
        active = range(plan.first, plan.first + count)
        for i in active:
            board.source(0, start + i, item)
        for i, x in enumerate(plan.columns):
            if x:
                board.add("turbo-splitter", x, start + i + 1, E, **priorities(plan, demand, i))
        for i, stop in enumerate(rows):
            y = start + i
            first = 1
            if i not in active:
                first = min(x for x in range(1, stop + 1) if (x, y) in board.occ)
                board.reserved.add((first - 1, y))
            for x in range(first, stop + 1):
                if (x, y) not in board.occ:
                    board.belt(x, y, E)
        board.tags.setdefault("inlet_networks", {})[item] = dict(
            first_y=plan.first + start,
            origin_y=start,
            count=plan.count,
            peak_s=float(plan.peak(demand) / scale),
            columns=plan.columns,
            demand_s=[float(v / scale) for v in demand],
            net_transfers_s=[float(v / scale) for v in plan.transfers],
        )
        return [Pin(x, start + i) for i, x in enumerate(rows)]
    raise RoutingError(f"no inlet network for {item}: {count} sources to {len(demand)} rows")
