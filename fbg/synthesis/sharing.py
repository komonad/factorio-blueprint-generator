"""Fuse independent demand groups into one dual-output producer."""

from __future__ import annotations

from fbg.board import E, N, S, W
from fbg.planning.model import FLUIDS, FOUNDRY, MACH, REC, crafts
from fbg.synthesis.cells import Cell, Infeasible, Pin, _arm_row, ports, prefer_points


def form(p, item, cfg):
    r = p.recipe(item)
    m = p.building(r)
    if item in FLUIDS or (item in p.targets and not cfg.share_targets):
        return
    solid = [k for k in REC[r]["inputs"] if k not in FLUIDS]
    liquid = set(REC[r]["inputs"]) & FLUIDS
    if (
        not liquid
        and len(solid) == 2
        and cfg.direct
        and all(
            k not in p.raw
            and p.building(p.recipe(k)) == FOUNDRY
            and set(REC[p.recipe(k)]["inputs"]) <= FLUIDS
            for k in solid
        )
    ):
        return r, m, solid, None
    if liquid and len(solid) <= 1:
        openings = list(ports(r, m, W if solid else E))
        lateral = all(d in (E, W) for _, _, d in openings)
        if MACH[m]["size"] >= 3 and lateral and not (set(REC[r]["outputs"]) & FLUIDS):
            return r, m, [], next(iter(solid), None)


def supplement(p, recipe, amount, chain, cfg, size):
    """Cover a saturated direct face with a single auxiliary inlet at the opposite corner."""
    from fractions import Fraction

    from fbg.synthesis.cells import arm_data, hand_candidates

    if not cfg.supplement or len(chain) != 2 or size != 4:
        return None
    first, second = sorted(chain, key=REC[recipe]["inputs"].get)
    fast = max(
        v["direct"]
        for (arm, grade), v in arm_data().items()
        if grade == "legendary" and arm in ("stack-inserter", "bulk-inserter")
    )
    maximum = Fraction(str(fast)) * Fraction(str(cfg.hand_use)) * size
    extra = amount * REC[recipe]["inputs"][second] - maximum
    if extra <= 0:
        return None
    hand_candidates("direct", amount * REC[recipe]["inputs"][first], size - 1, cfg)
    hand_candidates("feed", extra, 1, cfg)
    return [first, second], extra


