"""Interleaved warm-state benchmarks with identical-save controls."""

from __future__ import annotations

import json
from datetime import datetime, timezone
from math import ceil, comb, exp, isfinite, log
from pathlib import Path
from random import Random
from statistics import mean, median

from fbg.benchmarks import checkpoint
from fbg.benchmarks.array import load
from fbg.benchmarks.timing import statistics
from fbg.runtime import digest, write_json


def orders(names, count, seed):
    """Permute a Williams design. Each full even square balances positions and predecessors."""
    rng = Random(seed)
    labels = list(names)
    n = len(labels)
    if not n or len(set(labels)) != n or count <= 0:
        raise ValueError("invalid benchmark labels or repetitions")
    result = []
    first = [(i + 1) // 2 if i % 2 else -i // 2 for i in range(n)]
    while len(result) < count:
        rng.shuffle(labels)
        rows = [[labels[(i + j) % n] for i in first] for j in range(n)]
        if n % 2:
            rows.extend([r[::-1] for r in rows])
        rng.shuffle(rows)
        result.extend(rows)
    return result[:count]


def bounds(values, family=1):
    """Two-sided order-statistic interval for a paired median, Bonferroni adjusted."""
    n = len(values)
    seq = sorted(values)
    tail = 0.0
    best = None
    for i in range((n + 1) // 2):
        tail += comb(n, i) / 2**n
        if 2 * tail * family > 0.05:
            break
        best = dict(low=seq[i], high=seq[-1 - i], confidence=1 - 2 * tail)
    return best


def ratio(x):
    return 100 * (exp(x) - 1)


def pairs(data, controls):
    """Each process contributes one mean. A control reloads its partner's identical save."""
    names = [n for n in data if n not in controls]
    if len({len(row) for row in data.values()}) != 1:
        raise ValueError("incomplete timing blocks")
    n = len(data[names[0]])
    if not n or any(not isfinite(x) or x <= 0 for row in data.values() for x in row):
        raise ValueError("invalid measurements")
    family = max(1, comb(len(names), 2))

    def differences(a, b):
        return [log(x / y) for x, y in zip(data[a], data[b], strict=True)]

    same = sorted(abs(t) for a, b in controls.items() for t in differences(a, b))
    noise = same[ceil(0.9 * len(same)) - 1] if same else None
    comparisons = {}

    def compare(a, b):
        seq = differences(a, b)
        offset = median(seq)
        ci = bounds(seq, family)
        verdict = "inconclusive"
        if ci and noise is not None and a not in controls:
            if ci["high"] < -noise:
                verdict = "faster"
            elif ci["low"] > noise:
                verdict = "slower"
        outcome = dict(
            rounds=n,
            delta_pct=ratio(offset),
            wins=sum(x < 0 for x in seq),
            losses=sum(x > 0 for x in seq),
            verdict=verdict,
            interval=None,
        )
        if ci:
            outcome["interval"] = dict(
                low_pct=ratio(ci["low"]), high_pct=ratio(ci["high"]), confidence=ci["confidence"]
            )
        return outcome

    for a in names:
        comparisons[a] = {b: compare(a, b) for b in names if a != b}
    for a, b in controls.items():
        comparisons[a] = {b: compare(a, b)}
    return dict(
        noise_pct=ratio(noise) if noise is not None else None,
        control_samples=len(same),
        median_noise_pct=ratio(median(same)) if same else None,
        comparisons=comparisons,
        family=family,
    )


def summarize(report):
    c = report["design"]
    dumps = report["snapshots"]
    labels = c["labels"]
    controls = c["controls"]
    names = [n for n in labels if n not in controls]
    if (
        set(names) != set(dumps)
        or set(controls) - set(labels)
        or set(controls.values()) - set(names)
        or len(set(labels)) != len(labels)
    ):
        raise ValueError("unknown controls or candidates")
    for n in names:
        v = dumps[n]
        i = v["identity"]
        if i.get("surface", "nauvis") != c.get("surface", "nauvis"):
            raise ValueError("inconsistent snapshot surface")
        for k in ("warmup", "levels", "array", "dependencies", "engine_sha256", "control_sha256"):
            if i[k] != c[k]:
                raise ValueError(f"mismatched timing setup {k} for {n}")
        q = v["validation"]
        from fbg.benchmarks.continuous import verify_window

        verify_window(q, c["array"], c["targets"], c["warmup"], c["validation_s"])
        if not q["passed"]:
            raise ValueError(f"failed continuous output for {n}")
        if v["version"] != c["version"]:
            raise ValueError("different game versions")

    def collect(profile):
        total = c["profiles" if profile else "repeats"]
        if not total:
            return {}
        runs = [v for v in report["runs"] if v["profile"] == profile]
        if len(runs) != total * len(labels):
            raise ValueError("missing timing runs")
        schedule = orders(labels, total, c["seed"] + int(profile))
        result = {n: [] for n in labels}
        for i, r in enumerate(runs):
            block, position = divmod(i, len(labels))
            n = schedule[block][position]
            if (
                r["name"] != n
                or r["block"] != block
                or r["position"] != position
                or r["save"] != dumps[controls.get(n, n)]["save"]
            ):
                raise ValueError("timing order or save mismatch")
            if len(r["windows"]) != c["windows"]:
                raise ValueError("invalid number of time windows")
            fields = ["wholeUpdate", "entityUpdate", "transportLinesUpdate"]
            if profile:
                fields.extend(("Inserter", "AssemblingMachine"))
            for key in fields:
                values = [w[key]["mean_us"] for w in r["windows"]]
                if any(x < 0 or not isfinite(x) for x in values):
                    raise ValueError("invalid time window")
                if abs(mean(values) - r["timing"][key]["mean_us"]) > 1e-6:
                    raise ValueError(f"window mean mismatch for {n}")
            result[n].append(r["timing"])
        return result

    normal = collect(False)
    profiles = collect(True)
    values = {name: [r["wholeUpdate"]["mean_us"] for r in rows] for name, rows in normal.items()}
    out = pairs(values, controls)
    out.update(
        controls=controls,
        rounds=c["repeats"],
        profiles=c["profiles"],
        seconds=c["seconds"],
        discard=c["discard"],
        seed=c["seed"],
        summary={},
    )
    for name, seq in values.items():

        def typical(key, field="mean_us"):
            return median(row[key][field] for row in normal[name])

        out["summary"][name] = dict(
            sha256=dumps[controls.get(name, name)]["identity"]["blueprint_sha256"],
            tick_us=median(seq),
            minimum_us=min(seq),
            maximum_us=max(seq),
            means_us=seq,
            mad_us=median(abs(x - median(seq)) for x in seq),
            p95_us=typical("wholeUpdate", "p95_us"),
            entity_us=typical("entityUpdate"),
            transport_us=typical("transportLinesUpdate"),
            profile={k: median(w[k]["mean_us"] for w in profiles[name]) for k in profiles[name][0]}
            if profiles
            else {},
        )
    return out


def prepare(
    folders, *, settings, controls, job, warmup, validation, seconds, discard, repeats, profiles, seed
):
    """Validate all independent saves before starting the first timed process."""
    if (
        min(seconds, discard, validation, repeats, settings["cols"], settings["rows"]) < 1
        or warmup < 2
        or profiles < 0
        or validation < seconds + discard
    ):
        raise ValueError("invalid timing or validation duration")
    cases = {}
    for folder in folders:
        spec, sig, levels, targets = load(folder)
        name = spec["id"]
        if name in cases or name.endswith("-control"):
            raise ValueError("duplicate or reserved benchmark label")
        if not cases:
            tech, goals, surface = levels, targets, spec["surface"]
        if spec["surface"] != surface:
            raise ValueError("repeated trials require a common surface")
        if levels != tech or targets != goals:
            raise ValueError("research or throughput targets differ")
        cases[name] = Path(folder)
    if not cases:
        raise ValueError("no benchmark candidates")
    aliases = {v + "-control": v for v in (controls or [next(iter(cases))])}
    if set(aliases.values()) - set(cases):
        raise ValueError("a control needs an existing candidate")
    slots = {}
    snapshots = {}
    for n, folder in cases.items():
        slot = slots[n] = checkpoint.stage(folder, settings, warmup=warmup, prefix=job)
        root = slot[0].root
        proof = root / "production.json"
        snapshot = json.loads((root / "snapshot.json").read_bytes())
        v = json.loads(proof.read_bytes()) if proof.is_file() else {}
        q = v.get("validation", {})
        if (
            not all(v.get(k) == value for k, value in snapshot.items())
            or q.get("start") != warmup
            or q.get("stop") != warmup + validation
        ):
            v = checkpoint.run(slot, seconds=validation)
        from fbg.benchmarks.continuous import verify_window

        verify_window(v["validation"], settings, goals, warmup, validation)
        if not v["validation"]["passed"]:
            raise ValueError(f"{n} fails the continuous output check, see {proof}")
        snapshots[n] = v
    initial = next(iter(snapshots.values()))
    design = {k: v for k, v in initial["identity"].items() if k != "blueprint_sha256"}
    design.update(
        targets=[list(z) for z in goals],
        version=initial["version"],
        controls=aliases,
        labels=[*cases, *aliases],
        profiles=profiles,
        discard=discard,
        repeats=repeats,
        seconds=seconds,
        seed=seed,
        validation_s=validation,
        windows=next(i for i in (3, 2, 1) if seconds % i == 0),
    )
    return slots, dict(design=design, snapshots=snapshots, runs=[])


def measure(slot, design, profile):
    fields = "all" if profile else "wholeUpdate,entityUpdate,transportLinesUpdate"
    logtext = checkpoint.run(slot, seconds=design["discard"] + design["seconds"], profile=fields)
    start = 60 * design["discard"]
    ticks = 60 * design["seconds"]
    summary = statistics(logtext, start, ticks, profile)
    length = ticks // design["windows"]
    split = [statistics(logtext, at, length, profile) for at in range(start, start + ticks, length)]
    return dict(windows=split, timing=summary)


def atomic(path, obj):
    tmp = path.with_name(path.name + ".new")
    write_json(tmp, obj)
    tmp.replace(path)


def compare(
    folders,
    dest,
    *,
    controls=(),
    job="ready",
    warmup=665,
    validation=166,
    seconds=30,
    discard=6,
    repeats=24,
    profiles=3,
    seed=3167,
    settings=None,
    resume=False,
):
    if settings is None:
        settings = dict(cols=4, rows=8, dx=384, dy=224, rounds=8, timed=900, check=300)
    slots, report = prepare(
        folders,
        settings=settings,
        controls=controls,
        job=job,
        warmup=warmup,
        validation=validation,
        seconds=seconds,
        discard=discard,
        repeats=repeats,
        profiles=profiles,
        seed=seed,
    )
    c = report["design"]
    dest = Path(dest)
    partial = dest.with_name(dest.name + ".partial")
    if resume and partial.exists():
        prev = json.loads(partial.read_bytes())
        if prev["design"] != c or prev["snapshots"] != report["snapshots"]:
            raise ValueError("benchmark conditions changed since interruption")
        report["runs"] = prev["runs"]
    done = len(report["runs"])
    index = 0
    for profile, count in ((False, repeats), (True, profiles)):
        if not count:
            continue
        for block, names in enumerate(orders(c["labels"], count, seed + int(profile))):
            for pos, n in enumerate(names):
                actual = c["controls"].get(n, n)
                snap = report["snapshots"][actual]
                identity = dict(name=n, block=block, position=pos, profile=profile, save=snap["save"])
                if index < done:
                    old = report["runs"][index]
                    if any(old[k] != value for k, value in identity.items()):
                        raise ValueError("invalid previous timing sequence")
                else:
                    slot = slots[actual]
                    if digest(slot[-1]) != snap["save"]:
                        raise ValueError("warm snapshot changed during benchmark")
                    started = datetime.now(timezone.utc).isoformat(timespec="seconds")
                    row = measure(slot, c, profile)
                    report["runs"].append(dict(**identity, started=started, **row))
                    atomic(partial, report)
                    print(
                        "profile" if profile else "normal",
                        block + 1,
                        n,
                        round(row["timing"]["wholeUpdate"]["mean_us"], 2),
                        flush=True,
                    )
                index += 1
    report["summary"] = summarize(report)
    atomic(dest, report)
    partial.unlink(missing_ok=True)
    return report


def matched(report, timing):
    """Validate associations against the independent array test before publishing timings."""
    c = report["design"]
    if c.get("surface", "nauvis") != timing.get("surface", "nauvis"):
        raise ValueError("incompatible timing surface")
    for key in ("cols", "rows", "dx", "dy"):
        if c["array"][key] != timing["array"][key]:
            raise ValueError("incompatible timing comparison array")
    for key in ("levels", "warmup", "dependencies"):
        if c[key] != timing[key]:
            raise ValueError(f"incompatible timing comparison {key}")
    if sorted(map(tuple, c["targets"])) != sorted(map(tuple, timing["targets"])):
        raise ValueError("incompatible timing targets")
    stats = summarize(report)
    if stats != report.get("summary"):
        raise ValueError("timing summary differs from repeated measurements")
    for name, sig in timing["blueprints"].items():
        if (
            name not in report["snapshots"]
            or stats["summary"][name]["sha256"] != sig
            or any(r["version"] != c["version"] for r in timing["runs"] if r["name"] == name)
        ):
            raise ValueError(f"unmatched repeated measurement for {name}")
    return stats


def one(stats, name, copies):
    row = stats["summary"][name].copy()
    row.update(
        rounds=stats["rounds"],
        profiles=stats["profiles"],
        seconds=stats["seconds"],
        noise_pct=stats["noise_pct"],
        gross_per_copy_us=row["tick_us"] / copies,
    )
    return row
