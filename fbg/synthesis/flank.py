"""A fluid-fed producer supplies adjacent machines on opposite faces."""

from fbg.board import E, N, S, W
from fbg.planning.model import FLUIDS, FOUNDRY, MACH
from fbg.synthesis.cells import (
    Cell,
    Infeasible,
    Pin,
    _arm_row,
    _place_hands,
    plan_pickups,
    ports,
    prefer_points,
)


def shape(g, item, rate):
    if item in g.p.outlets():
        return
    p = g.p
    r = p.recipe(item)
    size = MACH[p.building(r)]["size"]
    inputs = g.p.ingredients(r)
    if size not in (3, 4) or set(inputs) & FLUIDS or not 2 <= len(inputs) <= 3:
        return
    original = g._row(item, rate)
    if not original or original.details.get("chain"):
        return
    n = original.details["count"]
    if n < 2 or n > 5:
        return
    work = rate / p.output(r, item)
    for k in sorted(inputs, key=lambda k: -inputs[k]):
        if not p.single_source(k):
            continue
        recipe = p.recipe(k)
        if p.building(recipe) != FOUNDRY or not set(g.p.ingredients(recipe)) <= FLUIDS:
            continue
        share = work * inputs[k]
        if n % 2 and g.cfg.casters & 1 and share > g.cfg.lane:
            pass
        elif n == 2 and g.cfg.casters & 2 and share > g.cfg.lane * 0.65:
            pass
        else:
            continue
        flow = {a: v * work for a, v in inputs.items() if a != k}
        if max(flow.values()) > (2 if len(flow) == 1 else 1) * g.cfg.lane:
            continue
        return r, k, recipe, flow, n, size


def build(g, item, rate, form):
    p, cfg = g.p, g.cfg
    recipe, part, z, flows, n, size = form
    width = size * 2 + 7
    halves = 1 + (n % 2)
    work = rate / p.output(recipe, item)
    amount = work * g.p.ingredients(recipe)[part] / n
    cast = 2 * amount / p.output(z, part)
    if float(cast) * (1 + cfg.reserve) > p.capacity(z, cfg.towers):
        raise Infeasible("foundry capacity")
    c = Cell("row")
    b = c.board
    c.details = dict(
        recipe=recipe,
        item=item,
        count=n * halves,
        chain=[part],
        rate=float(rate * halves),
        flanks=n * halves // 2,
        tracks=[list(flows)],
    )
    spans = []
    top = 4 - size
    for i in range(n * halves // 2):
        x = i * width + size + 3
        cy = 2
        m = b.machine(x, cy, z, S, FOUNDRY, plan=p)
        for liquid, (dx, dy), _ in ports(z, FOUNDRY, S):
            c.pipe(liquid, x + dx, cy + dy)
        c.needs.append((z, cast, [m]))
        for side in (-1, 1):
            lo = x - 3 - size if side < 0 else x + 4
            cx = lo + size // 2
            e = b.machine(cx, top + size // 2, recipe, N, p.building(recipe), plan=p)
            _arm_row(
                b,
                [(x + 3 * side, y) for y in prefer_points(range(top, 4), 2)],
                W if side < 0 else E,
                amount,
                "direct",
                cfg,
            )
            spans.append((lo, cx, e))
    y = top - 2
    oy = 5
    loads = tuple((k, q / n) for k, q in flows.items())
    for side in range(halves):
        group = spans[side * n : (side + 1) * n]
        c.needs.append((recipe, work, [m for a, x, m in group]))
        # A buried input span exposes the molten port and its approach tile.
        incoming = E if not side else W
        outgoing = (W if not side else E) if halves == 2 else E
        start = group[0][0] if not side else group[-1][0] + size - 1
        for key, d in zip(flows, (S, N)):
            c.inlet(
                key,
                flows[key],
                Pin(start, y, d if len(flows) == 2 else incoming),
                len(flows) == 1 and flows[key] > cfg.lane,
            )
        for j, (lo, cx, e) in enumerate(group):
            pads = prefer_points(range(lo, lo + size), cx)
            if len(flows) == 2 and start in pads:
                pads.remove(start)
            hands, load = plan_pickups(loads, len(pads), cfg)
            c.details["pickup_utilization"] = max(load, c.details.get("pickup_utilization", 0))
            _place_hands(b, [(x, y + 1) for x in pads], S, hands, cfg.flexible)
            _arm_row(
                b,
                [(x, oy - 1) for x in prefer_points(range(lo, lo + size), cx)],
                S,
                rate / n,
                "extract",
                cfg,
                loads=((item, rate / n),),
                plan=p,
            )
            for xx in range(lo, lo + size):
                b.belt(xx, y, incoming)
            if j:
                a = group[j - 1][0] + size
                if lo - a == 7:
                    u, v = (a, lo - 1) if incoming == E else (lo - 1, a)
                    b.tunnel((u, y), (v, y))
        first, last = group[0][0], group[-1][0] + size - 1
        b.reserved.add(((last + 1 if incoming == E else first - 1), y))
        for xx in range(first, last + 1):
            b.belt(xx, oy, outgoing)
        c.outlet(item, rate, Pin(last if outgoing == E else first, oy, outgoing))
    return c


def combine(g, item, bins):
    left = []
    queue = list(bins)
    while queue:
        q, targets = queue.pop(0)
        form = shape(g, item, q)
        entries = [targets]
        if form and form[4] % 2:
            match = next((i for i, (rate, _) in enumerate(queue) if rate == q), None)
            if match is None:
                form = None
        if form:
            try:
                cell = build(g, item, q, form)
            except Infeasible:
                pass
            else:
                if len(cell.outputs) == 2:
                    entries.append(queue.pop(match)[1])
                g.add(cell)
                for out, taps in zip(cell.outputs, entries, strict=True):
                    g._split_to(out, taps)
                continue
        left.append((q, targets))
    return left
