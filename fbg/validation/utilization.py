"""Reconcile each crafting counter with the game's production totals."""

import csv
from collections import Counter

from fbg.planning.model import FLUIDS, REC, crafts, yield_factor


def utilization(m, levels, seconds):
    # products_finished includes bonus production. Recipe research is additional
    # to the machine's own productivity_bonus in the runtime interface.
    if m.get("set_recipe"):
        tally = m.get("completions", {})
        if not tally or sum(tally.values()) != m["crafts"]:
            return None
    elif m.get("recipe") in REC:
        tally = {m["recipe"]: m["crafts"]}
    else:
        return None
    load = 0.0
    for k, n in tally.items():
        factor = float(yield_factor(k, levels, m["name"], prod_slots=m.get("productivity_modules")))
        rate = (
            float(
                crafts(
                    k,
                    m["beacons"],
                    m["name"],
                    m.get("speed_modules"),
                    prod_slots=m.get("productivity_modules"),
                )
            )
            if m.get("set_recipe")
            else m["speed"] / float(REC[k]["time"])
        )
        if not rate:
            return None
        load += n / (factor * rate * seconds)
    return load


def unreported(machines, item, *, consumed=False, lifetime=False):
    """Completed transfers excluded from the game's item and fluid statistics."""
    field = "input_ignored_by_stats" if consumed else "ignored_by_stats"
    total = 0
    for m in machines:
        rec = REC.get(m.get("recipe"), {})
        hidden = rec.get(field, {}).get(item, 0)
        if not hidden:
            continue
        finished = m["lifetime" if lifetime else "crafts"]
        ordinary = (
            m.get("ordinary_lifetime" if lifetime else "ordinary_crafts") if rec["prod"] else finished
        )
        if m.get("set_recipe") or type(ordinary) is not int or not 0 <= ordinary <= finished:
            raise ValueError(f"ordinary craft counts needed for {m['recipe']} / {item}")
        total += hidden * ordinary
    return total


def flow_adjustments(case):
    """Amounts omitted from production statistics, keyed by material and counter."""
    adjustments = {}
    machines = case["machines"]
    for consumed, key, field in (
        (False, "ignored_by_stats", "produced"),
        (True, "input_ignored_by_stats", "used"),
    ):
        items = {k for m in machines for k in REC.get(m.get("recipe"), {}).get(key, {})}
        for item in sorted(items & case["flows"].keys()):
            adjustments.setdefault(item, {})[field] = unreported(machines, item, consumed=consumed)
    return adjustments


def physical_flows(case):
    """Include returned catalysts and packaging in the sampled material balance."""
    flows = {k: flow.copy() for k, flow in case["flows"].items()}
    for item, amounts in flow_adjustments(case).items():
        for key, amount in amounts.items():
            flows[item][key] += amount
    return flows


def record_hidden_outputs(case):
    corrections = case["flow_adjustments"] = flow_adjustments(case)
    for out in case["outputs"]:
        item = out["name"]
        if item not in FLUIDS and (extra := corrections.get(item, {}).get("produced")):
            out["produced"] = out.setdefault("reported", out["produced"]) + extra


