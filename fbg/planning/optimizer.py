"""Discrete recipe choices, continuous material balance and integer equipment counts."""

from __future__ import annotations

from collections import defaultdict
from dataclasses import dataclass

from fbg.planning.model import LEVELS, MACH, MACHINE, REC, Plan, crafts, yield_factor
from fbg.planning.recipes import RAW

# Unit prices are relative to one belt or one volume of fluid per second.
RAW_WEIGHTS = {
    "stone": 1,
    "coal": 1,
    "molten-iron": 0.1,
    "molten-copper": 0.1,
    "water": 0.001,
    "crude-oil": 0.1,
}
OIL_CYCLE = {"heavy-oil-cracking", "light-oil-cracking", "basic-oil-processing", "advanced-oil-processing"}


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
    raw=RAW,
    prices=None,
    objective="inputs",
    towers=8,
    forced=None,
    buildings=None,
    oil=None,
    limits=None,
    utilization=1,
):
    """Solve a restricted MILP. Hardware counts precede geometric packing and transport."""
    import numpy as np
    from scipy.optimize import Bounds, LinearConstraint, milp

    levels = LEVELS if levels is None else levels
    forced = forced or {}
    buildings = buildings or {}
    rates = RAW_WEIGHTS | (prices or {})
    if not 0 < utilization <= 1:
        raise ValueError("utilization")
    if any(v < 0 for v in rates.values()) or any(v <= 0 for v in targets.values()):
        raise ValueError("expected positive demands and nonnegative prices")
    if set(raw) & set(targets):
        raise ValueError("outputs require local production")
    supply = defaultdict(list)
    for r, v in REC.items():
        for k in v["outputs"]:
            if k in raw or (k in forced and forced[k] != r):
                continue
            if (oil == "crude" and r == "basic-oil-processing") or (
                oil == "water" and r == "heavy-oil-cracking"
            ):
                continue
            supply[k].append(r)
    selected = set()
    items = set()

    def expand(k):
        if k in items:
            return
        items.add(k)
        if k in raw:
            return
        if not supply[k]:
            raise ValueError(f"no available route to {k}")
        for r in supply[k]:
            selected.add(r)
            for x in REC[r]["inputs"]:
                expand(x)

    for k in targets:
        expand(k)
    for r in selected:
        items.update(REC[r]["outputs"])
    obj, integers, variables, hi = [], [], {}, []
    constraints = []

    def var(key, c=0, integer=0, cap=np.inf):
        variables[key] = len(obj)
        obj.append(c)
        integers.append(integer)
        hi.append(cap)
        return len(obj) - 1

    def constraint(m, lo=-np.inf, up=np.inf):
        constraints.append((m, lo, up))

    balances = {i: {} for i in items}
    used_raw = sorted(set(raw) & items)
    for k in used_raw:
        c = rates.get(k, 1)
        index = var(
            ("input", k), c if objective == "inputs" else 1e-6 * c, cap=(limits or {}).get(k, np.inf)
        )
        balances[k][index] = 1
    choices = defaultdict(dict)
    for r in sorted(selected):
        m = buildings.get(r, MACHINE[r])
        size = MACH[m]["size"]
        cap = float(crafts(r, towers, m)) * utilization
        n = var(
            ("machines", r),
            {
                "inputs": 1e-5,
                "area": size * (size + 7),
                "cost": 4 + MACH[m]["slots"],
                "arms": 1 + len(REC[r]["inputs"]),
                "balanced": 1,
                "machines": 1,
            }[objective],
            1,
        )
        x = var(("runs", r), 1e-9)
        constraint({x: 1, n: -cap}, up=0)
        for k, rate in REC[r]["inputs"].items():
            balances[k][x] = -rate
        for k, rate in REC[r]["outputs"].items():
            balances[k][x] = float(rate * yield_factor(r, levels, m))
            if r not in OIL_CYCLE and len(supply[k]) > 1:
                gate = var(("use", r), 0, 1, 1)
                choices[k][gate] = 1
                constraint({n: 1, gate: -max(1000, 100 * sum(targets.values()))}, up=0)
    for c in choices.values():
        constraint(c, up=1)
    for k in sorted(items):
        constraint(balances[k], targets.get(k, 0), targets.get(k, 0))
    matrix = np.zeros((len(constraints), len(obj)))
    for i, (terms, _, _) in enumerate(constraints):
        for j, v in terms.items():
            matrix[i, j] = v
    result = milp(
        obj,
        integrality=integers,
        bounds=Bounds(0, hi),
        constraints=LinearConstraint(matrix, [v[1] for v in constraints], [v[2] for v in constraints]),
        options={"mip_rel_gap": 0.0, "time_limit": 15},
    )
    if not result.success:
        raise ValueError(f"HiGHS: {result.message}")
    x = result.x
    picks = {}
    counts = {}
    for r in sorted(selected):
        if x[variables["runs", r]] > 1e-8:
            if r not in OIL_CYCLE:
                picks[next(iter(REC[r]["outputs"]))] = r
            counts[r] = round(x[variables["machines", r]])
    p = Plan(levels, picks, buildings, tuple(raw))
    from fractions import Fraction

    p.targets = {k: Fraction(str(v)) for k, v in targets.items()}
    for item, rate in p.targets.items():
        p.require(item, rate)
    # An interior crude/water solution is possible when prices, equipment or input caps are binding.
    if "heavy-oil" in p.inputs and "heavy-oil" not in raw:
        p.inputs.pop("heavy-oil")
    if "petroleum-gas" in p.inputs and "petroleum-gas" not in raw:
        p.inputs.pop("petroleum-gas")
    if counts.keys() & OIL_CYCLE:
        a = x[variables["runs", "advanced-oil-processing"]] if "advanced-oil-processing" in counts else 0
        modes = [
            Plan(levels, picks, buildings, tuple(raw)).solve(targets, mode) for mode in ("crude", "water")
        ]
        amax, amin = [v.runs.get("advanced-oil-processing", 0) for v in modes]
        fraction = (
            Fraction(1)
            if amax == amin
            else min(
                Fraction(1),
                max(Fraction(0), ((Fraction(float(a)) - amin) / (amax - amin)).limit_denominator(10**8)),
            )
        )
        if abs(a - float(amax)) < 1e-7:
            fraction = Fraction(1)
        elif abs(a - float(amin)) < 1e-7:
            fraction = Fraction(0)
        p.runs.clear()
        p.inputs.clear()
        for w, mode in zip((fraction, 1 - fraction), modes):
            if w:
                for k, v in mode.runs.items():
                    p.runs[k] += w * v
                for k, v in mode.inputs.items():
                    p.inputs[k] += w * v
    p.check()
    for k in used_raw:
        if abs(float(p.inputs.get(k, 0)) - x[variables["input", k]]) > 1e-5:
            raise ArithmeticError(f"inconsistent raw flow for {k}")
    return Choice(p, float(result.fun), float(result.mip_dual_bound), counts, "HiGHS")
