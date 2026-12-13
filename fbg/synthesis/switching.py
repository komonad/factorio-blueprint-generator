"""Batch-compatible molten recipes using filtered unloaders and two hysteresis gates."""

from math import ceil, floor

from fbg.board import BULK, STACK, E, N, S
from fbg.planning.model import FLUIDS, FOUNDRY, REC
from fbg.synthesis.cells import Cell, Infeasible, Pin, ports


def condition(signal, comparator, value, op="and"):
    return dict(first_signal=signal, comparator=comparator, constant=value, compare_type=op)


def controller(b, machine, gates, source, z, item, first, xy, low, high):
    """Hysteresis on the stock signal with a fixed priority between recipe requests."""
    product = dict(name=item, type="item")
    recipe = dict(type="recipe", name=z)
    conds = [condition(product, "<", low), condition(recipe, ">", 0, "or"), condition(product, "<", high)]
    if gates:
        priority = dict(type="recipe", name=first)
        conds.insert(1, condition(priority, "=", 0))
        conds.append(condition(priority, "=", 0))
    output = dict(signal=recipe, copy_count_from_input=False, constant=1)
    behavior = dict(decider_conditions=dict(conditions=conds, outputs=[output]))
    gate = b.add("decider-combinator", *xy, E, control_behavior=behavior)
    b.wire(source, gate, 1, 1)
    b.wire(gate, gate, 4, 2)
    b.wire(gate, machine, 3, 1)
    if gates:
        b.wire(gates[0], gate, 4, 2)
    gates.append(gate)


def compatible(p, recipes):
    liquids = [tuple(p.ingredients(z)) for z in recipes]
    return (
        len(recipes) == 2
        and all(p.building(z) == FOUNDRY for z in recipes)
        and p.modules(recipes[0]) == p.modules(recipes[1])
        and len(set(liquids)) == 1
        and len(liquids[0]) == 1
        and liquids[0][0] in FLUIDS
    )


def multiplex(p, c):
    """A common foundry supplies two stock-controlled buffers on the same face.

    The filtered paths stay independent. A third path adds charging capacity
    when the total demand approaches a full stack inserter's sustained rate.
    """
    from fbg.board import tiles
    from fbg.planning.model import MACH

    if (
        c.kind != "row"
        or len(c.details.get("chain", ())) != 2
        or c.details.get("count") != 1
        or len(c.needs) != 3
        or c.board.wires
    ):
        return
    r, qty, targets = c.needs[0]
    if len(targets) != 1 or MACH[targets[0]["name"]]["size"] < 3:
        return
    items = sorted(c.details["chain"], key=lambda k: -REC[p.recipe(k)]["time"] / p.output(p.recipe(k), k))
    recipes = [p.recipe(k) for k in items]
    if not compatible(p, recipes):
        return
    rates = [qty * p.ingredients(r)[k] for k in items]
    if max(rates) > 62 or max(rates) > 2 * min(rates):
        return
    duty = sum(q / (p.output(z, k) * p.capacity(z, 4)) for k, z, q in zip(items, recipes, rates))
    if duty > 0.58:
        return
    # Preserve the consumer terminals and the orientation of every external net.
    new = Cell("row", inputs=c.inputs, outputs=c.outputs, index=c.index)
    b = new.board
    size = MACH[targets[0]["name"]]["size"]
    if any(t.pin.x < 0 or t.pin.x >= size for t in c.inputs + c.outputs):
        return
    for e in c.board.entities:
        if not all(0 <= x < size for x, y in tiles(e)):
            continue
        attrs = {k: v for k, v in e.items() if k not in ("name", "entity_number", "position", "direction")}
        copied = b.add(
            e["name"], floor(e["position"]["x"]), floor(e["position"]["y"]), e.get("direction", 0), **attrs
        )
        if e is targets[0]:
            target = copied
    b.reserved.update((x, y) for x, y in c.board.reserved if 0 <= x <= size)
    if c.board.jumps:
        return
    m = b.machine(-6, 2, recipes[0], E, FOUNDRY, control_behavior={"set_recipe": True}, plan=p)
    for k, (x, y), _ in ports(recipes[0], FOUNDRY, E):
        new.pipe(k, x - 6, y + 2)
    gates = []
    bins = []
    low = max(128, ceil(4 * max(rates)))
    high = low * 2
    for i, (k, z) in enumerate(zip(items, recipes)):
        y = 1 + 2 * i
        b.arm(-3, y, E, STACK, k)
        chest = b.add("steel-chest", -2, y)
        bins.append(chest)
        b.arm(-1, y, E, BULK, k)
        controller(b, m, gates, chest, z, k, recipes[0], (2 * i - 6, 5), low, high)
    if sum(rates) > 92:
        b.arm(-3, 2, E, BULK)
        bins.append(b.add("steel-chest", -2, 2))
        b.arm(-1, 2, E, BULK)
        b.wire(bins[0], bins[2], 1)
        b.wire(bins[1], bins[2], 1)
    equivalent = (
        sum(q * REC[z]["time"] / p.output(z, k) for k, z, q in zip(items, recipes, rates))
        / REC[recipes[0]]["time"]
    )
    minimum = 3 if sum(rates) > 92 else 2
    safety = max(equivalent * 1.55, 0.96 * p.capacity(recipes[0], minimum))
    new.needs = [(r, qty, [target]), (recipes[0], safety, [m])]
    new.details = dict(
        c.details,
        switch=dict(
            recipes=recipes,
            stock=[low, high],
            items=items,
            bins=[list(next(tiles(e))) for e in bins],
            consumer=list(target["position"].values()),
            rates=[float(q) for q in rates],
            nominal_at_four=float(duty),
        ),
    )
    return new


