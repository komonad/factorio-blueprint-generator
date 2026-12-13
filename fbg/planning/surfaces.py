"""Compare independent, physically co-located production plans."""

from dataclasses import replace

from fbg.planning.equipment import Setup, setup_cost
from fbg.planning.recipes import load_rules
from fbg.reports.metrics import input_index
from fbg.synthesis.eligibility import limitations


def _score(job, plan, proof):
    materials = input_index(plan.inputs, job.input_prices)
    if "value" in proof:
        value = proof["value"]
    elif job.planning_objective == "inputs":
        value = materials
    else:
        value = sum(
            float(q / plan.capacity(r, plan.nominal_towers))
            * setup_cost(
                plan, Setup(r, plan.building(r), plan.modules(r)), job.planning_objective, job.build_prices
            )
            for r, q in plan.runs.items()
        )
    return value, materials


def select_surface(job):
    """Keep an entire job on one surface, including intermediate and fuel production."""
    options = {}
    feasible = []
    construction = job.constraints.get("construction") == "connected"
    for site in load_rules(job.game)["surfaces"]:
        try:
            plan, proof = replace(job, surface=site).plan()
        except ValueError as exc:
            options[site] = dict(error=str(exc))
            continue
        issues = list(limitations(plan, construction=construction))
        value, materials = _score(job, plan, proof)
        options[site] = dict(value=value, input_index=materials, layout_limitations=issues)
        feasible.append(((bool(issues), value, materials), plan, proof))
    if not feasible:
        reasons = " / ".join(f"{site}: {row['error']}" for site, row in options.items())
        raise ValueError(f"no single surface supports this production plan: {reasons}")
    # Equal scores preserve the game's surface order, including when all sites are planning-only.
    _, plan, proof = min(feasible, key=lambda solution: solution[0])
    return plan, proof | dict(surface_options=options)
