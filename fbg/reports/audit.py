"""Reconstruct measured candidates from exchange strings before comparing them."""

import json
from collections import Counter
from hashlib import sha256
from math import isclose, log
from pathlib import Path

from fbg.board import FLUID, LOAD, Board, E, N, belt_tier, decode, move, opposite, segment, tiles
from fbg.config import Job
from fbg.planning.model import RULES, pareto
from fbg.reports.metrics import axes, observed, physical, select
from fbg.routing.interface import check_banks, check_edge
from fbg.validation.utilization import reconcile


def restore(text):
    doc = decode(text)["blueprint"]
    b = Board()
    b.entities = doc["entities"]
    b.wires = doc.get("wires", [])
    terminals = set()
    for e in b.entities:
        for pt in tiles(e):
            if pt in b.occ:
                raise ValueError(f"overlapping entities at {pt}")
            b.occ[pt] = e
        if e["name"] == LOAD and e.get("type") == "input":
            b.sinks[pt] = None
        if e["name"].endswith("underground-belt") or e["name"] == "pipe-to-ground":
            terminals.add(pt)

    # The open end of a pipe-to-ground faces away from its underground connection.
    while terminals:
        p = terminals.pop()
        e = b.occ[p]
        pipe = e["name"] == "pipe-to-ground"
        tier = "pipe" if pipe else belt_tier(e["name"])
        d = e.get("direction", N)
        reach = 10 if pipe else RULES["belts"][tier]["reach"]
        back = pipe or e["type"] == "output"
        step = opposite(d) if back else d
        for length in range(1, reach + 1):
            q = move(p, step, length)
            z = b.occ.get(q)
            if not z or z["name"] != e["name"]:
                continue
            if pipe:
                match = z.get("direction", N) == step
            else:
                match = z.get("direction", N) == d and z["type"] != e["type"]
            if match:
                if q not in terminals:
                    raise ValueError(f"multiple underground partners for {q}")
                terminals.remove(q)
                break
        else:
            raise ValueError(f"no underground partner for {p}")
        a, z = (q, p) if back and not pipe else (p, q)
        direction = step if pipe else d
        for pos, _ in segment(a, move(z, direction)):
            key = (*pos, direction % 8, tier)
            if key in b.jumps:
                raise ValueError(f"overlapping underground runs at {pos}")
            b.jumps[key] = (a, z)
    return b


def check_output(out, warmup, seconds, strict):
    series = out["series"][warmup:]
    target = out["target"]
    total = sum(series)
    if len(series) != seconds or total != out["total"] or sum(out["lanes"]) != total:
        raise ValueError("inconsistent output counters")
    if not isclose(total / seconds, out["rate"]) or total < target * seconds - 1e-8:
        raise ValueError("output below target")
    from fbg.validation.throughput import passed

    if not out["passed"] or not passed(series, out["lanes"], target, strict, item=out.get("name")):
        raise ValueError("output failed its sampling criterion")


