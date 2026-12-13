"""Command-line interface for Factorio Blueprint Generator."""

from __future__ import annotations

import argparse
import json
import sys
from datetime import datetime
from pathlib import Path

from fbg.config import OBJECTIVES, Job
from fbg.planning.recipes import DATASETS
from fbg.runtime import ROOT, write_json
from fbg.search import run


def options(parser):
    parser.add_argument("config", type=Path, nargs="?", help="JSON design constraints")
    parser.add_argument("--game", choices=DATASETS, help="official prototype set")
    parser.add_argument("--surface", help="planet, space-platform or auto to compare single-site plans")
    parser.add_argument(
        "--expected",
        action=argparse.BooleanOptionalAction,
        default=None,
        help="use mean quantities of probabilistic products in plans",
    )
    parser.add_argument(
        "--byproducts",
        action=argparse.BooleanOptionalAction,
        default=None,
        help="allow surplus from recipes with multiple outputs",
    )
    demand = parser.add_mutually_exclusive_group()
    demand.add_argument("--spm", type=float, help="items/min for each of six packs")
    demand.add_argument("--target", action="append", metavar="ITEM=PER_MIN", help="repeatable item demand")
    parser.add_argument("--objective", choices=OBJECTIVES)
    parser.add_argument("--planner", choices=("fixed", "milp", "auto"))
    parser.add_argument("--oil", choices=("crude", "water"))
    parser.add_argument("--raw", help="comma-separated list of allowed external inputs")
    parser.add_argument("--discharge", choices=("straight", "adaptive"))
    parser.add_argument("--copies", type=int, help="qualify replicated layouts during commissioning")
    for key in ("attempts", "keep", "warmup", "seconds", "sample", "seed"):
        parser.add_argument("--" + key, type=int)
    for option in ("max-interface", "max-depth", "max-arms", "max-entities"):
        parser.add_argument("--" + option, type=int)
    parser.add_argument("--max-cost", type=float)
    parser.add_argument("--job", help="isolated headless lab name")
    parser.add_argument("--strict", action="store_true", default=None)
    parser.add_argument("--switches", action=argparse.BooleanOptionalAction, default=None)
    parser.add_argument("-o", "--out", type=Path)


def read(args):
    config = json.loads(args.config.read_text(encoding="utf-8-sig")) if args.config else {}
    if not isinstance(config, dict):
        raise ValueError("configuration must be a JSON object")
    for k in (
        "game",
        "surface",
        "objective",
        "planner",
        "expected",
        "byproducts",
        "oil",
        "discharge",
        "attempts",
        "keep",
        "warmup",
        "seconds",
        "sample",
        "seed",
        "job",
        "strict",
        "copies",
    ):
        if getattr(args, k) is not None:
            config[k] = getattr(args, k)
    for k in ("max_interface", "max_depth", "max_arms", "max_entities", "max_cost"):
        if getattr(args, k) is not None:
            config[k] = getattr(args, k)
    if args.raw is not None:
        config["raw"] = [item.strip() for item in args.raw.split(",")] if args.raw else []
    if args.spm is not None:
        config.pop("per_min", None)
        config["spm"] = args.spm
    if args.target:
        config.pop("spm", None)
        targets = config["per_min"] = {}
        for spec_ in args.target:
            if "=" not in spec_:
                raise ValueError("--target requires ITEM=PER_MIN")
            k, n = spec_.rsplit("=", 1)
            if k in targets:
                raise ValueError(f"duplicate target {k}")
            targets[k] = n
    job = Job.from_dict(config)
    if args.objective == "area":
        job.optimize = ["area"] + [
            v for v in job.optimize if (v if isinstance(v, str) else next(iter(v))) != "area"
        ]
        job.area_slack = 0
    if args.seed is not None:
        job.floor.pop("seed", None)
    if args.switches is not None:
        job.constraints["switches"] = args.switches
    return job.check()


