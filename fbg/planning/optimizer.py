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


def _exclusive_solution(obj, integers, upper, constraints, columns, groups):
    """Branch only when a relaxed assignment actually mixes incompatible setups.

    The physical generator uses one machine and module configuration per
    recipe. Excluding one of two nonzero rates covers every admissible
    solution without an arbitrary upper bound on factory size.
    """
    import numpy as np
    from scipy.optimize import Bounds, milp

    best = None
    seen = set()
    pending = [frozenset()]
    while pending:
        banned = pending.pop()
        if banned in seen:
            continue
        seen.add(banned)
        bounds = np.array(upper, dtype=float)
        for key in banned:
            bounds[columns[key]] = 0
        result = milp(
            obj,
            integrality=integers,
            bounds=Bounds(0, bounds),
            constraints=constraints,
            options={"mip_rel_gap": 0.0, "time_limit": 15},
        )
        if result.status == 2:
            continue
        if not result.success:
            raise ValueError(f"HiGHS material balance: {result.message}")
        if best is not None and result.fun >= best.fun - 1e-9:
            continue
        for group in groups:
            active = sorted(
                (k for k in group if result.x[columns[k]] > 1e-9), key=lambda k: result.x[columns[k]]
            )
            if len(active) > 1:
                pending.append(banned | {active[-1]})
                pending.append(banned | {active[0]})
                break
        else:
            best = result
    if best is None:
        raise ValueError(
            "no feasible material balance, check external inputs, limits and co-product outlets"
        )
    return best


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

    import numpy as np
    from scipy.optimize import LinearConstraint
    from scipy.sparse import coo_matrix

    from fbg.planning.balance import System, reconstruct
    from fbg.planning.equipment import variants

    rates = RAW_WEIGHTS | (prices or {})
    if not 0 < utilization <= 1:
        raise ValueError("utilization must be in (0, 1]")
    if any(v < 0 for v in rates.values()):
        raise ValueError("expected nonnegative prices")
    limits = limits or {}
    obj, integers, hi, rows = [], [], [], []
    runs, inputs, machines, columns = {}, {}, {}, {}
    groups = defaultdict(list)
    balances = defaultdict(dict)

    def var(c, discrete=False, cap=np.inf):
        obj.append(c)
        integers.append(int(discrete))
        hi.append(cap)
        return len(obj) - 1

    for k in model.raw:
        c = rates.get(k, 1)
        inputs[k] = var(c if objective == "inputs" else 1e-6 * c, cap=limits.get(k, np.inf))
        balances[k][inputs[k]] = 1
    for recipe in sorted(model.columns):
        for v, net, speed, price in variants(
            plan, recipe, towers, objective, build_prices or {}, enumerate_all=automatic
        ):
            columns[v] = net
            craft_price = 1e-9 if integer else 1e-5
            if automatic:
                craft_price = price / (float(speed) * utilization) + 1e-9
            runs[v] = var(craft_price)
            groups[recipe].append(v)
            for item, qty in net.items():
                balances[item][runs[v]] = float(qty)
            if integer:
                machines[v] = var(price, discrete=True)
                rows.append(({runs[v]: 1, machines[v]: -float(speed) * utilization}, -np.inf, 0))
    exports = {}
    if plan.byproducts:
        joint = {
            k
            for r in model.columns
            if len(plan.rules.recipes[r]["outputs"]) > 1
            for k in plan.rules.recipes[r]["outputs"]
        }
        for k in sorted(joint & balances.keys()):
            exports[k] = var(1e-8)
            balances[k][exports[k]] = -1
    for item, terms in balances.items():
        target = float(plan.targets.get(item, 0))
        rows.append((terms, target, target))
    entries = [(i, j, q) for i, (terms, _, _) in enumerate(rows) for j, q in terms.items() if q]
    i, j, coef = zip(*entries, strict=True)
    matrix = coo_matrix((coef, (i, j)), shape=(len(rows), len(obj))).tocsc()
    constraints = LinearConstraint(matrix, [v[1] for v in rows], [v[2] for v in rows])
    result = _exclusive_solution(
        obj, integers, hi, constraints, runs, [v for v in groups.values() if len(v) > 1]
    )
    values = result.x
    used = {v.recipe: v for v, k in runs.items() if values[k] > 1e-9}
    plan.buildings = plan.buildings | {r: v.building for r, v in used.items()}
    plan.productivity_modules = plan.productivity_modules | {r: v.prod for r, v in used.items()}
    selected = {r: columns[used[r]] for r in model.columns if r in used}
    exact = defaultdict(dict)
    for r, col in selected.items():
        for item, value in col.items():
            exact[item][r] = value
    positive = {r: values[runs[v]] for r, v in used.items()}
    purchased = {item: values[j] for item, j in inputs.items()}
    reconstruct(
        plan,
        System(selected, exact, model.raw),
        approximate=positive,
        inputs=purchased,
        limits=limits,
        exports=[k for k, j in exports.items() if values[j] > 1e-9],
    )
    for item, quantity in purchased.items():
        if abs(float(plan.inputs.get(item, 0)) - quantity) > 1e-5:
            raise ArithmeticError(f"inconsistent raw flow for {item}")
    counts = {r: round(values[machines[used[r]]]) for r in plan.runs} if integer else {}
    if automatic:
        from fractions import Fraction
        from math import ceil

        counts = {
            r: ceil(rate / plan.capacity(r, towers) / Fraction(str(utilization)))
            for r, rate in plan.runs.items()
        }
    for r, n in counts.items():
        if float(plan.runs[r]) > n * float(plan.capacity(r, towers)) * utilization + 1e-7:
            raise ArithmeticError(f"inconsistent machine capacity for {r}")
    plan.engine = "HiGHS MILP" if integer else "HiGHS LP"
    bound = getattr(result, "mip_dual_bound", None)
    return Choice(
        plan,
        float(result.fun),
        float(result.fun if bound is None else bound),
        counts,
        plan.engine,
        len(columns),
    )
