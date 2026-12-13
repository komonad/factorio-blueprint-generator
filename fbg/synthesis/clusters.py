"""Local direct-insertion motifs selected by stoichiometry and physical port geometry."""

from __future__ import annotations

from math import ceil

from fbg.board import BULK, STACK, E, N, S
from fbg.placement.beacons import Demand, allocate
from fbg.planning.model import FLUIDS, FOUNDRY, FURNACE, MACH, RULES
from fbg.synthesis.cells import Cell, Infeasible, Pin, Track, _mix


def weave(b, xs, y, buffered):
    """Carry low-rate ingredients on express and keep the main product on turbo."""
    from fbg.routing.weave import DORMANT, materialize, schedule

    windows = tuple(
        (x + dx - 1, x + dx + 1, int(not (buffered and x == xs[-1] and dx > 0)), 1)
        for x in xs
        for dx in (-2, 2)
    )
    start, end = xs[0] - 6, xs[-1] + 6
    initial = (DORMANT, 0)
    path = schedule(start, end, windows, initial, through=0)
    if path is None:
        raise Infeasible("no collection path")
    collect, feed = materialize(b, start, y, path, initial)
    for xx in (max(feed) + 1,):
        if (xx, y) not in b.occ:
            b.reserved.add((xx, y))
    return sorted(feed), sorted(collect)


def fan_shape(p, item):
    """A consumer pair, a common producer, two molten-fed leaves, and one raw belt."""
    r = p.recipe(item)
    stream = p.ingredients(r)
    if MACH[p.building(r)]["size"] != 3 or len(stream) != 3 or set(stream) & FLUIDS:
        return
    bridge = max(stream, key=stream.get)
    if not p.single_source(bridge) or stream[bridge] < 2 * sum(v for k, v in stream.items() if k != bridge):
        return
    z = p.recipe(bridge)
    ingredients = p.ingredients(z)
    if MACH[p.building(z)]["size"] != 3 or len(ingredients) != 3:
        return
    raw = [k for k in ingredients if k in p.raw and k not in FLUIDS]
    leaves = [k for k in ingredients if p.single_source(k) and k not in FLUIDS]
    if len(raw) != 1 or len(leaves) != 2:
        return
    liquid = set()
    for k in leaves:
        rr = p.recipe(k)
        if p.building(rr) != FOUNDRY:
            return
        liquid.update(p.ingredients(rr))
    if len(liquid) != 1 or not liquid <= FLUIDS:
        return

    def load(k):
        return ingredients[k] / (p.output(p.recipe(k), k) * p.capacity(p.recipe(k), 7))

    return r, bridge, z, raw[0], tuple(sorted(leaves, key=load)), next(iter(liquid))


