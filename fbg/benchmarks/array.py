"""Compare repeated production lines on a shared surface with probes outside timed windows."""

from __future__ import annotations

import json
from collections import Counter
from hashlib import sha256
from pathlib import Path
from random import Random
from statistics import mean, median

from fbg.benchmarks.timing import statistics
from fbg.board import decode
from fbg.routing.interface import check_edge
from fbg.runtime import Lab, digest, write_json
from fbg.validation.simulation import CONTROL, check_environment, spec
from fbg.validation.throughput import buffer_failures, failures, meter_failures


def load(folder):
    p = Path(folder)
    verified = json.loads((p / "validation.json").read_text(encoding="utf8"))
    (c,) = verified["cases"]
    text = (p / "blueprint.txt").read_text(encoding="utf8").strip()
    check_edge(decode(text)["blueprint"]["entities"])
    signature = sha256(text.encode()).hexdigest()
    if not c["passed"] or c["errors"] or signature != c["blueprint_sha256"]:
        raise ValueError(f"unverified blueprint {folder}")
    targets = [(o["name"], o["target"]) for o in c["outputs"]]
    data = spec(p.name, text, targets, surface=c.get("surface", "nauvis"))
    data["clean_edges"] = True
    data["guards"] = c.get("buffer_assignments", [])
    return data, signature, verified["levels"], sorted(targets)