def parser():
    cli = argparse.ArgumentParser(prog="fbg")
    commands = cli.add_subparsers(dest="cmd", required=True)
    doctor = commands.add_parser("doctor", help="check tool, game and mod paths")
    doctor.add_argument("--json", action="store_true")
    query = commands.add_parser("recipes", help="query official recipe and surface data")
    query.add_argument("query", nargs="?", help="recipe name or substring")
    query.add_argument("--produces", help="filter by output material")
    query.add_argument("--uses", help="filter by ingredient")
    query.add_argument("--game", choices=DATASETS, default="space-age")
    query.add_argument(
        "--surface", default="nauvis", help="planet, space-platform or auto to list possible sites"
    )
    query.add_argument(
        "--expected", action="store_true", help="include mean quantities for probabilistic products"
    )
    query.add_argument("--all", action="store_true", help="include hidden, random and unsupported entries")
    query.add_argument("--json", action="store_true", help="print all numeric fields")
    network = commands.add_parser("network", help="balance production and cargo across multiple surfaces")
    network.add_argument("config", type=Path, help="JSON sites, local demands and cargo routes")
    network.add_argument(
        "-o", "--out", type=Path, help="write the balance and local job files to a directory"
    )
    mode = network.add_mutually_exclusive_group()
    mode.add_argument("--generate", action="store_true", help="build, simulate and package all local jobs")
    mode.add_argument("--layout-only", action="store_true", help="build unverified local drafts")
    for name in ("attempts", "warmup", "seconds"):
        network.add_argument("--" + name, type=int)
    make = commands.add_parser("generate", help="plan, route, measure and rank candidates")
    options(make)
    make.add_argument(
        "--layout-only", action="store_true", help="skip game tests and mark proposals unverified"
    )
    options(commands.add_parser("plan", help="solve exact material balance"))
    normalize = commands.add_parser(
        "regularize", help="align equivalent beacons on a verified layout and retest"
    )
    normalize.add_argument("folder", type=Path)
    normalize.add_argument("-o", "--out", type=Path, required=True)
    normalize.add_argument("--job", default="refine")
    replay = commands.add_parser("verify", help="retest a draft, a verified blueprint or a linked network")
    replay.add_argument("folder", type=Path)
    replay.add_argument("--copies", type=int)
    replay.add_argument(
        "--native",
        action="store_true",
        help="build on the actual planet or an orbital platform in the test save",
    )
    replay.add_argument(
        "--orbit",
        metavar="PLANET",
        help="test a space platform above this planet, implies --native",
    )
    replay.add_argument(
        "--clear-asteroids",
        action="store_true",
        help="remove asteroids on test platforms to isolate production, implies --native",
    )
    replay.add_argument(
        "--strict",
        action="store_true",
        help="require every sampled second at terminal outlets to meet its target",
    )
    replay.add_argument("--warmup", type=int)
    replay.add_argument("--seconds", type=int)
    replay.add_argument(
        "--stall",
        type=int,
        nargs=2,
        metavar=("START", "END"),
        help="pause all outlet loaders and drains between two warmup seconds",
    )
    replay.add_argument("--hands", action=argparse.BooleanOptionalAction, default=None)
    replay.add_argument(
        "--surface-activity",
        "--surface",
        action=argparse.BooleanOptionalAction,
        default=None,
        help="sample occupancy of above-ground belts",
    )
    replay.add_argument("--job", default="recheck")
    replay.add_argument("--out", type=Path)
    render = commands.add_parser("render", help="standalone map and plot")
    render.add_argument("folder", type=Path)
    book = commands.add_parser("book", help="bundle verified layouts into one importable blueprint book")
    book.add_argument("folders", nargs="+", type=Path)
    book.add_argument("--label", default="Factorio Blueprint Generator")
    book.add_argument("--job", default="book")
    book.add_argument("--offline", action="store_true", help="skip in-game inventory validation")
    book.add_argument("-o", "--out", type=Path, required=True)
    ranker = commands.add_parser("rank", help="audit and rank measured layouts with matched constraints")
    ranker.add_argument("folders", nargs="+", type=Path)
    ranker.add_argument("--objective", choices=(*OBJECTIVES, "time"), default="balanced")
    ranker.add_argument("--area-slack", type=float, default=0.05)
    ranker.add_argument("--policy", type=Path, help="constraints and ordered objectives for selection")
    ranker.add_argument("--timing", type=Path, help="matched output of compare")
    ranker.add_argument("--repetitions", type=Path, help="controlled timing trials from repeat")
    ranker.add_argument("--reference", type=Path, help="aggregate machine and beacon geometry")
    ranker.add_argument("--catalog", type=Path, help="standalone local comparison page")
    ranker.add_argument("-o", "--out", type=Path)
    bench = commands.add_parser("compare", help="benchmark verified layouts under matched conditions")
    bench.add_argument("folders", nargs="+", type=Path)
    bench.add_argument("--repeats", type=int, default=4)
    bench.add_argument("--seconds", type=int, default=65)
    bench.add_argument("--warmup", type=int, default=345)
    bench.add_argument("--job", default="timing")
    bench.add_argument("-o", "--out", type=Path, required=True)
    array = commands.add_parser(
        "array", help="benchmark many copies per surface with periodic production checks"
    )
    array.add_argument("folders", nargs="+", type=Path)
    for option, default in dict(
        cols=4,
        rows=8,
        dx=384,
        dy=224,
        warmup=665,
        rounds=8,
        seconds=15,
        check=5,
        repeats=1,
        seed=21,
        validation=166,
    ).items():
        array.add_argument("--" + option, type=int, default=default)
    array.add_argument("--job", default="array")
    array.add_argument("--profile", action="store_true")
    array.add_argument("--baseline", action=argparse.BooleanOptionalAction, default=True)
    array.add_argument("-o", "--out", type=Path, required=True)
    repeat = commands.add_parser("repeat", help="counterbalanced timing runs from identical warmed saves")
    repeat.add_argument("folders", nargs="+", type=Path)
    repeat.add_argument(
        "--control", action="append", dest="controls", help="repeat the same save under a second label"
    )
    repeat.add_argument("--job", default="ready")
    for option, default in dict(
        warmup=665, validation=166, seconds=30, discard=6, repeats=24, profiles=3, seed=3167
    ).items():
        repeat.add_argument("--" + option, type=int, default=default)
    repeat.add_argument("--resume", action="store_true")
    repeat.add_argument("-o", "--out", type=Path, required=True)
    commands.add_parser("phase", help="single-arm discharge comparisons")
    commands.add_parser("perf", help="equal-output transfer benchmarks")
    commands.add_parser("probe", help="measure inserter throughputs")
    return cli