def audited(folder):
    p = Path(folder)

    def read(name):
        return json.loads((p / name).read_text(encoding="utf-8"))

    report = read("validation.json")
    (case,) = report["cases"]
    job = Job.read(p / "replay.json" if (p / "replay.json").exists() else p / "request.json")
    plan, _ = job.plan()
    text = (p / "blueprint.txt").read_text(encoding="utf-8").strip()
    checksum = sha256(text.encode()).hexdigest()
    if case["blueprint_sha256"] != checksum:
        raise ValueError("exchange string differs from validation")
    if not case["passed"] or case["errors"] or case["counter_residual"]:
        raise ValueError("failed simulation")
    seconds = report["seconds"]
    if (
        case.get("surface", "nauvis") != job.surface
        or case.get("properties", plan.rules.properties) != plan.rules.properties
    ):
        raise ValueError("validated surface differs from request")
    if job.levels != report["levels"] or job.strict != report.get("strict", False):
        raise ValueError("research or sampling policy mismatch")
    if seconds <= 0 or not report["warmup"] or reconcile(case, job.levels, seconds):
        raise ValueError("production counter mismatch")
    demand = Counter()
    for out in case["outputs"]:
        check_output(out, report["warmup"], seconds, job.strict)
        demand[out["name"]] += out["target"]
    if demand.keys() != plan.targets.keys() or any(
        not isclose(v, float(plan.targets[k])) for k, v in demand.items()
    ):
        raise ValueError("plan and simulated targets differ")
    if job.copies > 1:
        from fbg.validation.replicas import verify
        from fbg.validation.simulation import spec

        specimen = spec(
            p.name, text, [(t["name"], t["target"]) for t in case["outputs"]], surface=job.surface
        )
        verify(job, report.get("replicas"), specimen, checksum)
    b = restore(text)
    from fbg.board import check_quality
    from fbg.placement.poles import Grid

    check_quality(b.entities, case, grid=Grid.parse(job.power))
    left = check_edge(b.entities)
    right = b.bounds()[2] - 1
    for e in b.entities:
        if e["name"] not in (LOAD, FLUID):
            continue
        output = e["name"] == LOAD and e.get("type") == "input"
        if next(tiles(e))[0] != (right if output else left):
            raise ValueError(f"interface away from the perimeter at {e['position']}")
        if e["name"] == LOAD and e.get("direction", N) != E:
            raise ValueError("loader facing away from flow")
    banks = check_banks(case["inputs"])
    if len(case["outputs"]) != len(b.sinks):
        raise ValueError("wrong number of sinks")
    guards = case.get("buffer_checks", [])
    switches = sum(bool(m.get("set_recipe")) for m in case["machines"])
    if len(guards) != len(case.get("buffer_assignments", [])) or any(
        g["shortage_ticks"] or g["ticks"] != 60 * seconds for g in guards
    ):
        raise ValueError("missing or starved buffer")
    if switches and not guards:
        raise ValueError("unguarded recipe switching")
    metrics = physical(b, plan, job.build_prices, job.input_prices)
    if metrics["empty_underground"]:
        raise ValueError("unobstructed underground belt in final geometry")
    from fbg.placement.grid import verify_power

    power = Grid.parse(job.power)
    verify_power(b, power, rectangular=power.aligned)
    if {k: v["count"] for k, v in banks.items()} != metrics["inlets"]:
        raise ValueError("loader counts differ from measurement")
    from fbg.objectives import enforce

    enforce(job.constraints, metrics, plan)
    frame = metrics["frame"]
    if (
        case["revived"] != frame["entities"]
        or case["arms"] != metrics["arms"]
        or case["direct"] != metrics["direct"]
        or case["underground_pairs"] != metrics["underground_pairs"]
        or len(case["machines"]) != metrics["machines"]
        or case["counts"] != frame["counts"]
    ):
        raise ValueError("entity inventory differs from simulation")
    if report.get("arm_activity") and (
        len(case["hands"]) != case["arms"]
        or any(
            h["moved"] != sum(h["items"].values()) or not isclose(h["rate"], h["moved"] / seconds)
            for h in case["hands"]
        )
    ):
        raise ValueError("arm counter mismatch")
    if metrics["roboports"]:
        expected = dict(ports=metrics["roboports"], tiles=frame["area"], missing=0)
        if case.get("construction") != expected:
            raise ValueError("unverified construction coverage")
    observed_metrics = observed(case, seconds, plan, job.input_prices)
    for k in ("coverage_per_beacon", "towers_per_machine", "across_rows", "across_columns"):
        if k in observed_metrics and not isclose(metrics[k], observed_metrics[k]):
            raise ValueError(f"beacon coverage mismatch for {k}")
    metrics.update(observed_metrics)
    detail = read("manifest.json")
    metrics["buffered_hands"] = sum(len(c["buffers"]) for c in detail["cells"])
    record = detail["candidate"]
    if job.copies > 1 and "benchmark" in report["replicas"]:
        from fbg.validation.replicas import measured

        timing = measured(report["replicas"], checksum)
        for key in ("tick_us", "gross_per_copy_us"):
            if not isclose(timing[key], record["metrics"].get(key, -1)):
                raise ValueError(f"incorrect reported {key}")
    if record["status"] != "verified" or not record["metrics"]["passed"]:
        raise ValueError("missing verification")
    recorded = metrics
    if "frame" not in record["metrics"]:
        recorded = metrics | physical(b, plan, job.build_prices, job.input_prices, include_interfaces=True)
    for k, v in recorded.items():
        if k in record["metrics"] and isinstance(v, (float, int)) and not isclose(v, record["metrics"][k]):
            raise ValueError(f"incorrect reported {k}: {record['metrics'][k]} vs {v}")
    metrics.update(
        switches=switches,
        contacts=sum(m["beacons"] for m in case["machines"]),
        shared=sum(n for k, n in metrics.get("tower_usage", {}).items() if int(k) >= 2),
    )
    environment = dict(
        game=job.game,
        surface=job.surface,
        levels=job.levels,
        targets_s=dict(demand),
        external=sorted(job.raw),
        build_prices=job.build_prices,
        input_prices=job.input_prices,
        strict=job.strict,
        version=report["version"],
        dependencies=report["dependencies"],
    )
    groups = {}
    machines = case["machines"]
    for machine in machines:
        recipe = (
            " / ".join(sorted(machine.get("run_ticks", {})))
            if machine.get("set_recipe")
            else machine.get("recipe")
        )
        key = recipe or machine["name"]
        bucket = groups.setdefault(key, dict(machines=0, contacts=0, profiles=[]))
        bucket["machines"] += 1
        bucket["contacts"] += machine["beacons"]
        if machine.get("utilization") is not None:
            bucket["profiles"].append(machine["utilization"])
    for group in groups.values():
        loads = group.pop("profiles")
        if loads:
            group.update(
                minimum_load=min(loads), mean_load=sum(loads) / len(loads), maximum_load=max(loads)
            )
    metrics["machine_usage"] = dict(sorted(Counter(m["beacons"] for m in machines).items()))
    return dict(
        name=p.name,
        sha256=checksum,
        metrics=metrics,
        seconds=seconds,
        warmup=report["warmup"],
        environment=environment,
        groups=groups,
        inputs_s={k: float(v) for k, v in plan.inputs.items()},
        buildings=Counter(m["name"] for m in machines),
    )