def dual(p, item, rates, cfg, shape):
    r, name, chain, feed = shape
    c = Cell("row")
    b = c.board
    size = MACH[name]["size"]
    q = sum(rates)
    count = q / p.output(r, item)
    auxiliary = supplement(p, r, count, chain, cfg, size)
    if auxiliary:
        chain, extra = auxiliary
    c.details = dict(
        item=item, recipe=r, rate=float(q), count=1, chain=chain, branches=list(map(float, rates))
    )

    def machine(x, y, recipe, d, load):
        machine = p.building(recipe)
        if crafts(recipe, cfg.towers, machine) < load * (1 + cfg.reserve):
            raise Infeasible("dual craft capacity")
        entity = b.machine(x, y, recipe, d, machine)
        c.needs.append((recipe, load, [entity]))
        for k, (dx, dy), _ in ports(recipe, machine, d):
            c.pipe(k, x + dx, y + dy)

    x, y = size // 2, 2
    top = y - size // 2
    low = top + size - 1
    machine(x, y, r, W if feed else E if not chain else N, count)
    for i, k in enumerate(chain):
        z = p.recipe(k)
        demand = count * REC[r]["inputs"][k]
        direction = E if not i else W
        cx = -4 if not i else size + 3
        offset = int(bool(auxiliary) and not i)
        if auxiliary and i:
            demand -= extra
        machine(cx, y + offset, z, direction, demand / p.output(z, k))
        ys = prefer_points(range(top + offset, low + 1), 2)
        _arm_row(b, [(-1 if not i else size, t) for t in ys], direction, demand, "direct", cfg)
    if auxiliary:
        _arm_row(b, [(-1, top)], E, extra, "feed", cfg)
        b.belt(-2, top, E)
        c.inlet(chain[1], extra, Pin(-2, top))
        c.details["supplement"] = dict(item=chain[1], rate=float(extra))
    if feed:
        demand = count * REC[r]["inputs"][feed]
        if demand > cfg.lane:
            raise Infeasible("dual feed capacity")
        _arm_row(b, [(-1, y)], E, demand, "feed", cfg)
        b.belt(-2, y, S)
        b.reserved.add((-2, y + 1))
        c.inlet(feed, demand, Pin(-2, y, E))
    # Opposing paths on a face keep separate lane occupancy and separate backpressure.
    if len(rates) > 2:
        for i, rate in enumerate(rates):
            north = i % 2 == 0
            west = 2 <= i < 4
            oy = top - 2 if north else low + 2
            y = oy + 1 if north else oy - 1
            if i >= 4:
                if size < 4:
                    raise Infeasible("no axial outlet space")
                x = size // 2 - 1
                d = N if north else S
                _arm_row(b, [(x, y)], d, rate, "extract", cfg)
                b.belt(x, oy, d)
                c.outlet(item, rate, Pin(x, oy, d))
                continue
            high = size // 2 - 1 if len(rates) > (4 if north else 5) else size // 2
            xs = range(0, high) if west else range(size - 1, size // 2 - 1, -1)
            n = _arm_row(b, [(u, y) for u in xs], N if north else S, rate, "extract", cfg)
            edge = 0 if west else size - 1
            d = W if west else E
            for k in range(n):
                b.belt(edge + (k if west else -k), oy, d)
            c.outlet(item, rate, Pin(edge, oy, d))
        return c
    for i, rate in enumerate(rates):
        oy = top - 2 if i == 0 else low + 2
        arm = oy + 1 if i == 0 else oy - 1
        xs = prefer_points(range(size), x)
        used = _arm_row(b, [(u, arm) for u in xs], N if i == 0 else S, rate, "extract", cfg)
        first, last = min(xs[:used]), max(xs[:used])
        b.path((first, oy), (last + 1, oy))
        c.outlet(item, rate, Pin(last, oy))
    return c


def multiple(g, item, bins, shape):
    """Partition ordered sinks into independently driven edge and axial branches."""
    from math import ceil

    queue = sorted(bins, key=lambda row: min(t.owner for t in row[1]))
    remaining = []
    while len(queue) > 2:
        n = min(g.cfg.outlets if shape[2] else g.cfg.bulk_outlets, 6)
        size = ceil(len(queue) / ceil(len(queue) / n))
        for width in range(size, 2, -1):
            segment = sorted(queue[:width], key=lambda row: -row[0])
            try:
                cell = dual(g.p, item, [v for v, taps in segment], g.cfg, shape)
            except Infeasible:
                continue
            g.add(cell)
            for out, (q, taps) in zip(cell.outputs, segment, strict=True):
                g._split_to(out, taps)
            del queue[:width]
            break
        else:
            remaining.append(queue.pop(0))
    return remaining + queue


def combine(g, item, bins):
    cfg = g.cfg
    shape = form(g.p, item, cfg)
    if not shape or len(bins) < 2:
        return bins
    if (cfg.outlets if shape[2] else cfg.bulk_outlets) > 2:
        bins = multiple(g, item, bins, shape)
    queue = sorted(bins, key=lambda row: -row[0])
    remaining = []
    while queue:
        q, taps = queue.pop(0)
        a = g._row(item, q)
        for i in reversed(range(len(queue))):
            s, others = queue[i]
            try:
                cell = dual(g.p, item, [q, s], cfg, shape)
            except Infeasible:
                continue
            b = g._row(item, s)
            metrics = cell.board.metrics()
            if metrics["arms"] > a.board.metrics()["arms"] + b.board.metrics()["arms"]:
                continue
            if metrics["machines"] >= a.board.metrics()["machines"] + b.board.metrics()["machines"]:
                continue
            g.add(cell)
            g._split_to(cell.outputs[0], taps)
            g._split_to(cell.outputs[1], others)
            del queue[i]
            break
        else:
            remaining.append((q, taps))
    return remaining


def bank(p, group, cfg):
    """Alternate a pair of molten-fed component recipes along a line of consumers."""
    r, q, ms = group[0].needs[0]
    name = ms[0]["name"]
    size = MACH[name]["size"]
    if size < 3 or size > 5:
        raise Infeasible("no common insertion face")
    items = sorted(
        group[0].details["chain"],
        key=lambda k: (
            -float(
                REC[r]["inputs"][k] / p.output(p.recipe(k), k) / crafts(p.recipe(k), cfg.towers, FOUNDRY)
            )
        ),
    )
    count = len(group)
    pitch = size + 7
    c = Cell("row")
    b = c.board
    left = -4
    ws = [v.needs[0][1] for v in group]
    cy = 2
    top = cy - size // 2
    bottom = top + size - 1
    c.details = dict(
        recipe=r,
        item=group[0].details["item"],
        chain=items,
        count=count,
        rate=sum(v.details["rate"] for v in group),
        shared=True,
        centers=[i * pitch + size // 2 for i in range(count)],
        shared_producers=count - 1,
    )
    for i, load in enumerate(ws):
        x = i * pitch
        e = b.machine(x + size // 2, cy, r, building=name)
        c.needs.append((r, load, [e]))
    for j in range(count + 1):
        k = items[j % 2]
        z = p.recipe(k)
        x = left + j * pitch
        side = E if j == 0 else W if j == count else S if j % 2 else N
        entity = b.machine(x, cy, z, side, FOUNDRY)
        for fluid, (dx, dy), _ in ports(z, FOUNDRY, side):
            c.pipe(fluid, x + dx, cy + dy)
        work = 0
        for offset, d in ((-1, W), (0, E)):
            i = j + offset
            if 0 <= i < count:
                amount = ws[i] * REC[r]["inputs"][k]
                work += amount / p.output(z, k)
                ys = prefer_points(range(top, bottom + 1), cy)
                _arm_row(b, [(x + (3 if d == E else -3), y) for y in ys], d, amount, "direct", cfg)
        if work * (1 + cfg.reserve) > crafts(z, cfg.towers, FOUNDRY):
            raise Infeasible("shared producer load")
        c.needs.append((z, work, [entity]))
    moves = []
    for i, unit in enumerate(group):
        x = i * pitch
        for t in unit.outputs:
            oy = t.pin.y
            side = N if oy < cy else S
            y = oy + (1 if side == N else -1)
            xs = prefer_points(range(x, x + size), x + size // 2)
            n = _arm_row(b, [(u, y) for u in xs], side, t.rate, "extract", cfg)
            last = max(xs[:n])
            b.path((min(xs[:n]), oy), (last + 1, oy))
            moves.append((t, Pin(last, oy)))
    for t, pin in moves:
        t.pin = pin
        c.outputs.append(t)
    return c


def share_faces(g):
    from collections import defaultdict

    eligible = defaultdict(list)
    downstream = defaultdict(list)
    for a, z in g.edges:
        downstream[a.owner].append(z.owner)
    for c in g.cells:
        if (
            c.kind != "row"
            or c.inputs
            or len(c.details.get("chain", ())) != 2
            or c.details.get("count") != 1
            or c.details.get("switch")
            or len(c.needs) != 3
            or any(
                MACH[ms[0]["name"]]["size"] != 5 or ms[0]["name"] != FOUNDRY for z, load, ms in c.needs[1:]
            )
        ):
            continue
        key = c.details["item"], tuple(sorted(c.details["chain"]))
        eligible[key].append(c)
    replacements = {}
    skip = set()
    for group in eligible.values():
        queue = sorted(group, key=lambda c: (min(downstream[c.index]), c.index))
        while len(queue) > 1:
            first = queue.pop(0)
            for length in range(min(g.cfg.bank - 1, len(queue)), 0, -1):
                try:
                    replacement = bank(g.p, [first] + queue[:length], g.cfg)
                except Infeasible:
                    continue
                replacements[first.index] = replacement
                skip.update(c.index for c in queue[:length])
                del queue[:length]
                break
    g.cells = [replacements.get(c.index, c) for c in g.cells if c.index not in skip]
    for i, c in enumerate(g.cells):
        c.index = i
        for t in c.inputs + c.outputs:
            t.owner = i