def _output():
    return ROOT / "output" / datetime.now().strftime("%Y%m%d-%H%M%S-%f")


def _doctor(args):
    from fbg.inspect import doctor

    return doctor(args.json)


def _recipes(args):
    from fbg.inspect import recipes

    recipes(args)
    return 0


def _render(args):
    from fbg.reports.render import draw, viewer

    viewer(args.folder)
    draw(args.folder)
    return 0


def _regularize(args):
    from fbg.solver.refine import refine

    print(json.dumps(refine(args.folder, args.out, args.job), ensure_ascii=False, indent=2))
    return 0


def _book(args):
    from fbg.reports.book import package

    report = package(args.folders, args.out, args.label, not args.offline, args.job)
    print(
        len(report["entries"]),
        "blueprints",
        "verified import" if report["verified"] else "offline",
        args.out,
    )
    return 0


def _rank(args):
    from fbg.reports.audit import rank

    timing = json.loads(args.timing.read_text(encoding="utf-8")) if args.timing else None
    ref = json.loads(args.reference.read_text(encoding="utf-8")) if args.reference else None
    trials = json.loads(args.repetitions.read_bytes()) if args.repetitions else None
    table = rank(
        args.folders,
        args.objective,
        args.area_slack,
        timing,
        ref,
        repetitions=trials,
        policy=Job.read(args.policy) if args.policy else None,
    )
    if args.catalog:
        from fbg.reports.render import catalog

        catalog(args.catalog, args.folders, table)
        if timing and "array" in timing:
            from fbg.benchmarks.array import annotate

            annotate(args.folders, timing, repetitions=trials)
    if args.out:
        write_json(args.out, table)
    print("candidate             X    Y   area  arms  direct  beacons  pairs    cost     tick us")
    for row in table["candidates"]:
        m = row["metrics"]
        star = "*" if row["name"] == table["selected"] else " "
        timing = f"{m['tick_us']:.2f}" if "tick_us" in m else "-"
        print(
            f"{star}{row['name']:<18} {m['depth']:4} {m['interface_width']:4} {m['area']:6} "
            f"{m['arms']:5} {m['direct']:7} {m['beacons']:8} {m['underground_pairs']:6} "
            f"{m['cost_index']:9.0f} {timing:>9}"
        )
    print("selected", table["selected"], "frontier", ", ".join(table["frontier"]))
    return 0


