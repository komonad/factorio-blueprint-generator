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


def choose(
    targets,
    *,
    levels=None,
    raw=None,
    prices=None,
    objective="inputs",
    towers=8,
    forced=None,
    buildings=None,
    oil=None,
    limits=None,
    utilization=1,
    game="space-age",
    surface="nauvis",
):
    """Select production rates and integer equipment counts before physical layout."""
    from fbg.planning.balance import system

    plan = Plan(
        levels, forced or {}, buildings or {}, tuple(raw) if raw is not None else None, game, surface
    )
    plan.reset(targets)
    return optimize(
        plan,
        system(plan, fixed=False, oil=oil),
        integer=True,
        prices=prices,
        objective=objective,
        towers=towers,
        limits=limits,
        utilization=utilization,
    )


def optimize(
    plan, model, *, integer, prices=None, objective="inputs", towers=8, limits=None, utilization=1
):
    """Use the same net material columns for continuous and discrete planning."""
    import numpy as np
    from scipy.optimize import Bounds, LinearConstraint, milp

    from fbg.planning.balance import reconstruct

    rates = RAW_WEIGHTS | (prices or {})
    if not 0 < utilization <= 1:
        raise ValueError("utilization must be in (0, 1]")
    if any(v < 0 for v in rates.values()):
        raise ValueError("expected nonnegative prices")
    limits = limits or {}
    obj, integers, hi, rows = [], [], [], []
    runs, inputs, machines = {}, {}, {}

    def var(c, discrete=False, cap=np.inf):
        obj.append(c)
        integers.append(int(discrete))
        hi.append(cap)
        return len(obj) - 1

    for k in model.raw:
        c = rates.get(k, 1)
        inputs[k] = var(c if objective == "inputs" else 1e-6 * c, cap=limits.get(k, np.inf))
    for r in sorted(model.columns):
        runs[r] = var(1e-9 if integer else 1e-5)
        if not integer:
            continue
        machine = plan.building(r)
        spec = plan.rules.machines[machine]
        cap = float(plan.rules.crafts(r, towers, machine)) * utilization
        size = spec["size"]
        price = {
            "inputs": 1e-5,
            "area": size * (size + 7),
            "cost": 4 + spec["slots"],
            "arms": 1 + len(plan.rules.recipes[r]["inputs"]),
            "balanced": 1,
            "machines": 1,
        }[objective]
        machines[r] = var(price, discrete=True)
        rows.append(({runs[r]: 1, machines[r]: -cap}, -np.inf, 0))

    for item, terms in model.balances.items():
        coeffs = {runs[r]: float(v) for r, v in terms.items()}
        if item in inputs:
            coeffs[inputs[item]] = 1
        target = float(plan.targets.get(item, 0))
        rows.append((coeffs, target, target))
    matrix = np.zeros((len(rows), len(obj)))
    for i, (terms, _, _) in enumerate(rows):
        for j, coefficient in terms.items():
            matrix[i, j] = coefficient
    result = milp(
        obj,
        integrality=integers,
        bounds=Bounds(0, hi),
        constraints=LinearConstraint(matrix, [v[1] for v in rows], [v[2] for v in rows]),
        options={"mip_rel_gap": 0.0, "time_limit": 15},
    )
    if not result.success:
        raise ValueError(f"HiGHS material balance: {result.message}")
    values = result.x
    positive = {r: values[j] for r, j in runs.items() if values[j] > 1e-9}
    purchased = {item: values[j] for item, j in inputs.items()}
    reconstruct(plan, model, approximate=positive, inputs=purchased, limits=limits)
    for item, quantity in purchased.items():
        if abs(float(plan.inputs.get(item, 0)) - quantity) > 1e-5:
            raise ArithmeticError(f"inconsistent raw flow for {item}")
    counts = {r: round(values[machines[r]]) for r in plan.runs} if integer else {}
    for r, n in counts.items():
        if (
            float(plan.runs[r])
            > n * float(plan.rules.crafts(r, towers, plan.building(r))) * utilization + 1e-7
        ):
            raise ArithmeticError(f"inconsistent machine capacity for {r}")
    plan.engine = "HiGHS" if integer else "HiGHS LP"
    bound = getattr(result, "mip_dual_bound", None)
    return Choice(
        plan, float(result.fun), float(result.fun if bound is None else bound), counts, plan.engine
    )