def beacon_delta(before, after):
    """Decompose T = machines × contacts per machine / contacts per tower by log mean."""
    a, b = before["beacons"], after["beacons"]
    if not min(a, b, before["contacts"], after["contacts"]):
        return None
    scale = (b - a) / log(b / a) if a != b else a
    effects = {}
    for key, sign in (("machines", 1), ("towers_per_machine", 1), ("coverage_per_beacon", -1)):
        effects[key] = sign * scale * log(after[key] / before[key])
    if not isclose(sum(effects.values()), b - a, abs_tol=1e-7):
        raise ValueError("inconsistent coverage statistics")
    return effects


def outlet_minima(runs):
    """The lowest single outlet-second in any copy or repetition."""
    values = {}
    for r in runs:
        for key, rate in r["validation"]["minimum"].items():
            values[key] = min(values.get(key, rate), rate)
    return values


def rank(
    folders, objective="balanced", slack=0.05, timing=None, reference=None, *, policy=None, repetitions=None
):
    if not 0 <= slack <= 1:
        raise ValueError("area slack must lie in [0,1]")
    if not folders:
        raise ValueError("at least one candidate required")
    environment = None
    if reference and reference.get("bill"):
        from fbg.reports.metrics import construction_cost

        reference = dict(reference, metrics=dict(reference["metrics"]))
    measurements = None
    if timing and "array" in timing:
        from fbg.benchmarks.array import summarize

        measurements = summarize(timing)
        if measurements != timing["summary"]:
            raise ValueError("array summary differs from the timing windows")
    trials = None
    if repetitions:
        if not measurements:
            raise ValueError("repetitions require matched array measurements")
        from fbg.benchmarks.repeat import matched, one

        trials = matched(repetitions, timing)
    candidates = []
    seen = set()
    for path in folders:
        try:
            row = audited(path)
        except (KeyError, ValueError) as ex:
            raise ValueError(f"{path}: {ex}") from ex
        if row["name"] in seen:
            raise ValueError(f"duplicate candidate name {row['name']}")
        seen.add(row["name"])
        context = row.pop("environment")
        if candidates and context != environment:
            raise ValueError(
                "different demands, external materials, prices, research, validation policy or mods"
            )
        environment = context
        if timing:
            name = row["name"]
            if timing.get("surface", "nauvis") != context["surface"]:
                raise ValueError(f"timing surface differs for {name}")
            if timing["blueprints"].get(name) != row["sha256"] or timing["levels"] != context["levels"]:
                raise ValueError(f"missing matched timings for {name}")
            if measurements:
                runs = [r for r in timing["runs"] if r["name"] == name]
                targets = Counter()
                for k, rate in timing["targets"]:
                    targets[k] += rate
                if (
                    dict(targets) != context["targets_s"]
                    or context["dependencies"] != timing["dependencies"]
                    or any(r["version"] != context["version"] for r in runs)
                ):
                    raise ValueError(f"array environment differs for {name}")
                result = measurements[name]
                row["array"] = dict(
                    result,
                    minimum=outlet_minima(runs),
                    windows=[w["wholeUpdate"]["mean_us"] for r in runs for w in r["windows"]],
                    deficits=[v for r in runs for v in r["validation"]["defects"]],
                )
                if result["passed"]:
                    row["metrics"].update({k: v for k, v in result.items() if k.endswith("_us")})
                    if trials:
                        trial = one(trials, name, timing["array"]["cols"] * timing["array"]["rows"])
                        row["trial"] = trial
                        row["metrics"].update(
                            {k: v for k, v in trial.items() if k.endswith("_us") and k != "means_us"}
                        )
                        row["metrics"].pop("net_per_copy_us", None)
            else:
                row["metrics"]["tick_us"] = timing["summary"][name]["tick_us"]
        if reference:
            if reference.get("bill"):
                reference["metrics"].update(construction_cost(reference["bill"], context["build_prices"]))
            row["beacon_delta"] = beacon_delta(reference["metrics"], row["metrics"])
        candidates.append(row)

    def vector(row):
        m = row["metrics"]
        return axes(m)

    eligible = [r for r in candidates if r.get("array", {}).get("passed", True)]
    if not eligible:
        raise ValueError("no candidate qualified for ranking")
    candidates = eligible
    if reference and reference.get("timing") and measurements:
        from fbg.benchmarks.array import summarize

        run = reference["timing"]
        scope = reference["test_boundary"]
        for key in ("array", "targets", "levels", "warmup", "dependencies", "profile"):
            if run[key] != timing[key]:
                raise ValueError(f"incompatible reference measurement {key}")
        if run["blueprints"].get("reference") != scope["sha256"] or any(
            r["version"] != environment["version"] for r in run["runs"]
        ):
            raise ValueError("reference measurement identity mismatch")
        data = summarize(run)
        if data != run["summary"]:
            raise ValueError("reference summary differs from its timing windows")
        result = dict(data["reference"])
        windows = [w["wholeUpdate"]["mean_us"] for r in run["runs"] for w in r["windows"]]
        defects = [v for r in run["runs"] for v in r["validation"]["defects"]]
        result.update(windows=windows, deficits=defects, minimum=outlet_minima(run["runs"]))
        if "empty" in measurements:
            count = timing["array"]["rows"] * timing["array"]["cols"]
            result["net_per_copy_us"] = (result["tick_us"] - measurements["empty"]["tick_us"]) / count
        if reference.get("continuous"):
            from fbg.benchmarks.continuous import verify_window

            proof = reference["continuous"]
            if proof["blueprint_sha256"] != scope["sha256"] or proof["version"] != environment["version"]:
                raise ValueError("reference continuous identity mismatch")
            for window in proof["windows"].values():
                verify_window(
                    window,
                    timing["array"],
                    timing["targets"],
                    window["start"],
                    window["stop"] - window["start"],
                )
            quality = max(proof["windows"].values(), key=lambda q: q["samples"])
            result.update(
                continuous=quality,
                passed=result["passed"] and all(q["passed"] for q in proof["windows"].values()),
            )
        reference = dict(reference, array=result)
        reference["metrics"].update({k: v for k, v in result.items() if k.endswith("_us")})
    elif reference and not measurements:
        reference = {k: v for k, v in reference.items() if k != "array"}
    frontier = pareto(eligible, vector)
    selection = None
    if policy:
        from fbg import objectives as goals

        plan, _ = policy.plan()
        if (
            policy.game != environment["game"]
            or policy.surface != environment["surface"]
            or policy.levels != environment["levels"]
            or dict(plan.targets) != environment["targets_s"]
            or policy.build_prices != environment["build_prices"]
            or policy.input_prices != environment["input_prices"]
        ):
            raise ValueError("selection plan and measured conditions differ")
        if "tick_us" in dict(goals.priorities(policy.optimize)):
            if not measurements or timing["array"]["cols"] * timing["array"]["rows"] != policy.copies:
                raise ValueError("selection requires a matching array size")
        allowed = []
        constraints = policy.constraints.copy()
        for key, value in (
            ("max_interface_width", policy.max_interface),
            ("max_depth", policy.max_depth),
            ("max_entities", policy.max_entities),
            ("max_arms", policy.max_arms),
            ("max_cost", policy.max_cost),
        ):
            if value is not None:
                constraints[key] = min(constraints.get(key, value), value)
        for row in eligible:
            try:
                goals.enforce(constraints, row["metrics"], plan)
            except ValueError:
                continue
            allowed.append(row)
        if not allowed:
            raise ValueError("no candidate meets the selection constraints")
        if policy.optimize:
            winner, trace = goals.choose(allowed, policy.optimize, evidence=trials)
        else:
            winner, trace = select(allowed, policy.objective, policy.area_slack), []
        objective, slack = policy.objective, policy.area_slack
        selection = dict(constraints=constraints, eligible=[r["name"] for r in allowed], steps=trace)
    elif objective == "time":
        if not timing:
            raise ValueError("time ranking requires --timing")
        from fbg import objectives as goals

        winner, trace = goals.choose(eligible, ["tick_us", "area", "interface_width"], evidence=trials)
        selection = dict(constraints={}, eligible=[r["name"] for r in eligible], steps=trace)
    else:
        winner = select(frontier, objective, slack)
    summary = (
        "frame",
        "depth",
        "interface_width",
        "area",
        "used_fraction",
        "entities",
        "machines",
        "arms",
        "direct",
        "beacons",
        "contacts",
        "coverage_per_beacon",
        "towers_per_machine",
        "shared",
        "across_rows",
        "roboports",
        "construction_missing",
        "perimeter_missing",
        "robot_networks",
        "logistics_missing",
        "surface_belts",
        "underground_ends",
        "splitters",
        "belt_entities",
        "pipe_entities",
        "surface_pipes",
        "pipe_ends",
        "largest_void",
        "vacant",
        "parallel_columns",
        "underground_pairs",
        "hand_tunnels",
        "belt_tiles",
        "pipe_tiles",
        "routing_tiles",
        "cost_index",
        "cost_breakdown",
        "input_index",
        "ports",
        "inlets",
        "input_belts",
        "poles",
        "buffered_hands",
        "switches",
        "lane_usage",
        "surface_usage",
        "hand_activity",
        "tick_us",
        "aspect_ratio",
        "beacon_joins",
        "beacon_touching",
        "beacon_stagger",
        "turns",
        "belt_turns",
        "pipe_turns",
        "short_belts",
        "short_pipes",
        "empty_underground",
        "open_area",
        "inlet_open_area",
        "inlet_fill",
        "inlet_core",
        "switches_in_network",
        "switch_distances",
        "pole_axes",
        "pole_columns",
        "pole_rows",
        "aligned_grid",
        "diagonal_wires",
        "straight_wires",
        "straight_fraction",
        "minimum_us",
        "maximum_us",
        "net_per_copy_us",
        "gross_per_copy_us",
        "p95_us",
        "entity_us",
        "transport_us",
        "observed_inputs_s",
        "machine_usage",
        "tower_usage",
    )
    for row in candidates:
        row["metrics"] = {k: row["metrics"][k] for k in summary if k in row["metrics"]}
    array = None
    if measurements:
        array = dict(
            timing["array"],
            warmup=timing["warmup"],
            baseline_us=measurements.get("empty", {}).get("tick_us"),
            profile=timing["profile"],
            repeats=len({r["block"] for r in timing["runs"]}),
        )
    return dict(
        objective=objective,
        area_slack=slack,
        selection=selection,
        selected=winner["name"],
        environment=environment,
        reference=reference,
        array=array,
        repetitions=trials,
        frontier=[r["name"] for r in frontier],
        candidates=candidates,
    )
