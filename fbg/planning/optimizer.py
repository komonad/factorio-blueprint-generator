"""Discrete recipe choices, continuous material balance and integer equipment counts."""

from __future__ import annotations

from dataclasses import dataclass

from fbg.planning.model import Plan

# Unit prices are relative to one belt or one volume of fluid per second.
RAW_WEIGHTS = {
    "stone": 1,
    "coal": 1,
    "molten-iron": 0.1,
    "molten-copper": 0.1,
    "water": 0.001,
    "crude-oil": 0.1,
}


@dataclass
class Choice:
    plan: Plan
    value: float
    bound: float
    counts: dict
    engine: str
    variants: int


def choose(
    targets,
    *,
    levels=None,
    raw=None,
    prices=None,
    build_prices=None,
    automatic=False,
    objective="inputs",
    towers=8,
    forced=None,
    buildings=None,
    productivity_modules=None,
    oil=None,
    limits=None,
    utilization=1,
    game="space-age",
    surface="nauvis",
    expected=False,
    byproducts=False,
):
    """Plan continuous setup variants or integer equipment counts before physical layout."""
    from fbg.planning.balance import system

    plan = Plan(
        levels,
        forced or {},
        buildings or {},
        tuple(raw) if raw is not None else None,
        game,
        surface,
        productivity_modules or {},
        expected=expected,
        byproducts=byproducts,
        nominal_towers=towers,
    )
    plan.reset(targets)
    return optimize(
        plan,
        system(plan, fixed=False, oil=oil),
        integer=not automatic,
        automatic=automatic,
        prices=prices,
        build_prices=build_prices,
        objective=objective,
        towers=towers,
        limits=limits,
        utilization=utilization,
    )


def optimize(
    plan,
    model,
    *,
    integer,
    automatic=False,
    prices=None,
    build_prices=None,
    objective="inputs",
    towers=8,
    limits=None,
    utilization=1,
):
    """Use the same signed material rows for continuous and discrete planning."""
    from collections import defaultdict
    from fractions import Fraction as F
    from math import ceil, inf

    from fbg.planning.equipment import variants
    from fbg.planning.linear import Program

    rates = RAW_WEIGHTS | (prices or {})
    if not 0 < utilization <= 1:
        raise ValueError("utilization must be in (0, 1]")
    if any(v < 0 for v in rates.values()):
        raise ValueError("expected nonnegative prices")
    utilization = F(str(utilization))
    limits = limits or {}
    program = Program()
    runs, inputs, machines, primary = {}, {}, {}, {}
    groups = defaultdict(list)
    balances = defaultdict(dict)

    for k in model.raw:
        price = F(str(rates.get(k, 1)))
        cap = F(str(limits[k])) if k in limits else inf
        j = inputs[k] = program.variable(price if objective != "inputs" else 0, cap=cap)
        balances[k][j] = 1
        if objective == "inputs":
            primary[j] = price
    for recipe in sorted(model.columns):
        for v, net, speed, price in variants(
            plan, recipe, towers, objective, build_prices or {}, enumerate_all=automatic
        ):
            capacity = speed * utilization
            j = runs[v] = program.variable(1 / capacity if objective == "inputs" and not integer else 1e-6)
            groups[recipe].append(j)
            for item, qty in net.items():
                balances[item][j] = qty
            if integer:
                n = machines[v] = program.variable(1, discrete=True)
                program.rows.append(({j: 1, n: -capacity}, -inf, 0))
                if objective != "inputs":
                    primary[n] = F(str(price))
            elif objective != "inputs":
                primary[j] = F(str(price)) / capacity

    exports = {}
    if plan.byproducts:
        joint = {
            k
            for r in model.columns
            if len(plan.rules.recipes[r]["outputs"]) > 1
            for k in plan.rules.recipes[r]["outputs"]
        }
        for k in sorted(joint & balances.keys()):
            exports[k] = program.variable(1e-6)
            balances[k][exports[k]] = -1
    for item, terms in balances.items():
        target = plan.targets.get(item, 0)
        program.rows.append((terms, target, target))

    values, value, bound = program.minimize(groups.values(), primary)
    used = {v.recipe: v for v, k in runs.items() if values[k]}
    plan.buildings = plan.buildings | {r: v.building for r, v in used.items()}
    plan.productivity_modules = plan.productivity_modules | {r: v.prod for r, v in used.items()}
    plan.surplus.update({k: values[j] for k, j in exports.items() if values[j]})
    plan.install(
        {r: values[runs[used[r]]] for r in model.columns if r in used},
        {k: values[j] for k, j in inputs.items() if values[j]},
    )
    plan.check()
    counts = {}
    if integer:
        counts = {r: int(values[machines[v]]) for r, v in used.items()}
    elif automatic:
        counts = {r: ceil(q / plan.capacity(r, towers) / utilization) for r, q in plan.runs.items()}
    for r, n in counts.items():
        if plan.runs[r] > n * plan.capacity(r, towers) * utilization:
            raise ArithmeticError(f"inconsistent machine capacity for {r}")
    plan.engine = "HiGHS MILP" if integer else "HiGHS LP"
    return Choice(plan, float(value), float(bound), counts, plan.engine, len(runs))
