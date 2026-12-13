"""Command-line interface for Factorio Blueprint Generator."""

from __future__ import annotations

import argparse
import json
import sys
from datetime import datetime
from pathlib import Path

from fbg.config import OBJECTIVES, Job
from fbg.planning.recipes import DATASETS, PACKS
from fbg.runtime import ROOT, write_json
from fbg.search import run
from fbg.validation.simulation import spec


def options(parser):
    parser.add_argument("config", type=Path, nargs="?", help="JSON design constraints")
    parser.add_argument("--game", choices=DATASETS, help="official prototype set")
    parser.add_argument("--surface", help="planet or space-platform")
    demand = parser.add_mutually_exclusive_group()
    demand.add_argument("--spm", type=float, help="items/min for each of six packs")
    demand.add_argument("--target", action="append", metavar="ITEM=PER_MIN", help="repeatable item demand")
    parser.add_argument("--objective", choices=OBJECTIVES)
    parser.add_argument("--planner", choices=("fixed", "milp"))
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
    if args.game:
        config["game"] = args.game
    if args.surface:
        config["surface"] = args.surface
    if args.raw:
        config["raw"] = [item.strip() for item in args.raw.split(",")]
    job = Job.from_dict(config)
    for k in (
        "objective",
        "planner",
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
            setattr(job, k, getattr(args, k))
    for k in ("max_interface", "max_depth", "max_arms", "max_entities", "max_cost"):
        if getattr(args, k) is not None:
            setattr(job, k, getattr(args, k))
    if args.objective == "area":
        job.optimize = ["area"] + [
            v for v in job.optimize if (v if isinstance(v, str) else next(iter(v))) != "area"
        ]
        job.area_slack = 0
    if args.seed is not None:
        job.floor.pop("seed", None)
    if args.switches is not None:
        job.constraints["switches"] = args.switches
    if args.spm is not None:
        job.per_min = dict.fromkeys(PACKS, args.spm)
    if args.target:
        job.per_min = {}
        for spec_ in args.target:
            k, n = spec_.rsplit("=", 1)
            if k in job.per_min:
                raise ValueError(f"duplicate target {k}")
            job.per_min[k] = n
    return job.check()


def main(argv=None):
    cli = argparse.ArgumentParser(prog="fbg")
    commands = cli.add_subparsers(dest="cmd", required=True)
    doctor = commands.add_parser("doctor", help="check tool, game and mod paths")
    doctor.add_argument("--json", action="store_true")
    query = commands.add_parser("recipes", help="query official recipe and surface data")
    query.add_argument("query", nargs="?", help="recipe name or substring")
    query.add_argument("--produces", help="filter by output material")
    query.add_argument("--uses", help="filter by ingredient")
    query.add_argument("--game", choices=DATASETS, default="space-age")
    query.add_argument("--surface", default="nauvis")
    query.add_argument("--all", action="store_true", help="include hidden, random and unsupported entries")
    query.add_argument("--json", action="store_true", help="print all numeric fields")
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
    replay = commands.add_parser("verify", help="rerun headless checks from a published candidate")
    replay.add_argument("folder", type=Path)
    replay.add_argument("--copies", type=int)
    replay.add_argument("--warmup", type=int)
    replay.add_argument("--seconds", type=int)
    replay.add_argument(
        "--stall",
        type=int,
        nargs=2,
        metavar=("START", "END"),
        help="pause all output loaders between two warmup seconds",
    )
    replay.add_argument("--hands", action=argparse.BooleanOptionalAction, default=None)
    replay.add_argument("--surface", action=argparse.BooleanOptionalAction, default=None)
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
    args = cli.parse_args(argv)
    if args.cmd == "doctor":
        from fbg.inspect import doctor

        return doctor(args.json)
    if args.cmd == "recipes":
        from fbg.inspect import recipes

        recipes(args)
        return 0
    if args.cmd == "render":
        from fbg.reports.render import draw, viewer

        viewer(args.folder)
        draw(args.folder)
    elif args.cmd == "regularize":
        from fbg.solver.refine import refine

        print(json.dumps(refine(args.folder, args.out, args.job), ensure_ascii=False, indent=2))
    elif args.cmd == "book":
        from fbg.reports.book import package

        report = package(args.folders, args.out, args.label, not args.offline, args.job)
        print(
            len(report["entries"]),
            "blueprints",
            "verified import" if report["verified"] else "offline",
            args.out,
        )
    elif args.cmd == "rank":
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
    elif args.cmd == "repeat":
        from fbg.benchmarks.repeat import compare

        options_ = {k: v for k, v in vars(args).items() if k not in ("cmd", "folders", "out")}
        report = compare(args.folders, args.out, **options_)
        summary = report["summary"]
        print("control p90", round(summary["noise_pct"], 2), "%")
        for n, m in summary["summary"].items():
            print(n, round(m["tick_us"], 1), "us/tick", summary["rounds"], "trials")
    elif args.cmd == "array":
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
    elif args.cmd == "compare":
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
    elif args.cmd == "perf":
        from fbg.benchmarks.timing import run as experiment

        experiment()
    elif args.cmd == "phase":
        from fbg.benchmarks.phase import main as experiment

        experiment()
    elif args.cmd == "probe":
        from fbg.benchmarks.probe import main as experiment

        experiment()
    elif args.cmd == "verify":
        import hashlib

        p = args.folder
        prev = json.loads((p / "validation.json").read_text(encoding="utf-8"))
        (case,) = prev["cases"]
        bp = (p / "blueprint.txt").read_text(encoding="utf-8").strip()
        if hashlib.sha256(bp.encode()).hexdigest() != case["blueprint_sha256"]:
            raise ValueError("exchange string differs from validation")
        from fbg.board import decode
        from fbg.routing.interface import check_edge

        check_edge(decode(bp)["blueprint"]["entities"])
        md = spec(
            "recheck",
            bp,
            [(v["name"], v["target"]) for v in case["outputs"]],
            surface=case.get("surface", "nauvis"),
        )
        from fbg.validation.simulation import test

        if case.get("pipe_assignments"):
            md["pipes"] = case["pipe_assignments"]
        if case.get("buffer_assignments"):
            md["guards"] = case["buffer_assignments"]
        if case.get("lanes"):
            md["meters"] = case["lanes"]
        stall = args.stall or prev.get("stall")
        flags = {"stall": stall} if stall else {}
        flags["activity"] = prev.get("activity", False)
        flags["arm_activity"] = args.hands if args.hands is not None else prev.get("arm_activity", False)
        flags["surface_activity"] = (
            args.surface if args.surface is not None else prev.get("surface_activity", False)
        )
        warmup = prev["warmup"] if args.warmup is None else args.warmup
        seconds = prev["seconds"] if args.seconds is None else args.seconds
        report = test(
            [md],
            warmup,
            seconds,
            job=args.job,
            levels=prev["levels"],
            strict=prev.get("strict", False),
            **flags,
        )
        from fbg.routing.interface import check_banks

        report["cases"][0]["input_banks"] = check_banks(report["cases"][0]["inputs"])
        copies = (
            args.copies
            if args.copies is not None
            else prev.get("replicas", {}).get("validation", {}).get("copies", 1)
        )
        if copies < 1:
            raise ValueError("copies must be positive")
        if copies > 1:
            from fbg.validation.replicas import retest

            retest(
                Job(
                    job=args.job,
                    copies=copies,
                    warmup=warmup,
                    levels=prev["levels"],
                    strict=prev.get("strict", False),
                ),
                md,
                report,
            )
        if args.out:
            write_json(args.out, report)
        if not report["cases"][0]["passed"]:
            return 1
    elif args.cmd == "plan":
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
    else:
        job = read(args)
        folder = args.out or ROOT / "output" / datetime.now().strftime("%Y%m%d-%H%M%S-%f")
        best = run(job, folder, layout_only=args.layout_only)
        print(best["name"], best["status"], (folder / "blueprint.txt").resolve())
    return 0


def entrypoint():
    try:
        return main()
    except (ValueError, RuntimeError, FileNotFoundError) as exc:
        print(str(exc), file=sys.stderr)
        return 2
