"""Generate, commission and compare exchange strings under identical external constraints."""

from __future__ import annotations

import shutil
from dataclasses import asdict, replace
from math import ceil
from pathlib import Path

from fbg import objectives as goals
from fbg.board import encode
from fbg.config import Job
from fbg.placement.floorplan import Floor
from fbg.placement.poles import Grid
from fbg.planning.model import pareto
from fbg.planning.recipes import PACKS
from fbg.reports.metrics import axes, observed, physical, select
from fbg.reports.render import draw, viewer
from fbg.runtime import write_json
from fbg.solver.allocation import Allocation, allocate
from fbg.solver.discharge import alternatives, drop_straight, misses
from fbg.synthesis.cells import Settings
from fbg.validation.simulation import spec, test


class NoLayoutError(RuntimeError):
    """The search budget ended without a layout meeting all required checks."""


def settings(job, i, plan=None):
    """Sample graph decomposition, clearance and placement independently of recipe names."""

    if plan is None:
        plan, _ = job.plan()
    count = sum(ceil(rate / plan.capacity(k, 8)) for k, rate in plan.runs.items())
    large = count >= 48
    policy = {
        "occupancy": "area",
        "underground": "balanced",
        "wiring": "balanced",
        "machines": "area",
        "entities": "arms",
        "balanced": "arms",
    }.get(job.objective, job.objective)
    if large:
        mode = i % 6
        cfg = dict(
            objective=policy,
            towers=(8, 8, 8, 8, 7, 8)[mode],
            hand_use=0.93,
            shared=True,
            compact=False,
            switches=True,
            pair=True,
            side_ports=True,
            islands=mode not in (1, 4),
            casters=(3, 0, 0, 1, 0, 2)[mode],
            reserve=(0.06, 0.06, 0.06, 0.07, 0.085, 0.06)[mode],
            star_pitch=9,
            bridge=8,
            rim=2,
            outlets=4,
            bulk_outlets=4,
        )
        floor = dict(
            gap=(5, 4, 4, 5, 5, 4)[mode],
            aisle=5,
            border=3,
            seed=job.seed + i,
            rounds=140,
            anneal=145000,
            aspect=2.2,
            inventory=True,
            stitch=True,
            pivot=True,
            inset=0.42,
            locality=0.67,
            restarts=5,
            intake=0.63,
            trim=2 if mode == 0 else 0,
            rematch=True,
            reverse=True,
            trunk=(17, 26, 26, 14, 18, 21)[mode],
            bundle=24 if mode == 3 else 0,
        )
        allocation = dict(
            margin=0.021,
            price=575,
            pre_seconds=3.2,
            post_seconds=2.5,
            repairs=1,
            share=0.28,
            turns=True,
            polish=105,
            express=72,
            simplify=3,
            lock=True,
            shorten=2,
        )
    else:
        cfg = dict(
            objective=policy,
            towers=(6, 7, 5, 8)[(i // 2) % 4],
            shared=True,
            compact=False,
            hand_use=0.93 if policy == "arms" else 0.83,
            reserve=(0.095, 0.075, 0.115)[i % 3],
            switches=True,
            pair=i % 3 != 2,
            side_ports=True,
            outlets=4,
            bulk_outlets=4,
            islands=i % 3 == 0,
            bridge=8,
            rim=2,
            star_pitch=9,
        )
        floor = dict(
            gap=(5, 4, 3, 6)[i % 4],
            aisle=5,
            border=3,
            seed=job.seed + i,
            rounds=90,
            anneal=50000 if count >= 8 else 0,
            aspect=(2.2, 1.8, 2.8)[i % 3],
            inventory=True,
            pivot=True,
            reverse=True,
            rematch=True,
            stitch=count >= 8,
            trunk=15,
            restarts=2,
        )
        contacts = max((len(plan.ingredients(r).keys() - plan.rules.fluids) for r in plan.runs), default=0)
        if i >= 3 and i % 3 != 0:
            cfg["hand_use"] = 0.76 if i % 3 == 1 else 0.64
        crowded = contacts > 4 or (contacts >= 3 and i >= 3)
        cold = plan.surface in plan.rules.data["heating"]
        if cold and contacts >= 3 and i % 3 == 2:
            cfg["feed_mode"] = "counter"
        if cold and contacts < 3 and i % 3 == 0:
            internal = plan.providers.keys() & plan.rules.fluids
            if any(internal.intersection(plan.ingredients(r)) for r in plan.runs):
                # Spend the spare belt aisle on access between fluid boxes.
                cfg["feed_mode"] = "compact"
                floor.update(gap=2, trim=1)
        if crowded and i % 3 == 1:
            cfg["feed_mode"] = "perimeter"
            # Face contacts, splitter approaches and heat pipes compete for the same cells.
            if i >= 3:
                cfg["max_taps"] = 1
        if crowded and i % 3:
            clearance = contacts + (i // 3) % 3
            floor.update(
                gap=clearance + 1,
                aisle=clearance + 2,
                border=clearance,
                anneal=max(floor["anneal"], 20000),
                aspect=1.3 + (i % 2) * 0.4,
            )
        if cold and contacts >= 3:
            fluids = len((plan.inputs.keys() | plan.outlets().keys()) & plan.rules.fluids)
            if i % 3 == 1 or (i % 3 == 2 and crowded and fluids):
                # Parallel feeds remove splitter stubs from the heating corridors.
                cfg["max_taps"] = 1
                floor.update(rows=contacts, anneal=0, trunk=0)
                if i % 3 == 1:
                    width = contacts + 1 + (i // 3) % 3
                    floor.update(gap=2 * width - 1, aisle=2 * width - 1, border=width)
                else:
                    # Each fluid crossing needs a pair of exposed endpoints.
                    floor["gap"] += 4 * fluids
                    floor["aisle"] += 4 * fluids
                    floor["border"] += 2 * fluids
        allocation = dict(
            margin=0.05, price=450, share=0.28, turns=True, polish=35, express=72, lock=True, shorten=2
        )
    if not large and i % 3 == 0 and count <= 12:
        cfg["share_targets"] = True
        if any(
            v > plan.rules.belt_rate(k) for k, v in plan.outlets().items() if k not in plan.rules.fluids
        ):
            cfg.update(supplement=True, hand_use=0.98, towers=8, reserve=0.015, lane=108)
            allocation["margin"] = 0.02
            floor.update(gap=4, trim=3)
    if job.discharge == "adaptive":
        cfg["fan_tails"] = (-1, 1)
    cfg.update(job.design)
    if "switches" in job.constraints:
        cfg["switches"] = job.constraints["switches"]
    for k in ("fan_tails", "buffers"):
        if k in cfg:
            cfg[k] = tuple(cfg[k])
    if job.discharge == "straight":
        cfg.update(fan_tails=(), buffers=())
    if "choices" in cfg:
        cfg["choices"] = tuple(tuple(x) for x in cfg["choices"])
    design = Settings(**cfg)
    if not (
        0 < design.hand_use <= 1
        and 0 < design.lane <= 120
        and design.reserve >= 0
        and 12 <= design.fan_pitch <= 20
        and 0 <= design.towers <= 12
        and design.max_taps >= 1
        and design.feed_mode in ("forward", "counter", "compact", "perimeter")
        and type(design.recessed_feeds) is bool
        and design.objective in ("cost", "balanced", "area", "arms", "inputs")
    ):
        raise ValueError("invalid equipment budget or local objective")
    floor.update(job.floor)
    if job.constraints.get("minimum_input_belts") or (
        "input_belts" in dict(goals.priorities(job.optimize)) and i % 4 < 3
    ):
        floor["inlets"] = plan.belt_needs()
    if "seed" in job.floor:
        floor["seed"] += i
    if "repair" in floor:
        floor["repair"] = tuple(floor["repair"])
        if any(type(v) is not int or v < 0 for v in floor["repair"]):
            raise ValueError("invalid cell index for placement repair")
    if "crop" in floor:
        floor["crop"] = tuple(floor["crop"])
        if len(floor["crop"]) != 4 or any(type(v) is not int or v < 0 for v in floor["crop"]):
            raise ValueError("crop requires nonnegative west, north, east and south clearances")
    f = Floor(**floor)
    if (
        min(f.gap, f.rows, f.anneal, f.seed, f.trunk, f.bundle, f.trim) < 0
        or min(f.aisle, f.rounds, f.aspect, f.border, f.restarts) <= 0
    ):
        raise ValueError("invalid floor parameters")
    strategy = Allocation(**(allocation | job.allocation))
    if type(strategy.archive) is not int or not 0 <= strategy.archive <= 64:
        raise ValueError("route archive must hold between 0 and 64 paths per net")
    if (
        min(
            strategy.relocate,
            strategy.repairs,
            strategy.nodes,
            strategy.pipe_passes,
            strategy.thin,
            strategy.price,
            strategy.simplify,
            strategy.shorten,
            strategy.margin,
            strategy.lattice,
        )
        < 0
        or min(strategy.pre_seconds, strategy.post_seconds) <= 0
    ):
        raise ValueError("invalid allocation parameters")
    return design, f, strategy


def label(plan):
    if set(plan.targets) == set(PACKS) and len(set(plan.targets.values())) == 1:
        return f"{plan.surface.title()} · 6 × {float(next(iter(plan.targets.values())) * 60):g}/min"
    return " + ".join(f"{k} {float(v * 60):g}/min" for k, v in plan.targets.items())


def specimen(name, b, g):
    p = g.p
    inputs = ", ".join(f"{k} {float(v):.2f}/s" for k, v in sorted(p.inputs.items()))
    if heat := b.tags.get("heating"):
        inputs += (
            f"\nHeating: {heat['fuel']} {heat['fuel_per_s']:.3f}/s nominal, cutoff {heat['setpoint_c']} C"
        )
    desc = inputs + "\n" + ", ".join(f"{k} +{v * 10}%" for k, v in p.levels.items())
    from fbg.routing.interface import check_edge

    check_edge(b.entities)
    doc = b.blueprint(label(p), desc)
    rates, counts = p.outlets(), p.outlet_counts()
    targets = [
        (item, rates[item] / counts[item])
        for _, item in sorted(b.sinks.items(), key=lambda entry: entry[0][1])
    ]
    md = spec(name, encode(doc), targets, surface=p.surface)
    md["clean_edges"] = True
    md["pipes"] = [[x, y, k] for (x, y), k in sorted(b.net.items())]
    guards = []
    for c in g.cells:
        sw = c.details.get("switch")
        if sw:
            x, y = sw["consumer"]
            guards.append(
                dict(
                    consumer=[c.x + x, c.y + y],
                    items=sw["items"],
                    stock=sw["stock"],
                    bins=[[c.x + i + 0.5, c.y + j + 0.5] for i, j in sw["bins"]],
                )
            )
    md["guards"] = guards
    from fbg.reports.lanes import meters

    md["meters"] = list(meters(b, g))
    return md


def observe(job, md, p, seconds):
    options = {"stall": job.stall} if job.stall else {}
    report = test(
        [md],
        job.warmup,
        seconds,
        job=job.job,
        levels=job.levels,
        strict=job.strict,
        activity=job.activity and seconds == job.seconds,
        arm_activity=job.arm_activity and seconds == job.seconds,
        surface_activity=job.surface_activity and seconds == job.seconds,
        quiet=True,
        **options,
    )
    r = report["cases"][0]
    from fbg.routing.interface import check_banks

    r["input_banks"] = check_banks(r["inputs"])
    supply = set()
    for t in r["inputs"]:
        if t["kind"] == "fluid":
            supply.add(t["filter"]["name"])
        else:
            supply.update((t["a"], t["b"]))
    expected = p.belt_needs()
    materials = set(p.inputs)
    if heat := md.get("heating"):
        fuel = heat["fuel"]
        expected[fuel] = expected.get(fuel, 0) + heat["sources"]
        materials.add(fuel)
    if (
        job.constraints.get("minimum_input_belts")
        and {k: v["count"] for k, v in r["input_banks"].items()} != expected
    ):
        raise ValueError("inlet count differs from material balance")
    if supply != materials:
        raise ValueError(f"physical supply differs from plan: {supply ^ materials}")
    return report


def finish_geometry(b, power, graph=None):
    """Reserve heater sites before moving towers on freezing surfaces."""
    from fbg.placement.regularity import regularize
    from fbg.routing.surface import open_spans

    plan = graph.p if graph else None
    if graph:
        from fbg.solver.metering import install as regulate

        regulate(b, graph, power)
    if plan and plan.surface in plan.rules.data["heating"]:
        from fbg.placement.heating import fuel_for, install

        b.tags["surface"] = open_spans(b)
        install(b, plan.rules.data["heat_watts"], fuel=fuel_for(plan))
        b.tags["regularity"] = regularize(b, power)
    else:
        b.tags["regularity"] = regularize(b, power)
        b.tags["surface"] = open_spans(b)
    if plan and (radius := plan.rules.data.get("lightning", {}).get(plan.surface)):
        from fbg.placement.lightning import install as install_rods

        install_rods(b, radius)


def commission(job, name, b, g):
    """Begin with straight outputs, then modify only lanes that actually miss their target."""
    editable = alternatives(g) if job.discharge == "adaptive" else {}
    keep = set()
    comparisons = []
    window = min(job.sample, job.seconds)
    from fbg.solver.balance import apply, repairs
    from fbg.solver.diagnose import trace

    grid = Grid.parse(job.power)
    changes = None
    anchor = b
    prior = []
    current = None
    repeated = False
    for _ in range(len(editable) + 18):
        source = apply(anchor, current) if current else anchor
        trial = drop_straight(source, g, set(editable) - keep)
        if trial is anchor:
            from copy import deepcopy

            trial = deepcopy(b)
        finish_geometry(trial, grid, g)
        md = specimen(name, trial, g)
        measured_job = replace(job, warmup=job.warmup_for(trial.entities))
        report = observe(measured_job, md, g.p, window)
        r = report["cases"][0]
        record = dict(
            seconds=window,
            warmup=measured_job.warmup,
            buffers=sorted(keep),
            passed=r["passed"],
            blueprint_sha256=r["blueprint_sha256"],
            errors=r["errors"],
            lanes=[dict(item=o["name"], misses=o["lane_short"], rate=o["rate"]) for o in r["outputs"]],
        )
        record["shortages"] = [
            dict(consumer=row["consumer"], ticks=row["shortage_ticks"])
            for row in r.get("buffer_checks", ())
            if row["shortage_ticks"]
        ]
        record["ingredient_waits"] = sorted(
            (
                dict(recipe=m.get("recipe"), position=m["position"], item=k, ticks=t)
                for m in r.get("machines", ())
                for k, t in (m.get("lacking") or {}).items()
                if t >= window
            ),
            key=lambda a: -a["ticks"],
        )[:48]
        if not r["passed"]:
            record["diagnosis"] = trace(g, r, window)
        if current:
            record["repair"] = current
        if prior:
            record["prior_repairs"] = prior.copy()
        comparisons.append(record)
        if r["passed"] and window < job.seconds:
            window = job.seconds
            continue
        if r["passed"] and job.copies > 1:
            from fbg.validation.replicas import qualify
            from fbg.validation.replicas import summary as replica_summary

            check, problem, snapshot = qualify(measured_job, g, md, r)
            report["replicas"] = check
            record["replicas"] = check["validation"]
            print(name, replica_summary(check["validation"]), flush=True)
            if problem is not None:
                record.update(passed=False, single_passed=True, diagnosis=problem)
                record["replica_evidence"] = check["evidence"]
                r.update(passed=False, single_passed=True)
                if not repeated:
                    if current:
                        prior.append(current)
                    anchor = source
                    changes = iter(repairs(anchor, g, snapshot, problem, grid))
                    repeated = True
        if not r["passed"] and not r["errors"]:
            extra = misses(r, editable) - keep
            if extra:
                keep.update(extra)
                window = job.seconds
                continue
            if changes is None:
                changes = iter(repairs(b, g, r, record["diagnosis"], grid))
            patch = next(changes, None)
            if patch is not None:
                current = patch
                window = job.seconds
                continue
        return trial, md, report, comparisons, keep
    raise RuntimeError("commissioning did not converge")


def cells(g, retained):
    out = []
    for c in g.cells:
        a, b, u, v = c.bounds()
        detail = {
            k: v for k, v in c.details.items() if k not in ("centers", "allocation", "buffer", "buffers")
        }
        pads = list(c.details.get("buffers", []))
        if c.index in retained and "buffer" in c.details:
            pads.append(c.details["buffer"])

        def port(t):
            return (t.item, float(t.rate), *t.pin.at(c.x, c.y), t.pin.d)

        out.append(
            dict(
                id=c.index,
                kind=c.kind,
                bounds=[a + c.x, b + c.y, u + c.x, v + c.y],
                structure=detail,
                inputs=list(map(port, c.inputs)),
                outputs=list(map(port, c.outputs)),
                local_capacity=c.details.get("allocation", []),
                buffers=[[x + c.x, y + c.y] for x, y in pads],
            )
        )
    return out


def deliver(folder, md, summary, report=None):
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "blueprint.txt").write_text(md["text"], encoding="utf-8")
    write_json(folder / "manifest.json", summary)
    if report is None:
        from hashlib import sha256

        payload = {k: md[k] for k in ("surface", "sinks", "pipes", "guards", "meters") if k in md}
        payload["blueprint_sha256"] = sha256(md["text"].encode()).hexdigest()
        write_json(folder / "probes.json", payload)
    else:
        write_json(folder / "validation.json", report)
        if report["cases"][0].get("hands"):
            from fbg.reports.handload import table

            table(folder / "inserters.csv", report["cases"][0]["hands"])
        viewer(folder)
        try:
            draw(folder)
        except ImportError:
            pass


def run(job: Job, out, *, layout_only=False):
    job.check()
    if layout_only and "tick_us" in dict(goals.priorities(job.optimize)):
        raise ValueError("tick_us requires in-game timing")
    out = Path(out)
    if out.exists() and any(out.iterdir()):
        raise ValueError(f"output directory must be new or empty: {out}")
    plan, proof = job.plan()
    from fbg.synthesis.eligibility import require_layout

    require_layout(plan, construction=job.constraints.get("construction") == "connected")
    write_json(out / "request.json", asdict(job))
    requested = job.goals()
    write_json(out / "goals.json", requested)
    if job.surface == "auto":
        job = replace(job, surface=plan.surface)
    from fbg.planning.area import capacity_bound

    lower = capacity_bound(plan, Grid.parse(job.power), job.constraints.get("construction") == "connected")
    write_json(out / "plan.json", dict(operations=plan.summary(), solver=proof, lower_bound=lower))
    accepted = []
    history = []
    from fbg.solver.explore import Explorer

    memo = {}
    explore = Explorer(job, plan, memo, out / "exploration.json")
    from time import perf_counter

    for i in range(job.attempts):
        started = perf_counter()
        proposal = explore.next(i)
        cfg, f, allocation = proposal.design, proposal.floor, proposal.strategy
        name = f"v{i + 1:03d}"
        attempt = dict(name=name, design=asdict(cfg), floor=asdict(f), allocation=asdict(allocation))
        if proposal.estimate:
            attempt.update(proposal=proposal.id, origin=proposal.origin, estimate=proposal.estimate)
        history.append(attempt)
        times = attempt["timing_s"] = {}
        times["screen"] = round(perf_counter() - started, 3)
        built = perf_counter()
        try:
            g = explore.graph(cfg)
            b, paths = allocate(
                g,
                f,
                allocation,
                power=Grid.parse(job.power),
                construction=job.constraints.get("construction") == "connected",
            )
            from fbg.placement.grid import verify_power

            grid = Grid.parse(job.power)
            verify_power(b, grid, rectangular=grid.aligned)
            from fbg.routing.flow import check as supply_check

            supply = paths["supply"] = supply_check(b, g)
            attempt["supply"] = supply
            short = [k for k, r in supply.items() if r["feasible"] is False]
            if short:
                raise ValueError("insufficient lane capacity for " + ", ".join(short))
            times["physical"] = round(perf_counter() - built, 3)
            from fbg.reports.metrics import body

            size = body(b).metrics()
            for key, limit in (
                ("height", job.max_interface),
                ("width", job.max_depth),
                ("arms", job.max_arms),
            ):
                if limit is not None and size[key] > limit:
                    raise ValueError(f"{key} {size[key]} exceeds {limit}")
            if job.constraints:
                early = {
                    k: v
                    for k, v in job.constraints.items()
                    if k
                    not in (
                        "max_beacon_stagger",
                        "min_beacon_joins",
                        "max_open_area",
                        "max_inlet_open_area",
                        "max_largest_void",
                        "max_cost",
                        "max_entities",
                        "max_belts",
                        "max_wiring",
                        "max_underground_pairs",
                        "max_underground_ends",
                        "max_belt_entities",
                        "max_surface_belts",
                    )
                }
                goals.enforce(early, physical(b, plan, job.build_prices, job.input_prices), plan)
            report = None
            if layout_only:
                retained = set()
                b = drop_straight(b, g, set(alternatives(g)))
                finish_geometry(b, Grid.parse(job.power), g)
                md = specimen(name, b, g)
            else:
                b, md, report, audit, retained = commission(job, name, b, g)
                attempt["tests"] = audit
                if not report["cases"][0]["passed"]:
                    attempt["status"] = "below target"
                    for issue in audit[-1]["diagnosis"]["shortages"][:3]:
                        path = " <- ".join([p["product"] for p in issue["path"]] + [issue["item"]])
                        print(
                            name,
                            path,
                            round(issue["consumed_s"], 3),
                            "/",
                            round(issue["required_s"], 3),
                            flush=True,
                        )
                    print(
                        name,
                        "rejected",
                        audit[-1]["errors"][:2],
                        [round(s["rate"], 3) for s in audit[-1]["lanes"]],
                        flush=True,
                    )
                    continue
            for key in ("heating", "lightning", "regulators"):
                if key in b.tags:
                    paths[key] = b.tags[key]
            paths["surface"] = b.tags.get("surface", {})
            paths["regularity"] = b.tags.get("regularity", {})
            metrics = physical(b, plan, job.build_prices, job.input_prices)
            if job.max_arms is not None and metrics["arms"] > job.max_arms:
                raise ValueError("final arm count exceeds limit")
            if job.max_interface and metrics["height"] > job.max_interface:
                raise ValueError("final interface width exceeds limit")
            goals.enforce(job.constraints, metrics, plan)
            if job.max_entities and metrics["entities"] > job.max_entities:
                raise ValueError("too many entities")
            if job.max_cost and metrics["cost_index"] > job.max_cost:
                raise ValueError("construction cost exceeds budget")
            if report:
                case = report["cases"][0]
                if (
                    metrics["direct"] != case["direct"]
                    or metrics["underground_pairs"] != case["underground_pairs"]
                ):
                    raise ValueError("physical counts inconsistent with game")
                metrics.update(observed(case, job.seconds, plan, job.input_prices))
                if job.copies > 1:
                    from fbg.validation.replicas import measured

                    speed = measured(report["replicas"], case["blueprint_sha256"])
                    metrics["tick_us"] = speed["tick_us"]
                    metrics["gross_per_copy_us"] = speed["gross_per_copy_us"]
            registry = cells(g, retained)
            metrics["buffered_hands"] = sum(len(c["buffers"]) for c in registry)
            attempt.update(status="verified" if report else "unverified", metrics=metrics)
            detail = dict(
                candidate=attempt,
                cells=registry,
                routing=paths,
                connections=[[a.owner, z.owner, a.item, float(a.rate)] for a, z in g.edges],
            )
            folder = out / "candidates" / name
            deliver(folder, md, detail, report)
            frozen = replace(
                job,
                attempts=1,
                keep=1,
                warmup=job.warmup_for(b.entities),
                design=asdict(cfg),
                floor=asdict(f),
                allocation=asdict(allocation),
            )
            write_json(folder / "replay.json", asdict(frozen))
            write_json(folder / "goals.json", requested)
            accepted.append(attempt)
            print(
                name,
                attempt["status"],
                metrics["area"],
                "tiles",
                metrics["arms"],
                "arms",
                metrics["underground_pairs"],
                "pairs",
                metrics["cost_index"],
                "cost",
                flush=True,
            )
            if len(accepted) >= job.keep:
                break
        except (ValueError, ArithmeticError) as ex:
            attempt.update(status="infeasible", reason=str(ex))
            if getattr(ex, "sites", None):
                attempt["conflict_sites"] = ex.sites
            print(name, "infeasible", str(ex)[:150], flush=True)
        finally:
            times["total"] = round(perf_counter() - started, 3)
            write_json(out / "trials.json", history)
            explore.feedback(attempt)
    if not accepted:
        raise NoLayoutError(
            f"No qualifying layout after {len(history)} attempts. See {out / 'trials.json'}"
        )
    preferences = job.optimize or (
        ["occupancy", "area", "belt_entities", "pipe_entities"] if job.objective == "occupancy" else []
    )
    order = list(goals.priorities(preferences))

    def objective(row):
        metrics = row["metrics"]
        if not order:
            return axes(metrics)
        return tuple(
            metrics[goals.COLUMNS[k]] * (-1 if k in goals.MAXIMIZE else 1)
            for k, _ in order
            if k != "tick_us"
        )

    frontier = pareto(accepted, objective)
    if preferences:
        winner, trace = goals.choose(accepted, preferences)
    else:
        winner, trace = select(frontier, job.objective, job.area_slack), []
    write_json(
        out / "frontier.json",
        dict(
            selected=winner["name"],
            objective=job.optimize or job.objective,
            selection=trace,
            candidates=[dict(name=t["name"], metrics=t["metrics"]) for t in frontier],
        ),
    )
    for path in (out / "candidates" / winner["name"]).iterdir():
        if path.is_file():
            shutil.copyfile(path, out / path.name)
    return winner
