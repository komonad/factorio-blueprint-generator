"""Qualify a layout at multiple world positions and retain local shortage evidence."""

import json
from collections import Counter
from hashlib import sha256
from math import ceil

from fbg.benchmarks.array import evaluate, sample
from fbg.runtime import Lab, write_json
from fbg.solver.diagnose import plots


def summary(validation):
    """Keep single-layout outlet rates distinct from replica minima."""
    ranges = ", ".join(
        f"{k} {v:.6g}..{validation['maximum'][k]:.6g}/s" for k, v in sorted(validation["minimum"].items())
    )
    buffers = ""
    if n := validation.get("guarded_consumers"):
        buffers = f", {n} guarded consumers, {len(validation['buffer_defects'])} buffer faults"
    if n := validation.get("metered_branches"):
        buffers += f", {n} metered branches, {len(validation['meter_defects'])} quota faults"
    return (
        f"{validation['copies']} copies, {validation['outputs']} outlets, "
        f"{validation['samples']} samples, {validation['failures']} misses{buffers} | {ranges}"
    )


def settings(copies, specimen, strict=False):
    columns = next(n for n in range(min(4, copies), 0, -1) if copies % n == 0)
    return dict(
        cols=columns,
        rows=copies // columns,
        dx=max(384, 32 * ceil((specimen["width"] + 112) / 32)),
        dy=max(224, 32 * ceil((specimen["height"] + 112) / 32)),
        rounds=8,
        timed=900,
        check=300,
        diagnose=True,
        strict=strict,
    )


def analyze(g, specimen, case, report, cfg):
    result = evaluate(report, cfg, specimen)
    signature = sha256(specimen["text"].encode()).hexdigest()
    if signature != case["blueprint_sha256"]:
        raise ValueError("replica check requires an identical single layout")
    proof = dict(
        blueprint_sha256=signature,
        surface=specimen.get("surface", "nauvis"),
        settings=cfg,
        validation=result,
        elapsed=report["elapsed"],
        plots=[{k: v for k, v in p.items() if k != "machines"} for p in report["plots"]],
    )
    if result["passed"] or g is None:
        return proof, None, None
    bad = {r["plot"] for r in result["defects"]}
    bad.update(r["plot"] for r in result.get("buffer_defects", ()))
    bad.update(r["plot"] for r in result.get("meter_defects", ()))
    rows = [
        (info, snapshot)
        for info, snapshot in plots(g, report, case, strict=cfg.get("strict", False), failed=bad)
    ]
    if not rows:
        raise ValueError("replica deficit has no diagnostic snapshot")
    proof["evidence"] = [p for p, _ in rows]
    frequency = Counter((t["output"], t["item"]) for p, _ in rows for t in p["diagnosis"]["shortages"])

    def relevance(row):
        diag = row[0]["diagnosis"]
        causes = diag["shortages"]
        return (
            max((frequency[v["output"], v["item"]] for v in causes), default=0),
            sum(t["target"] - t["rate"] for t in diag["outlets"]),
        )

    best, snapshot = max(rows, key=relevance)
    return proof, best["diagnosis"], snapshot


def measured(proof, signature):
    """Recompute per-copy performance from the same windows as the output audit."""
    if proof["blueprint_sha256"] != signature:
        raise ValueError("replica mismatch")
    cfg = proof["settings"]
    raw = proof.get("benchmark")
    quality = proof["validation"]
    if not raw:
        return dict(
            sha256=signature,
            copies=quality["copies"],
            samples=quality["samples"],
            failures=quality["failures"],
            passed=quality["passed"],
        )
    from fbg.benchmarks.array import measurement, summarize

    count = cfg["cols"] * cfg["rows"]
    targets = range(quality["outputs"] // count)
    run = dict(name="layout", block=0, validation=quality, windows=raw["windows"], timing=raw["timing"])
    source = dict(blueprints={"layout": signature}, array=cfg, runs=[run], targets=targets)
    stats = summarize(source)["layout"]
    return measurement(
        stats, cfg, raw["warmup"], signature, [w["wholeUpdate"]["mean_us"] for w in run["windows"]]
    )


def collect(job, specimen, case, graph=None):
    lab = Lab(job.job + "-replicas")
    cfg = settings(job.copies, specimen, job.strict)
    cfg["consecutive_s"] = max(job.seconds, 166)
    benchmark = sample(lab, cfg, job.levels, job.warmup, specimen)
    raw = json.loads((lab.output / "array.json").read_text(encoding="utf8"))
    proof, problem, snapshot = analyze(graph, specimen, case, raw, cfg)
    proof["benchmark"] = dict(warmup=job.warmup, windows=benchmark["windows"], timing=benchmark["timing"])
    write_json(lab.root / "qualification.json", proof)
    return proof, problem, snapshot


def qualify(job, g, specimen, case):
    return collect(job, specimen, case, g)


def retest(job, specimen, report):
    (case,) = report["cases"]
    if job.copies > 1 and case["passed"]:
        proof, _, _ = collect(job, specimen, case)
        report["replicas"] = proof
        if not proof["validation"]["passed"]:
            case.update(single_passed=True, passed=False)


def verify(job, proof, specimen, signature):
    if not proof or signature != proof.get("blueprint_sha256"):
        raise ValueError("missing or stale replication evidence")
    cfg = settings(job.copies, specimen, job.strict)
    if "consecutive_s" in proof["settings"]:
        cfg["consecutive_s"] = max(job.seconds, 166)
    if proof.get("surface", "nauvis") != specimen.get("surface", "nauvis"):
        raise ValueError("replica surface differs from the specimen")
    if proof["settings"] != cfg:
        raise ValueError("replication settings do not match request")
    samples = evaluate(proof, cfg, specimen)
    if samples != proof["validation"] or not samples["passed"]:
        raise ValueError("replication evidence fails throughput checks")
    if "benchmark" in proof:
        if proof["benchmark"]["warmup"] != job.warmup:
            raise ValueError("replication warmup differs from request")
        measured(proof, signature)
