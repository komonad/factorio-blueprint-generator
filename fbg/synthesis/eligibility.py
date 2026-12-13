"""Conditions of the belt-and-pipe layout model after steady-state planning."""

from __future__ import annotations

from graphlib import CycleError, TopologicalSorter


def limitations(plan, *, construction=False):
    if plan.game != "space-age":
        yield "physical layouts use Space Age machinery, legendary modules and stacked turbo belts"
    if plan.surface in plan.rules.data["heating"]:
        yield f"{plan.surface} requires a heat network"
    if construction and not plan.rules.allows("roboport"):
        yield f"roboports cannot be built on {plan.surface}"
    fluids = plan.rules.fluids
    if liquids := plan.targets.keys() & fluids:
        yield f"fluid output ports needed for {', '.join(sorted(liquids))}"
    if blocked := plan.startup():
        yield f"startup inventory needed for the first craft: {blocked}"
    for item, providers in plan.providers.items():
        if len(providers) > 1 and item not in fluids:
            yield f"multiple solid producers for {item}: {', '.join(providers)}"
    dependencies = TopologicalSorter()
    for r in plan.runs:
        rec = plan.rules.recipes[r]
        incoming = rec["inputs"].keys()
        outgoing = rec["outputs"].keys()
        if not plan.rules.machines[plan.building(r)]["beacons"]:
            yield f"{plan.building(r)} cannot receive beacon effects"
        if len(outgoing) > 1 and (incoming - fluids or outgoing - fluids):
            yield f"joint outputs with solid ports require a dedicated cell for {r}"
        for item in outgoing - fluids:
            dependencies.add(item, *(incoming - fluids))
    try:
        dependencies.prepare()
    except CycleError as error:
        yield "solid return path needed for " + " -> ".join(error.args[1])


def require_layout(plan, *, construction=False):
    reasons = list(limitations(plan, construction=construction))
    if reasons:
        raise ValueError(
            "material balance is feasible but layout requires additional support: " + " / ".join(reasons)
        )