def _repeat(args):
    from fbg.benchmarks.repeat import compare

    options_ = {k: v for k, v in vars(args).items() if k not in ("cmd", "folders", "out")}
    report = compare(args.folders, args.out, **options_)
    summary = report["summary"]
    print("control p90", round(summary["noise_pct"], 2), "%")
    for n, m in summary["summary"].items():
        print(n, round(m["tick_us"], 1), "us/tick", summary["rounds"], "trials")
    return 0


def _array(args):
    from fbg.benchmarks.array import annotate, compare

    options_ = {k: v for k, v in vars(args).items() if k not in ("cmd", "folders", "out")}
    report = compare(args.folders, args.out, **options_)
    annotate(args.folders, report)
    for name, m in report["summary"].items():
        print(
            name,
            round(m["tick_us"], 2),
            "us/tick",
            m["failures"],
            "deficits in",
            m["samples"],
            "samples",
        )
    print("qualified", *report["ranked"])
    return 0


def _compare(args):
    from fbg.benchmarks.timing import compare

    report = compare(
        args.folders,
        args.out,
        repeats=args.repeats,
        seconds=args.seconds,
        warmup=args.warmup,
        job=args.job,
    )
    for k, v in report["summary"].items():
        print(k, round(v["tick_us"], 2), "us/tick")
    return 0


def _perf(args):
    from fbg.benchmarks.timing import run as experiment

    experiment()
    return 0


def _phase(args):
    from fbg.benchmarks.phase import main as experiment

    experiment()
    return 0


def _probe(args):
    from fbg.benchmarks.probe import main as experiment

    experiment()
    return 0


def _verify_network(args, path):
    from fbg.validation.transfers import verify

    network = json.loads(path.read_bytes())
    previous = network.get("linked", {})
    if args.copies is not None and args.copies != 1:
        raise ValueError("replica arrays require a single factory directory")
    if not network["shipments"]:
        raise ValueError("this network has no cargo routes to verify; use a local factory directory")
    linked = verify(
        network,
        args.folder,
        warmup=args.warmup if args.warmup is not None else previous.get("warmup"),
        seconds=args.seconds if args.seconds is not None else previous.get("seconds"),
        out=args.out,
        job=args.job,
        stall=args.stall,
        hands=args.hands,
        surface_activity=args.surface_activity,
        native=args.native,
        orbit=args.orbit,
        clear_asteroids=args.clear_asteroids,
        strict=args.strict or previous.get("strict", False),
    )
    print(json.dumps(linked, ensure_ascii=False, indent=2))
    return 0 if linked["status"] == "verified" else 1


def _verify(args):
    path = args.folder / "network.json"
    if path.is_file():
        return _verify_network(args, path)

    from fbg.validation.simulation import replay as verification_case
    from fbg.validation.simulation import set_environment, test

    md, prev = verification_case(args.folder)
    set_environment([md], native=args.native, orbit=args.orbit, clear_asteroids=args.clear_asteroids)
    stall = args.stall or prev.get("stall")
    flags = {"stall": stall} if stall else {}
    flags["activity"] = prev.get("activity", False)
    flags["arm_activity"] = args.hands if args.hands is not None else prev.get("arm_activity", False)
    flags["surface_activity"] = (
        args.surface_activity if args.surface_activity is not None else prev.get("surface_activity", False)
    )
    warmup = prev["warmup"] if args.warmup is None else args.warmup
    seconds = prev["seconds"] if args.seconds is None else args.seconds
    report = test(
        [md],
        warmup,
        seconds,
        job=args.job,
        levels=prev["levels"],
        strict=args.strict or prev.get("strict", False),
        **flags,
    )
    from fbg.routing.interface import check_banks

    report["cases"][0]["input_banks"] = check_banks(report["cases"][0]["inputs"])
    copies = (
        args.copies
        if args.copies is not None
        else prev.get("replicas", {}).get("validation", {}).get("copies", prev.get("copies", 1))
    )
    if copies < 1:
        raise ValueError("copies must be positive")
    if copies > 1:
        from fbg.validation.replicas import retest, summary

        retest(
            Job(
                job=args.job,
                copies=copies,
                warmup=warmup,
                seconds=seconds,
                levels=prev["levels"],
                strict=args.strict or prev.get("strict", False),
            ),
            md,
            report,
        )
        if "replicas" in report:
            print(summary(report["replicas"]["validation"]))
    if args.out:
        write_json(args.out, report)
    if not report["cases"][0]["passed"]:
        return 1
    return 0