def reconcile(case, levels, seconds):
    if "flow_adjustments" in case and case["flow_adjustments"] != flow_adjustments(case):
        raise ValueError("production adjustments disagree with completed crafts")
    totals = Counter()
    liquids = {o["name"] for o in case.get("outputs", ())} & FLUIDS
    delivered = Counter()
    for m in case["machines"]:
        m["utilization"] = utilization(m, levels, seconds)
        if m["utilization"] is None:
            continue
        tally = m["completions"] if m.get("set_recipe") else {m["recipe"]: m["crafts"]}
        for recipe, n in tally.items():
            for name, q in REC[recipe]["outputs"].items():
                invisible = REC[recipe].get("ignored_by_stats", {}).get(name, 0)
                totals[name] += n * (q - invisible)
                if name in liquids:
                    exempt = REC[recipe].get("ignored_by_productivity", {}).get(name, 0)
                    base = m.get("ordinary_crafts") if exempt else n
                    if type(base) is not int or not 0 <= base <= n:
                        raise ValueError(f"missing ordinary crafting count for {recipe}")
                    delivered[name] += n * q - (n - base) * exempt
    for out in case.get("outputs", ()):
        name = out["name"]
        if name in liquids:
            flow = case["flows"][name]
            if (
                flow["used"]
                or flow["produced"] != out.get("reported")
                or delivered[name] != out["produced"]
            ):
                raise ValueError(f"fluid counters disagree with outlet for {name}")
        elif "reported" in out:
            raw = case["flows"][name]["produced"]
            if out["reported"] != raw or out["produced"] != raw + unreported(case["machines"], name):
                raise ValueError(f"item counters disagree with outlet for {name}")
    return {
        name: float(q - case["flows"][name]["produced"])
        for name, q in totals.items()
        if name in case["flows"] and q != case["flows"][name]["produced"]
    }


def supply_mix(case, plan, seconds):
    """Compare production counters with the assigned shares of mixed solid supplies."""
    rows = {}
    for item, providers in plan.providers.items():
        if not plan.mixed_solid(item):
            continue
        by_recipe = rows[item] = {}
        if item in plan.inputs:
            ports = [t for t in case.get("inputs", ()) if t.get("kind") == "item" and t.get("a") == item]
            if ports and all("lanes" in t for t in ports):
                count = sum(sum(port["lanes"]) for port in ports)
                target = plan.inputs[item]
                by_recipe["external"] = dict(
                    planned_s=float(target),
                    observed_s=float(count / seconds),
                    difference_items=float(count - seconds * target),
                )
        for r in providers:
            workers = [m for m in case["machines"] if m.get("recipe") == r]
            # Mixed recipe rows have dedicated machines. products_finished includes bonus crafts.
            count = sum(m["crafts"] for m in workers) * REC[r]["outputs"][item]
            target = plan.runs[r] * plan.output(r, item)
            delta = count - seconds * target
            by_recipe[r] = dict(
                planned_s=float(target),
                observed_s=float(count / seconds),
                difference_items=float(delta),
            )
    return rows


def fuel_usage(case, seconds):
    """Sum fractional burner consumption independently of belt and fuel inventory changes."""
    result = Counter()
    for machine in case["machines"]:
        if fuel := machine.get("fuel"):
            result[fuel] += machine["fuel_used"] / seconds
    if heat := case.get("heating"):
        result[heat["fuel"]] += (heat["fuel_used"] + heat["feeder_fuel"]) / seconds
    return dict(result)


def table(path, case, levels, seconds):
    with path.open("w", encoding="utf-8-sig", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(
            [
                "x",
                "y",
                "machine",
                "recipe",
                "beacons",
                "load_pct",
                "working_pct",
                "blocked_pct",
                "input_short_pct",
                "finished_s",
                "recipe_changes",
                "fuel",
                "fuel_used_s",
            ]
        )
        for m in case["machines"]:

            def pct(value):
                return "" if value is None else round(value * 100, 3)

            def duration(*states):
                if not m.get("states"):
                    return None
                return sum(m["states"].get(k, 0) for k in states) / (seconds * 60)

            k = " / ".join(sorted(m.get("run_ticks", {}))) or m.get("recipe", "")
            writer.writerow(
                [
                    m["position"]["x"],
                    m["position"]["y"],
                    m["name"],
                    k,
                    m["beacons"],
                    pct(utilization(m, levels, seconds)),
                    pct(m.get("busy_fraction")),
                    pct(duration("full_output")),
                    pct(duration("item_ingredient_shortage", "fluid_ingredient_shortage")),
                    round(m["crafts"] / seconds, 5),
                    m.get("changes", ""),
                    m.get("fuel", ""),
                    round(m["fuel_used"] / seconds, 6) if m.get("fuel") else "",
                ]
            )
