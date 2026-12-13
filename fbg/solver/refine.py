"""Apply a geometry pass to a verified exchange and repeat its production test."""

import json
import shutil
from dataclasses import asdict
from pathlib import Path

from fbg import objectives as goals
from fbg.board import decode, encode
from fbg.config import Job
from fbg.placement.poles import Grid
from fbg.reports.audit import audited, restore
from fbg.reports.metrics import observed, physical
from fbg.runtime import write_json
from fbg.search import deliver, finish_geometry, observe
from fbg.validation.simulation import spec


def refine(source, dest, job_name="refine"):
    source, dest = Path(source), Path(dest)
    if dest.exists() and (not dest.is_dir() or any(dest.iterdir())):
        raise ValueError("refinement needs a new or empty destination")
    parent = audited(source)

    def read(name):
        return json.loads((source / name).read_text(encoding="utf-8"))

    job = Job.read(source / ("replay.json" if (source / "replay.json").exists() else "request.json"))
    job.job = job_name
    plan, _ = job.plan()
    text = (source / "blueprint.txt").read_text(encoding="utf-8").strip()
    bp = decode(text)
    board = restore(text)
    finish_geometry(board, Grid.parse(job.power))
    bp["blueprint"].update(entities=board.entities, wires=board.wires)
    (old,) = read("validation.json")["cases"]
    targets = [(o["name"], o["target"]) for o in old["outputs"]]
    request = spec("refine", encode(bp), targets, surface=plan.surface)
    request.update(
        clean_edges=True,
        pipes=old["pipe_assignments"],
        guards=old["buffer_assignments"],
        meters=old["lanes"],
    )
    metrics = physical(board, plan, job.build_prices, job.input_prices)
    goals.enforce(job.constraints, metrics, plan)
    report = observe(job, request, plan, job.seconds)
    from fbg.validation.replicas import retest

    retest(job, request, report)
    (result,) = report["cases"]
    if not result["passed"]:
        raise ValueError(f"refined layout failed production checks: {result['errors']}")
    metrics.update(observed(result, job.seconds, plan, job.input_prices))
    if job.copies > 1:
        from fbg.validation.replicas import measured

        speed = measured(report["replicas"], result["blueprint_sha256"])
        metrics.update(tick_us=speed["tick_us"], gross_per_copy_us=speed["gross_per_copy_us"])
    goals.enforce(job.constraints, metrics, plan)
    summary = read("manifest.json")
    row = summary["candidate"]
    metrics["buffered_hands"] = parent["metrics"]["buffered_hands"]
    buffers = row["tests"][-1]["buffers"]
    lanes = [dict(item=o["name"], rate=o["rate"], misses=o["lane_short"]) for o in result["outputs"]]
    row.update(
        metrics=metrics,
        tests=[
            dict(
                seconds=job.seconds,
                passed=True,
                buffers=buffers,
                lanes=lanes,
                blueprint_sha256=result["blueprint_sha256"],
                errors=[],
            )
        ],
    )
    if "replicas" in report:
        row["tests"][0]["replicas"] = report["replicas"]["validation"]
    summary["routing"].update(surface=board.tags["surface"], regularity=board.tags["regularity"])
    origin = dict(
        operation="regularize",
        source=source.name,
        source_sha256=parent["sha256"],
        result_sha256=result["blueprint_sha256"],
    )
    summary["origin"] = origin
    write_json(dest / "replay.json", asdict(job))
    write_json(dest / "goals.json", job.goals())
    write_json(dest / "trials.json", [row])
    write_json(dest / "origin.json", origin)
    for name in ("request.json", "plan.json"):
        if (source / name).is_file():
            shutil.copyfile(source / name, dest / name)
    deliver(dest, request, summary, report)
    audited(dest)
    return dict(origin=origin, changes=board.tags["regularity"], surface=board.tags["surface"])
