"""Enumerate feasible machine and module combinations for one recipe."""

from dataclasses import dataclass
from fractions import Fraction as F

from fbg.planning.catalog import PROD, SPEED, product_amount


@dataclass(frozen=True)
class Setup:
    recipe: str
    building: str
    prod: int


def _charge(plan, setup, objective, build_prices):
    machine = plan.rules.machines[setup.building]
    if objective == "cost":
        from fbg.reports.metrics import price

        quality = "@legendary" if plan.rules.quality else "@normal"
        return (
            price(setup.building + quality, build_prices)
            + setup.prod * price(PROD + quality, build_prices)
            + (machine["slots"] - setup.prod) * price(SPEED + quality, build_prices)
        )
    if objective == "area":
        return machine["size"] * (machine["size"] + 7)
    if objective == "arms":
        return 1 + len(plan.rules.recipes[setup.recipe]["inputs"])
    return 1e-5 if objective == "inputs" else 1


def variants(plan, recipe, towers, objective, build_prices, *, enumerate_all):
    """For identical material columns retain the speed versus cost frontier."""
    rules = plan.rules
    rec = rules.recipes[recipe]
    choices = (
        [plan.building(recipe)] if recipe in plan.buildings or not enumerate_all else rules.options[recipe]
    )
    candidates = []
    for building in choices:
        if not rules.machines[building]["beacons"] and len(choices) > 1:
            continue
        maximum = rules.productivity_slots(recipe, building)
        counts = (
            [plan.modules(recipe)]
            if recipe in plan.productivity_modules or not enumerate_all
            else range(maximum + 1)
        )
        for n in counts:
            if n > maximum:
                continue
            key = Setup(recipe, building, n)
            speed = rules.crafts(recipe, towers, building, prod_slots=n)
            charge = _charge(plan, key, objective, build_prices)
            factor = rules.factor(recipe, plan.levels, building, n)
            inputs = rules.ingredients(recipe, towers, building, n)
            net = {k: -F(v) for k, v in inputs.items()}
            for item in rec["outputs"]:
                net[item] = net.get(item, 0) + product_amount(rec, item, factor)
            candidates.append((key, net, speed, charge))
    kept = []
    for key, net, speed, charge in sorted(candidates, key=lambda v: (v[3], -v[2])):
        if any(other == net and value >= speed for _, other, value, _ in kept):
            continue
        kept.append((key, net, speed, charge))
    return kept