def batch_cell(p, rates, *, period=8):
    if len(rates) != 2:
        raise Infeasible("batch cell requires two products")
    names = sorted(rates, key=lambda k: (rates[k], k))
    recipes = [p.recipe(k) for k in names]
    if not compatible(p, recipes):
        raise Infeasible("batch recipes need one common fluid and identical modules")
    counts = [rates[k] / p.output(z, k) for k, z in zip(names, recipes)]
    nominal = sum(n / p.capacity(z, 2) for n, z in zip(counts, recipes))
    if nominal > 0.48 or sum(rates.values()) > 46:
        raise Infeasible("batch service budget")
    c = Cell("batch")
    c.details = dict(recipes=recipes, rates={k: float(v) for k, v in rates.items()}, period=period)
    b = c.board
    machine = b.machine(0, 0, recipes[0], E, FOUNDRY, control_behavior={"set_recipe": True}, plan=p)
    for k, (x, y), _ in ports(recipes[0], FOUNDRY, E):
        c.pipe(k, x, y)
    equivalent = sum(n * REC[z]["time"] for n, z in zip(counts, recipes)) / REC[recipes[0]]["time"]
    c.needs.append((recipes[0], equivalent * 2, [machine]))
    gates = []
    for sign, k, z in zip((-1, 1), names, recipes):
        direction = N if sign < 0 else S
        b.arm(0, 3 * sign, direction, BULK, k)
        chest = b.add("steel-chest", 0, 4 * sign)
        limit = min(16, 4 * max(1, ceil(float(rates[k]) / 24)))
        b.arm(0, 5 * sign, direction, STACK, k, override_stack_size=limit)
        b.belt(0, 6 * sign)
        c.outlet(k, rates[k], Pin(0, 6 * sign))
        low = max(32, ceil(float(rates[k]) * period))
        controller(b, machine, gates, chest, z, k, recipes[0], (2, 4 * sign), low, 2 * low)
    return c


def coalesce(g):
    """Pair low-utilization single-output foundries and reconnect their existing consumers."""
    from fbg.synthesis.motifs import policy

    def enabled(c):
        return all(g.p.single_source(t.item) and policy(g.cfg, t.item).switches for t in c.outputs)

    g.cells = [(multiplex(g.p, c) or c) if enabled(c) else c for c in g.cells]
    candidates = []
    for c in g.cells:
        if (
            c.kind == "row"
            and not c.inputs
            and len(c.outputs) == 1
            and enabled(c)
            and not c.details.get("chain")
            and c.details.get("count") == 1
            and g.p.building(c.details["recipe"]) == FOUNDRY
        ):
            t = c.outputs[0]
            candidates.append((float(t.rate), c.index, t))
    removed = set()
    replacements = {}
    for _, i, a in sorted(candidates):
        if i in removed or i in replacements:
            continue
        for _, j, z in sorted(candidates, reverse=True):
            if i == j or j in removed or j in replacements or a.item == z.item:
                continue
            try:
                c = batch_cell(g.p, {a.item: a.rate, z.item: z.rate})
            except Infeasible:
                continue

            for k, t in enumerate(c.outputs):
                orig = a if t.item == a.item else z
                orig.pin = t.pin
                c.outputs[k] = orig
            replacements[i] = c
            removed.add(j)
            break
    g.cells = [replacements.get(c.index, c) for c in g.cells if c.index not in removed]
    for i, c in enumerate(g.cells):
        c.index = i
        for t in c.inputs + c.outputs:
            t.owner = i