def observation_s(cfg):
    """Legacy reports interleave probes and timing. Consecutive reports record one full series."""
    return cfg.get("consecutive_s", cfg["check"] // 60 * (cfg["rounds"] + 1))


def schedule(cfg, warmup):
    measure = cfg["timed"]
    if cfg.get("consecutive_s"):
        # Meter all outlets first. Leave a second for writing the diagnostic snapshot.
        end = cfg["consecutive_s"] * 60
        first = warmup * 60 + end + 60
        ticks = first + cfg["rounds"] * measure + 1
        actual = dict(cfg, rounds=0, check=end, timed=ticks)
        return actual, ticks, [first + k * measure for k in range(cfg["rounds"])]
    period = measure + cfg["check"] + 1
    ticks = warmup * 60 + cfg["rounds"] * period + cfg["check"] + 2
    return cfg, ticks, [warmup * 60 + k * period + cfg["check"] + 1 for k in range(cfg["rounds"])]


def evaluate(report, settings, specimen):
    """A missing, underperforming or extra plot disqualifies the run."""
    count = settings["cols"] * settings["rows"] if specimen else 0
    if len(report["plots"]) != count:
        raise ValueError("missing array plots")
    targets = Counter((a["name"], a["rate"]) for a in specimen["sinks"]) if specimen else Counter()
    sample_count = observation_s(settings)
    if "consecutive_s" in settings and report.get("elapsed") != sample_count * 60:
        raise ValueError("incorrect duration of consecutive outlet measurements")
    positions = set()
    missing = 0
    defects = []
    guard_errors = []
    meter_errors = []
    minimum = {}
    maximum = {}
    total = 0
    for i, p in enumerate(report["plots"]):
        if p["errors"] or p["entities"] != specimen["entities"] or p["modules"] != specimen["modules"]:
            raise ValueError(f"invalid plot {i}: {p['errors']}")
        check_environment(specimen, p)
        if specimen.get("heating"):
            from fbg.placement.heating import verify_record

            verify_record(specimen["surface"], specimen["heating"], p.get("heating"), sample_count)
        for fault in buffer_failures(specimen.get("guards", []), p.get("buffer_checks", []), sample_count):
            guard_errors.append(dict(plot=i + 1, **fault))
        if specimen.get("regulators"):
            windows = 1 if "consecutive_s" in settings else settings["rounds"] + 1
            for fault in meter_failures(specimen, p, sample_count, windows):
                meter_errors.append(dict(plot=i + 1, **fault))
        positions.add((p["x"], p["y"]))
        if Counter((o["item"], o["target"]) for o in p["outputs"]) != targets:
            raise ValueError("missing array outlet")
        for row in p["outputs"]:
            data = row["samples"]
            if len(data) != sample_count or any(type(v) is not int or v < 0 for v in data):
                raise ValueError("incomplete throughput samples")
            item = row["item"]
            target = row["target"]
            minimum[item] = min(*data, minimum.get(item, max(data)))
            maximum[item] = max(*data, maximum.get(item, min(data)))
            n = failures(data, target, settings.get("strict", False), item=item)
            if n:
                defects.append(dict(plot=i + 1, item=item, minimum=min(data), mean=mean(data), failures=n))
                missing += n
            total += len(data)
    if len(positions) != count:
        raise ValueError("duplicate plot coordinates")
    summary = dict(
        copies=count,
        outputs=count * sum(targets.values()),
        samples=total,
        failures=missing,
        minimum=minimum,
        maximum=maximum,
        defects=defects,
        passed=missing == 0 and not guard_errors and not meter_errors,
    )
    if specimen and specimen.get("regulators"):
        summary.update(metered_branches=count * len(specimen["regulators"]), meter_defects=meter_errors)
    if specimen and specimen.get("guards"):
        summary.update(guarded_consumers=count * len(specimen["guards"]), buffer_defects=guard_errors)
    return summary


def sample(lab, settings, levels, warmup, specimen, profile=False):
    measured_settings, ticks, indices = schedule(settings, warmup)
    cfg = dict(
        cases=[specimen] if specimen else [],
        array=measured_settings,
        levels=levels,
        warmup=warmup,
        materials=sorted({o["name"] for o in specimen["sinks"]}) if specimen else [],
    )
    (lab.mod / "control.lua").write_text(CONTROL.read_text(encoding="utf8"), encoding="utf8")
    (lab.mod / "cases.lua").write_text("return " + json.dumps(json.dumps(cfg)), encoding="ascii")
    save = lab.root / "empty.zip"
    if not save.exists():
        lab.command("create", "--create", save, "--map-gen-seed", 1907)
    result = lab.output / "array.json"
    result.unlink(missing_ok=True)
    mode = "all" if profile else "wholeUpdate,entityUpdate,transportLinesUpdate"
    log = lab.command(
        "array", "--benchmark", save, "--benchmark-ticks", ticks, "--benchmark-verbose", mode, timeout=5400
    )
    report = json.loads(result.read_text(encoding="utf8"))
    quality = evaluate(report, settings, specimen)
    windows = [statistics(log, start, settings["timed"], profile) for start in indices]
    summary = {
        name: dict(
            mean_us=mean(w[name]["mean_us"] for w in windows),
            median_us=median(w[name]["mean_us"] for w in windows),
            min_us=min(w[name]["mean_us"] for w in windows),
            max_us=max(w[name]["mean_us"] for w in windows),
            p95_us=median(w[name]["p95_us"] for w in windows),
        )
        for name in windows[0]
    }
    return dict(
        validation=quality,
        timing=summary,
        windows=windows,
        produced_s=report["flows"],
        version=report["version"],
    )


def compare(
    folders,
    dest,
    *,
    cols=4,
    rows=8,
    dx=384,
    dy=224,
    warmup=665,
    rounds=8,
    seconds=15,
    check=5,
    job="array",
    repeats=1,
    profile=False,
    seed=21,
    baseline=True,
    validation=166,
):
    """Cold-start every array, validate continuous output, then benchmark without probes."""
    if not folders or min(cols, rows, dx, dy, warmup, rounds, seconds, check, repeats, validation) < 1:
        raise ValueError("a nonempty comparison requires positive dimensions and times")
    lab = Lab(job)
    settings = dict(
        cols=cols,
        rows=rows,
        dx=dx,
        dy=dy,
        rounds=rounds,
        timed=seconds * 60,
        check=check * 60,
        consecutive_s=validation,
    )
    cases = {}
    signatures = {}
    research = None
    for folder in folders:
        design, signature, levels, targets = load(folder)
        if research is None:
            research, goals = levels, targets
        if cases and next(iter(cases.values()))["surface"] != design["surface"]:
            raise ValueError("array test requires a common surface")
        if levels != research or targets != goals:
            raise ValueError("research or throughput targets differ")
        if design["width"] + 112 > dx or design["height"] + 112 > dy:
            raise ValueError("insufficient array spacing")
        if design["id"] in cases or design["id"] == "empty":
            raise ValueError("duplicate array name")
        cases[design["id"]] = design
        signatures[design["id"]] = signature
    rng = Random(seed)
    order = list(cases)
    if baseline:
        order.append("empty")
        cases["empty"] = None
    report = dict(
        array=settings,
        levels=research,
        surface=design["surface"],
        targets=goals,
        blueprints=signatures,
        warmup=warmup,
        control_sha256=digest(CONTROL),
        dependencies=lab.mods,
        profile=profile,
        runs=[],
        summary={},
    )
    for block in range(repeats):
        if block % 2:
            order.reverse()
        else:
            rng.shuffle(order)
        for name in order:
            print("benchmark", block, name, flush=True)
            r = sample(lab, settings, research, warmup, cases[name], profile)
            if not r["validation"]["passed"]:
                write_json(lab.root / (name + "-incomplete.json"), r)
                print(
                    name,
                    "output deficits",
                    r["validation"]["failures"],
                    "buffer faults",
                    len(r["validation"].get("buffer_defects", ())),
                    flush=True,
                )
            report["runs"].append(dict(name=name, block=block, **r))
            print(
                name,
                r["validation"]["samples"],
                round(r["timing"]["wholeUpdate"]["mean_us"], 3),
                flush=True,
            )
            write_json(lab.root / "partial.json", report)
            write_json(
                lab.root / f"{block}-{name}.json",
                json.loads((lab.output / "array.json").read_text(encoding="utf8")),
            )
    summary = report["summary"] = summarize(report)
    report["ranked"] = sorted(
        (name for name in signatures if summary[name]["passed"]), key=lambda n: summary[n]["tick_us"]
    )
    write_json(dest, report)
    return report


def summarize(report):
    """Reconstruct timing and qualification from the measured runs."""
    cfg = report["array"]
    cols, rows = cfg["cols"], cfg["rows"]
    signatures = report["blueprints"]
    counts = Counter((r["block"], r["name"]) for r in report["runs"])
    baseline = any(name == "empty" for _, name in counts)
    cases = [*signatures] + (["empty"] if baseline else [])
    blocks = sorted({k for k, n in counts})
    if (
        not blocks
        or len(counts) != len(blocks) * len(cases)
        or any(counts[k, n] != 1 for k in blocks for n in cases)
    ):
        raise ValueError("incomplete or duplicate array runs")
    summary = {}
    for name in cases:
        records = [r for r in report["runs"] if r["name"] == name]
        windows = [w["wholeUpdate"]["mean_us"] for r in records for w in r["windows"]]
        quality = [r["validation"] for r in records]
        for r, q in zip(records, quality, strict=True):
            copies = cols * rows if name != "empty" else 0
            samples = observation_s(cfg) * copies * len(report["targets"])
            if (
                q["copies"] != copies
                or q["samples"] != samples
                or q["outputs"] != copies * len(report["targets"])
                or q["passed"] != (q["failures"] == 0 and not q.get("buffer_defects"))
                or q["failures"] != sum(d["failures"] for d in q["defects"])
                or len(r["windows"]) != cfg["rounds"]
            ):
                raise ValueError(f"invalid array samples for {name}")
            for k in ("wholeUpdate", "entityUpdate", "transportLinesUpdate"):
                measured = mean(w[k]["mean_us"] for w in r["windows"])
                if measured < 0 or abs(measured - r["timing"][k]["mean_us"]) > 1e-6:
                    raise ValueError(f"invalid window mean for {name}")
        summary[name] = dict(
            passed=all(q["passed"] for q in quality),
            failures=sum(q["failures"] for q in quality),
            samples=sum(q["samples"] for q in quality),
            failed_copies=len(
                {d["plot"] for q in quality for d in (*q["defects"], *q.get("buffer_defects", ()))}
            ),
            tick_us=median(r["timing"]["wholeUpdate"]["mean_us"] for r in records),
            minimum_us=min(windows),
            maximum_us=max(windows),
            p95_us=median(r["timing"]["wholeUpdate"]["p95_us"] for r in records),
            entity_us=median(r["timing"]["entityUpdate"]["mean_us"] for r in records),
            transport_us=median(r["timing"]["transportLinesUpdate"]["mean_us"] for r in records),
        )
    continuous = report.get("continuous", {})
    if set(continuous) - set(signatures):
        raise ValueError("unmatched continuous data")
    for name in signatures:
        if name in continuous:
            from fbg.benchmarks.continuous import verify_window

            proof = continuous[name]
            conditions = proof["identity"]
            quality = proof["validation"]
            if (
                conditions["blueprint_sha256"] != signatures[name]
                or any(conditions[k] != report[k] for k in ("array", "levels", "warmup", "dependencies"))
                or any(r["version"] != proof["version"] for r in report["runs"] if r["name"] == name)
            ):
                raise ValueError(f"invalid continuous conditions for {name}")
            verify_window(
                quality, cfg, report["targets"], report["warmup"], quality["stop"] - report["warmup"]
            )
            summary[name]["continuous"] = quality
            summary[name]["passed"] &= quality["passed"]
        summary[name]["gross_per_copy_us"] = summary[name]["tick_us"] / (cols * rows)
        if baseline:
            summary[name]["net_per_copy_us"] = (summary[name]["tick_us"] - summary["empty"]["tick_us"]) / (
                cols * rows
            )
    return summary


def qualified(report):
    """Publish a self-contained subset of the runs for sustained output only."""
    summary = summarize(report)
    names = {n for n in report["blueprints"] if summary[n]["passed"]}
    if not names:
        raise ValueError("no array met its output target")
    subset = dict(report)
    subset["runs"] = [r for r in report["runs"] if r["name"] == "empty" or r["name"] in names]
    subset["blueprints"] = {n: h for n, h in report["blueprints"].items() if n in names}
    if "continuous" in subset:
        subset["continuous"] = {n: q for n, q in subset["continuous"].items() if n in names}
    subset["summary"] = summarize(subset)
    subset["ranked"] = sorted(names, key=lambda n: (summary[n]["tick_us"], n))
    return subset


def measurement(summary, cfg, warmup, signature, windows):
    """Keep the raw array and amortized cost in different units."""
    count = cfg["rows"] * cfg["cols"]
    return dict(
        sha256=signature,
        copies=count,
        warmup=warmup,
        window_s=cfg["timed"] / 60,
        consecutive_s=cfg.get("consecutive_s"),
        windows_us=windows,
        **summary,
    )


def display_result(timing, signature, validation):
    """Match the exchange, recipes, environment and targets before quoting timings."""
    name = next((k for k, v in timing["blueprints"].items() if v == signature), None)
    if name is None:
        raise ValueError("measurement does not cover this exchange")
    stats = summarize(timing)
    if stats != timing["summary"]:
        raise ValueError("performance summary differs from the measured windows")
    (case,) = validation["cases"]
    runs = [r for r in timing["runs"] if r["name"] == name]
    if (
        signature != case["blueprint_sha256"]
        or timing["levels"] != validation["levels"]
        or any(r["version"] != validation["version"] for r in runs)
        or sorted(map(tuple, timing["targets"]))
        != sorted((v["name"], v["target"]) for v in case["outputs"])
    ):
        raise ValueError("performance test uses different conditions")
    windows = [w["wholeUpdate"]["mean_us"] for r in runs for w in r["windows"]]
    result = measurement(stats[name], timing["array"], timing["warmup"], signature, windows)
    if "trial" in timing:
        if timing["trial"]["sha256"] != signature:
            raise ValueError("unmatched timing trial")
        result["trial"] = timing["trial"]
    return result


def annotate(folders, timing, *, repetitions=None):
    """Attach matched benchmark evidence to the corresponding standalone viewers."""
    from fbg.reports.render import viewer

    if repetitions:
        from fbg.benchmarks.repeat import matched, one

        stats = matched(repetitions, timing)
    for folder in map(Path, folders):
        name = folder.name
        if name not in timing["blueprints"]:
            continue
        subset = dict(
            timing,
            blueprints={name: timing["blueprints"][name]},
            runs=[r for r in timing["runs"] if r["name"] in (name, "empty")],
        )
        subset.pop("additional_baselines", None)
        if "continuous" in subset:
            subset["continuous"] = (
                {name: timing["continuous"][name]} if name in timing["continuous"] else {}
            )
        if repetitions:
            subset["trial"] = one(stats, name, timing["array"]["cols"] * timing["array"]["rows"])
        subset["summary"] = summarize(subset)
        subset["ranked"] = [name] if subset["summary"][name]["passed"] else []
        signature = sha256(
            (folder / "blueprint.txt").read_text(encoding="utf8").strip().encode()
        ).hexdigest()
        validation = json.loads((folder / "validation.json").read_text(encoding="utf8"))
        display_result(subset, signature, validation)
        write_json(folder / "performance.json", subset)
        viewer(folder)
