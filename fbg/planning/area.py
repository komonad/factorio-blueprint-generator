"""Shape-independent area relaxation and strip-count search."""

from fractions import Fraction
from math import ceil


def capacity_bound(plan, grid, connected):
    """Charge disjoint machine pads, fractional beacon area and half an arm per role.

    A beacon reaches the 9x9 square centered on its 3x3 pad. Inside each
    recipient choose a 3x3 subsquare meeting that range. Its center lies in
    [-5,5]^2 outside [-2,2]^2. Splitting each axis into intervals of lengths
    3, 3, 2, 3 gives 16 boxes. Four central boxes are forbidden and each of
    the others holds at most one center. Thus 9/12 tiles per contact is safe.

    For a machine of width s, the analogous center ring has an excluded
    square of side s+2 and a border of thickness three. This bounds contacts
    by 4 + 4 ceil((s+2)/3). Fractional work allows time sharing.
    """
    rules = plan.rules
    production = Fraction()
    by_recipe = {}
    for name, rate in plan.runs.items():
        building = plan.building(name)
        size = rules.machines[building]["size"]
        if size < 3:
            raise ValueError("range relaxation requires production pads of size at least three")
        maximum = min(len(rules.data["beacon"]["profile"]), 4 + 4 * ceil((size + 2) / 3))
        ends = sum(
            bool(set(v) - rules.fluids) for v in (plan.ingredients(name), rules.recipes[name]["outputs"])
        )
        choices = []
        for towers in range(maximum + 1):
            work = plan.capacity(name, towers)
            tiles = size * size + Fraction(9 * towers, 12) + Fraction(ends, 2)
            choices.append((tiles * rate / work, towers))
        value, count = min(choices)
        by_recipe[name] = dict(area=float(value), beacons=count)
        production += value
    # Source and sink columns remain exclusive. A full destination has at
    # least one belt tile to its left, even with opposing lane entrances.
    sources = sum(plan.belt_needs().values()) + sum(
        k in rules.fluids and v > 0 for k, v in plan.inputs.items()
    )
    sinks = sum(ceil(v / rules.belt_rate(k)) for k, v in plan.targets.items())
    low = max(sources, sinks, 1)
    core = ceil(production) + grid.size**2 + sinks
    best = None
    for height in range(low, max(low, core) + 1):
        if best is not None and height >= best:
            break
        width = ceil(core / height)
        if connected:
            from fbg.placement.construction import LOGISTICS, RANGE, SIZE

            while True:
                count = 1 + max(0, ceil((max(width, height) - 2 * RANGE) / (2 * LOGISTICS)))
                minimum = ceil((core + SIZE**2 * count) / height)
                if minimum <= width:
                    break
                width = minimum
        area = width * height
        best = area if best is None else min(best, area)
    return dict(
        area=best, fractional_production=float(production), minimum_interface=low, per_recipe=by_recipe
    )


def strip_counts(graph, ft, *, interface=None, depth=None):
    """Enumerate possible strip counts by a packing estimate independent of aspect."""
    from statistics import median

    from fbg.placement.packing import core

    dims = [core(c) for c in graph.cells if c.kind not in ("fork", "join", "goal")]
    if not dims:
        return [1]
    pitch = median(h for _, _, w, h in dims) + 3
    spans = [ceil((h + ft.aisle) / (8 + ft.aisle)) if h > 11 else 1 for _, _, w, h in dims]
    demand = sum((w + ft.gap) * k for (_, _, w, h), k in zip(dims, spans))
    widest = max(w for _, _, w, h in dims)

    def predicted(n):
        width = max(widest, ceil(demand / n) - ft.gap) + 2 * ft.border + 2
        height = n * pitch + 2 * ft.border - 3
        violation = (
            max(0, width - (depth or width)) * height + max(0, height - (interface or height)) * width
        )
        return width * height + 4 * violation

    return sorted(range(max(spans), len(dims) + 1), key=predicted) or [max(spans)]


def contractions(floor):
    """Probe the neighboring rectangles while preserving incidence and strip order."""
    from dataclasses import replace

    yield replace(floor, trim=floor.trim + 2)
    for side in (1, 2, 3):
        margins = list(floor.crop)
        if margins[side] >= floor.border + (3 if side == 2 else 0):
            continue
        margins[side] += 1
        yield replace(floor, crop=tuple(margins))
    if floor.gap > 1:
        yield replace(floor, gap=floor.gap - 1)
