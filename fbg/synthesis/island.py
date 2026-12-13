"""A two-axis direct-insertion tree around a four-tile producer."""

from fbg.board import E, N, S, W
from fbg.planning.model import FLUIDS, MACH
from fbg.synthesis.cells import Cell, Infeasible, Pin, _arm_row, ports, prefer_points


def shape(p, item):
    r = p.recipe(item)
    if MACH[p.building(r)]["size"] != 4:
        return
    solids = [k for k in p.ingredients(r) if k not in FLUIDS]
    if len(solids) != 2:
        return
    base, tap = sorted(solids, key=lambda k: -p.ingredients(r)[k])
    if not p.single_source(base):
        return
    z = p.recipe(base)
    leaves = list(p.ingredients(z))
    if len(leaves) != 2 or any(not p.single_source(k) or k in FLUIDS for k in leaves):
        return
    if MACH[p.building(z)]["size"] != 4:
        return
    for k in leaves:
        u = p.recipe(k)
        if MACH[p.building(u)]["size"] != 5 or not set(p.ingredients(u)) <= FLUIDS:
            return
    return r, z, base, tap, leaves


def build(p, cfg, item, rates, form):
    r, z, base, tap, leaves = form
    c = Cell("island")
    b = c.board
    c.details = dict(recipe=r, item=item, count=2, rate=float(sum(rates)), chain=[base, *leaves])

    def unit(k, x, y, d, demand):
        building = p.building(k)
        if p.capacity(k, cfg.towers) < demand * (1 + cfg.reserve):
            raise Infeasible("island capacity")
        m = b.machine(x, y, k, d, building, plan=p)
        for fluid, (dx, dy), _ in ports(k, building, d):
            c.pipe(fluid, x + dx, y + dy)
        c.needs.append((k, demand, [m]))

    supply = sum(rates) / p.output(r, item) * p.ingredients(r)[base]
    demand = supply / p.output(z, base)
    unit(z, 0, 0, N, demand)
    for k, y, arm, d in zip(leaves, (-6, 5), (-3, 2), (S, N)):
        u = p.recipe(k)
        amount = demand * p.ingredients(z)[k]
        unit(u, 0, y, d, amount / p.output(u, k))
        _arm_row(b, [(x, arm) for x in prefer_points(range(-2, 2), 0)], d, amount, "direct", cfg)
    for q, x, arm, face, d, dir_ in zip(rates, (-5, 5), (-3, 2), (-7, 6), (W, E), (N, S)):
        work = q / p.output(r, item)
        unit(r, x, 0, dir_, work)
        amount = work * p.ingredients(r)[base]
        if amount <= cfg.lane or q > cfg.lane:
            raise Infeasible("island rate range")
        _arm_row(b, [(arm, y) for y in (1, 0, -1, -2)], d, amount, "direct", cfg)
        extra = work * p.ingredients(r)[tap]
        _arm_row(b, [(face, -3)], S, extra, "feed", cfg)
        _arm_row(b, [(face, 2)], S, q, "extract", cfg)
        b.belt(face, -4, E if x < 0 else W)
        c.inlet(tap, extra, Pin(face, -4, E if x < 0 else W))
        b.reserved.add((face + (1 if x < 0 else -1), -4))
        b.belt(face, 3, E)
        c.outlet(item, q, Pin(face, 3, E))
    return c


def combine(g, item, bins):
    if not (g.cfg.islands and g.cfg.shared and g.cfg.direct and len(bins) > 1):
        return bins
    form = shape(g.p, item)
    if not form:
        return bins
    queue = list(bins)
    left = []
    while len(queue) > 1:
        first = queue.pop(0)
        for i, row in enumerate(queue):
            try:
                c = build(g.p, g.cfg, item, (first[0], row[0]), form)
            except Infeasible:
                continue
            g.add(c)
            for out, (_, taps) in zip(c.outputs, (first, row)):
                g._split_to(out, taps)
            del queue[i]
            break
        else:
            left.append(first)
    return left + queue