def fan(
    p,
    item,
    qty,
    *,
    groups=None,
    pitch=14,
    margin=0.02,
    raw_arm=STACK,
    leaf_arm=STACK,
    pick="turn",
    tails=(),
    split_feeds=False,
    serial_feeds=False,
    open_core=False,
    recessed=False,
):
    shape = fan_shape(p, item)
    if not shape or not 0 < qty <= 240 or not 12 <= pitch <= 20:
        raise Infeasible("incompatible fan")
    r, bridge, z, raw, leaves, liquid = shape
    crafts_total = qty / p.output(r, item)
    bridge_total = crafts_total * p.ingredients(r)[bridge]
    work = bridge_total / p.output(z, bridge)
    raw_total = work * p.ingredients(z)[raw]
    flows = {k: crafts_total * v / 2 for k, v in p.ingredients(r).items() if k != bridge}
    if max(flows.values()) > 85:
        raise Infeasible("weave capacity")
    if groups is None:
        groups = max(
            1,
            ceil(crafts_total * (1 + margin) / 4 / p.capacity(r, 8)),
            ceil(raw_total / 2 / 78),
            ceil(bridge_total / 4 / 105),
        )
        for k in leaves:
            groups = max(
                groups,
                ceil(
                    work
                    * p.ingredients(z)[k]
                    * (1 + margin)
                    / p.output(p.recipe(k), k)
                    / p.capacity(p.recipe(k), 7)
                ),
            )
    c = Cell("fan")
    c.details = dict(
        recipe=r,
        item=item,
        count=4 * groups,
        groups=groups,
        pitch=pitch,
        rate=float(qty),
        chain=[bridge, *leaves],
    )
    b = c.board
    xs = [i * pitch for i in range(groups)]
    batch_limit = max(1, min(3, int(215 * 2 * groups / raw_total)))
    reach = RULES["belts"]["turbo"]["reach"]
    serial = serial_feeds and pick == "turn" and pitch - 1 <= reach + 2 and batch_limit >= 2
    if serial:
        batch_limit = 2
        c.details["serial_pairs"] = 2 * (groups // 2)
    # A single mouth per batch can act as its port. A batch with a splitter
    # needs the two rows beyond the longest tunnel.
    recessed = recessed and split_feeds and (serial or batch_limit == 1)
    entry = 15 if recessed else 16
    if recessed:
        b.tags["side_ports"] = True
        c.details["recessed_feeds"] = True
    start, end = -9, xs[-1] + 9
    req = []

    def need(recipe, throughput, units):
        req.append(Demand(recipe, float(throughput), units))

    for sign in (-1, 1):
        inward, out = (S, N) if sign < 0 else (N, S)
        y = 9 * sign
        line = 12 * sign
        feed, collect = weave(b, xs, line, sign in tails)
        _mix(c, Track(tuple(flows), "express"), flows, -7, line)
        b.path((collect[-1] + 1, line), (end, line), (end, 0))
        consumers = []
        for station, x in enumerate(xs):
            m = b.machine(x, 5 * sign, z, building=p.building(z), plan=p)
            need(z, work / (2 * groups), [m])
            pair = []
            for dx in (-1, 1):
                cx = x + dx * 2
                m = b.machine(cx, y, r, building=p.building(r), plan=p)
                consumers.append(m)
                pair.append(m)
                grab = min((u for u in feed if abs(u - cx) <= 1), key=lambda u: abs(u - cx))
                b.arm(grab, 11 * sign, inward, BULK)
                if x == xs[-1] and dx > 0 and sign in tails:
                    b.arm(x + 4, 10 * sign, E, STACK)
                    b.path((x + 5, 10 * sign), (x + 7, 10 * sign), (x + 7, line))
                    c.details.setdefault("buffers", []).append((x + 4, 10 * sign))
                else:
                    drop = min((u for u in collect if abs(u - cx) <= 1), key=lambda u: abs(u - cx))
                    b.arm(drop, 11 * sign, out, STACK)
                b.arm(x + dx, 7 * sign, out, STACK)
                b.arm(x + dx, 3 * sign, out, leaf_arm)
            need(r, crafts_total / (2 * groups), pair)
            b.arm(x - 2, 4 * sign, E, raw_arm)
            if serial and station % batch_limit:
                # An underground entry is a pickup tile. Keeping the entire
                # link on that line leaves the adjacent beacon band available.
                start_x = xs[station - 1] - 3
                exit_x = min(x - 4, start_x + reach)
                b.tunnel((start_x, 4 * sign), (exit_x, 4 * sign))
                for px in range(exit_x + 1, x - 3):
                    b.belt(px, 4 * sign)
                b.belt(x - 3, 4 * sign, out)
                continue
            b.tunnel((x - 5, entry * sign), (x - 5, 6 * sign))
            if pick == "pair":
                b.path((x - 5, 5 * sign), (x - 3, 5 * sign), (x - 3, 3 * sign))
                b.arm(x - 2, 5 * sign, E, raw_arm)
            elif pick == "end":
                b.path((x - 5, 5 * sign), (x - 3, 5 * sign), (x - 3, 3 * sign))
            else:
                b.path((x - 5, 5 * sign), (x - 5, 4 * sign), (x - 3, 4 * sign))
                if not serial or station + 1 == len(xs):
                    b.belt(x - 3, 4 * sign, {"turn": out, "in": inward, "straight": E}[pick])
        for first in range(0, groups, batch_limit):
            batch = xs[first : first + batch_limit]
            belt_y = sign * (17 if split_feeds else 18 + first // batch_limit)
            request = raw_total * len(batch) / (2 * groups)
            if recessed:
                c.inlet(raw, request, Pin(batch[0] - 5, entry * sign, inward), request > 110)
                continue
            pos = batch[0] - 7 if split_feeds else start
            direction = inward if split_feeds and first else E
            c.inlet(raw, request, Pin(pos, belt_y, direction), request > 110)
            if serial:
                batch = batch[:1]
            for x in batch[:-1]:
                b.path((pos, belt_y), (x - 6, belt_y))
                b.add("turbo-splitter", x - 6, belt_y + (sign < 0), E)
                b.path((x - 5, belt_y - sign), (x - 5, 16 * sign))
                pos = x - 5
            b.path((pos, belt_y), (batch[-1] - 5, belt_y), (batch[-1] - 5, 16 * sign))
    for i, x in enumerate(xs):
        for dx, k in zip((-3, 3), leaves):
            recipe = p.recipe(k)
            m = b.machine(x + dx, 0, recipe, S, FOUNDRY, plan=p)
            need(recipe, work * p.ingredients(z)[k] / groups / p.output(recipe, k), [m])
        b.pipes((x - 4, -3), (x - 3, -3), material=liquid)
        b.tunnel((x - 2, -3), (x + 2, -3), "pipe")
        b.pipes((x + 3, -3), (x + 4, -3), material=liquid)
        if i:
            b.tunnel((xs[i - 1] + 5, -3), (x - 5, -3), "pipe")
    c.pipe(liquid, -5, -3)
    b.belt(end, 0)
    b.belt(end + 1, 0)
    c.outlet(item, qty, Pin(end + 1, 0))
    from fbg.board import move

    blocked = [move(p.pin.at(), p.pin.d, -1) for p in c.inputs] + [(-6, -3), (end + 2, 0)]
    if open_core:
        c.needs = [(q.recipe, q.rate, q.machines) for q in req]
        return c
    stats = allocate(b, req, (start, -15, end, 16), margin, blocked, seconds=1.5, gap=0.001)
    c.details.update(allocation=stats["groups"], beacons=stats["count"])
    return c


def star_shape(p, item):
    """One three-square consumer surrounded by three or four smelters."""
    r = p.recipe(item)
    if MACH[p.building(r)]["size"] != 3 or set(p.ingredients(r)) & FLUIDS:
        return
    brick = leaf = extra = None
    for k in p.ingredients(r):
        if p.single_source(k):
            z = p.recipe(k)
            inputs = set(p.ingredients(z))
            if p.building(z) == FURNACE and len(inputs) == 1 and inputs <= set(p.raw):
                brick = k
                continue
            if p.building(z) == FOUNDRY and len(inputs) == 1 and inputs <= FLUIDS:
                leaf = k
                continue
        if extra:
            return
        extra = k
    if brick and (leaf or not extra):
        return r, brick, leaf, extra


def star(p, item, qty, *, groups=2, pitch=10, margin=0.04, rim=0, paired_pickups=False, open_core=False):
    shape = star_shape(p, item)
    if not shape or not 0 < qty <= 115 or not 8 <= pitch <= 11:
        raise Infeasible("incompatible smelting cluster")
    r, brick, leaf, extra = shape
    work = qty / p.output(r, item)
    furnace = p.recipe(brick)
    (raw,) = p.ingredients(furnace)
    bricks = work * p.ingredients(r)[brick]
    smelt = bricks / p.output(furnace, brick)
    n = 3 if leaf else 4
    raw_total = smelt * p.ingredients(furnace)[raw]
    if float(raw_total) / groups / n > 65 or raw_total * 2 / n > 225:
        raise Infeasible("smelter feed")
    c = Cell("star")
    c.details = dict(
        recipe=r,
        item=item,
        count=groups,
        pitch=pitch,
        rate=float(qty),
        chain=[brick] + ([leaf] if leaf else []),
    )
    b = c.board
    xs = [i * pitch for i in range(groups)]
    req = []
    upper = []
    lower = []
    if extra:
        amount = work * p.ingredients(r)[extra] / groups
        if amount > 62:
            raise Infeasible("secondary feed")
    subgroups = []
    for i, x in enumerate(xs):
        first = len(req)
        m = b.machine(x, 0, r, building=p.building(r), plan=p)
        req.append(Demand(r, float(work / groups), [m]))
        units = []
        for side in (-1, 1):
            for dx in (-1, 1):
                toward = S if side < 0 else N
                if leaf and side < 0 and dx > 0:
                    z = p.recipe(leaf)
                    part = work * p.ingredients(r)[leaf] / groups
                    if part > 110:
                        raise Infeasible("direct foundry hand")
                    cast = b.machine(x + 3, -5, z, S, FOUNDRY, plan=p)
                    req.append(Demand(z, float(part / p.output(z, leaf)), [cast]))
                    b.arm(x + 1, -2, S, STACK)
                    (material,) = p.ingredients(z)
                    c.pipe(material, x + 4, -8)
                else:
                    cx = x + 2 * dx
                    units.append(b.machine(cx, side * 4, furnace, building=FURNACE, plan=p))
                    b.arm(cx, side * 6, toward, STACK)
                    b.arm(x + dx, side * 2, toward, BULK)
                    (upper if side < 0 else lower).append(cx)
        req.append(Demand(furnace, float(smelt / groups), units))
        subgroups.append(tuple(range(first, len(req))))
        if extra:
            b.arm(x, -2, S, BULK)
            entry = (-13, -10, -8)[rim]
            b.tunnel((x, entry + 1), (x, -3))
            b.belt(x, entry, S)
            c.inlet(extra, amount, Pin(x, entry, S))
        b.arm(x + 2, 1, E, STACK)
        if i:
            b.tunnel((xs[i - 1] + 4, 1), (x + 3, 1))
        else:
            b.belt(x + 3, 1)
    if len(subgroups) > 1:
        c.details["flow_groups"] = subgroups
    for sign, points in ((-1, upper), (1, lower)):
        y = sign * 7
        amount = raw_total * len(points) / (n * groups)
        if leaf and sign < 0:
            if (
                paired_pickups
                and len(points) == 2
                and amount <= 120
                and points[1] - points[0] <= RULES["belts"]["turbo"]["reach"]
            ):
                b.tunnel((points[0], y), (points[1], y))
                c.inlet(raw, amount, Pin(points[0], y))
                b.reserved.add((points[1] + 1, y))
            elif groups > 1:
                # Each short feed terminates before the next cast.
                for x in points:
                    b.belt(x, y, E)
                    c.inlet(raw, amount / len(points), Pin(x, y))
            else:
                b.belt(points[0], y)
                c.inlet(raw, amount, Pin(points[0], y))
        else:
            c.inlet(raw, amount, Pin(points[0], y), amount > 110)
            b.path((points[0], y), (points[-1] + 1, y))
            b.reserved.add((points[-1] + 1, y))
    c.outlet(item, qty, Pin(xs[-1] + 3, 1))
    from fbg.board import move

    blocked = [move(t.pin.at(), t.pin.d, -1) for t in c.inputs] + [(xs[-1] + 4, 1)]
    for ps in c.fluids.values():
        blocked.extend((x, y - 1) for x, y in ps)
    if open_core:
        c.needs = [(q.recipe, q.rate, q.machines) for q in req]
        return c
    stats = allocate(
        b, req, (-6, -11 if leaf else -10, xs[-1] + 7, 11), margin, blocked, seconds=1, gap=0.001
    )
    if rim == 2:
        # Only internal towers are part of the core. The top and bottom sides
        # can share the global three-tile strip with neighbouring cells.
        b.remove(
            [
                e
                for e in b.entities
                if e["name"] == "beacon" and (e["position"]["y"] < -7 or e["position"]["y"] > 8)
            ]
        )
        c.needs = [(q.recipe, q.rate, q.machines) for q in req]
    c.details.update(allocation=stats["groups"], beacons=stats["count"])
    return c
