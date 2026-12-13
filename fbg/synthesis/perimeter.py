"""Single-machine feed points on the three faces away from a discharge belt."""

from fbg.board import E, N, S, W, move, opposite
from fbg.planning.model import FLUIDS, MACH
from fbg.synthesis.cells import (
    Cell,
    Infeasible,
    Pin,
    hand_candidates,
    ports,
    prefer_points,
    release_settings,
)


def _contacts(size, blocked):
    """Offer symmetric pickup pairs first, keeping a gap for routing corners."""
    origin = -(size // 2)
    edge = origin + size
    for v in sorted(range(origin, edge), key=lambda point: (-abs(point), point)):
        for hand, travel in (((origin - 1, v), E), ((v, origin - 1), S), ((edge, v), W)):
            belt = move(hand, opposite(travel))
            if hand not in blocked and belt not in blocked:
                yield hand, belt, travel


def perimeter(plan, item, rate, cfg):
    """Give each ingredient its own belt end and inserter, with no lane sharing."""
    recipe = plan.recipe(item)
    machine = plan.building(recipe)
    size = MACH[machine]["size"]
    count = rate / plan.output(recipe, item)
    inputs = plan.ingredients(recipe)
    solids = sorted(inputs.keys() - FLUIDS, key=lambda k: (-inputs[k], k))
    if not cfg.shared or item in FLUIDS or len(solids) > 3 * size:
        raise Infeasible("insufficient independent pickup points")
    if plan.capacity(recipe, cfg.towers) < count * (1 + cfg.reserve):
        raise Infeasible("insufficient single-machine capacity")
    c = Cell("perimeter")
    b = c.board
    floor = size - size // 2
    for d in (N, E, S, W):
        pipes = list(ports(recipe, machine, d))
        if any(y == floor for _, (_, y), _ in pipes):
            continue
        available = list(_contacts(size, {p for _, p, _ in pipes}))
        if len(solids) <= len(available):
            break
    else:
        raise Infeasible("no free discharge face")
    m = b.machine(0, 0, recipe, d, machine, plan=plan)
    for name, point, _ in pipes:
        c.pipe(name, *point)
    for name, (hand, belt, travel) in zip(solids, available):
        demand = count * inputs[name]
        kind, quality, _ = hand_candidates("feed", demand, 1, cfg, loads=((name, demand),))
        b.arm(*hand, travel, kind, quality=quality)
        b.belt(*belt, travel)
        c.inlet(name, demand, Pin(*belt, travel))
    kind, quality, hands = hand_candidates("extract", rate, size, cfg, loads=((item, rate),))
    xs = prefer_points(range(floor - size, floor), 0)[:hands]
    for x in xs:
        b.arm(x, floor, S, kind, quality=quality, **release_settings(plan, item, rate / hands, cfg))
    b.path((min(xs), floor + 1), (max(xs) + 1, floor + 1))
    c.outlet(item, rate, Pin(max(xs), floor + 1))
    c.needs.append((recipe, count, [m]))
    c.details.update(recipe=recipe, item=item, rate=float(rate), count=1)
    return c