def _plan(args):
    job = read(args)
    plan, details = job.plan()
    from fbg.placement.poles import Grid
    from fbg.planning.area import capacity_bound
    from fbg.synthesis.eligibility import limitations

    issues = list(limitations(plan, construction=job.constraints.get("construction") == "connected"))
    result = dict(
        summary=plan.summary(),
        layout_limitations=issues,
        solver=details,
        lower_bound=None
        if issues
        else capacity_bound(
            plan, Grid.parse(job.power), job.constraints.get("construction") == "connected"
        ),
    )
    if args.out:
        write_json(args.out, result)
    else:
        print(json.dumps(result, ensure_ascii=False, indent=2))
    return 0


def _generate(args):
    job = read(args)
    folder = args.out or _output()
    best = run(job, folder, layout_only=args.layout_only)
    print(best["name"], best["status"], (folder / "blueprint.txt").resolve())
    return 0


def _network(args):
    from fbg.planning.network import solve

    result = solve(json.loads(args.config.read_text(encoding="utf-8-sig")))
    generate = args.generate or args.layout_only
    if not args.out and not generate:
        print(json.dumps(result, ensure_ascii=False, indent=2))
        return 0
    folder = args.out or _output()
    if folder.exists() and (not folder.is_dir() or any(folder.iterdir())):
        raise ValueError(f"network output must be new or empty: {folder}")
    write_json(folder / "network.json", result)
    print(f"{result['launches_per_min']:.4g} launches/min", folder / "network.json")
    options = {
        k: v for k, v in vars(args).items() if k in ("attempts", "warmup", "seconds") and v is not None
    }
    layouts = []
    skipped = []
    for surface, site in result["sites"].items():
        if site["job"] is None:
            if site["layout_limitations"]:
                skipped.append(surface)
                print(surface, *site["layout_limitations"])
            continue
        job = Job.from_dict(site["job"] | options)
        write_json(folder / "jobs" / f"{surface}.json", job.goals())
        if generate:
            from fbg.search import NoLayoutError

            try:
                dest = folder / surface
                run(job, dest, layout_only=args.layout_only)
                layouts.append(dest)
            except NoLayoutError as error:
                skipped.append(surface)
                print(surface, error, file=sys.stderr)
    if generate and skipped:
        print("no layout for", ", ".join(skipped), file=sys.stderr)
        return 1
    if args.generate and layouts:
        from fbg.reports.book import package
        from fbg.validation.transfers import verify

        linked = verify(
            result, folder, warmup=args.warmup, seconds=args.seconds, out=folder / "linked.json"
        )
        result["linked"] = linked
        write_json(folder / "network.json", result)
        print("cargo check", linked["status"], *linked.get("issues", ()))
        if linked["status"] == "failed":
            return 1
        package(layouts, folder / "book.txt", "Factorio Blueprint Generator · Network")
        print("book", folder / "book.txt")
    return 0


def main(argv=None):
    args = parser().parse_args(argv)
    functions = {
        "network": _network,
        "doctor": _doctor,
        "recipes": _recipes,
        "render": _render,
        "regularize": _regularize,
        "book": _book,
        "rank": _rank,
        "repeat": _repeat,
        "array": _array,
        "compare": _compare,
        "perf": _perf,
        "phase": _phase,
        "probe": _probe,
        "verify": _verify,
        "plan": _plan,
        "generate": _generate,
    }
    return functions[args.cmd](args)


def entrypoint():
    try:
        return main()
    except (ValueError, RuntimeError, FileNotFoundError) as exc:
        print(str(exc), file=sys.stderr)
        return 2
