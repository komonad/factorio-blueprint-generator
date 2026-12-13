"""Paired transport microbenchmarks with separate throughput and timing checks."""

import json
from pathlib import Path
from random import Random
from statistics import mean, median

from fbg.board import BULK, STACK
from fbg.runtime import ROOT, Lab, digest, write_json

FIXTURES = {
    "direct-bulk": dict(kind=BULK, count=1),
    "dual-bulk": dict(kind=BULK, count=2),
    "direct-stack": dict(kind=STACK, count=1),
    "dual-stack": dict(kind=STACK, count=2),
    "belt-bulk": dict(kind=BULK, pick=BULK, belt=True),
    "belt-stack": dict(kind=STACK, pick=STACK, belt=True),
    "belt-mixed": dict(kind=STACK, pick=BULK, belt=True),
}


def statistics(log, start, ticks, profile):
    names = ["wholeUpdate", "entityUpdate", "transportLinesUpdate"]
    if profile:
        names += ["Inserter", "AssemblingMachine"]
    rows = []
    for line in log.splitlines():
        if line.startswith("tick,"):
            head = line.split(",")
            keys = [head.index(n) for n in names]
        elif line.startswith("t") and line.partition(",")[0][1:].isdigit():
            t = int(line[1:].partition(",")[0])
            if start <= t < start + ticks:
                fields = line.split(",")
                rows.append([int(fields[i]) / 1e3 for i in keys])
    if len(rows) != ticks:
        raise ValueError(f"missing timings {len(rows)} / {ticks}")
    return {
        n: dict(mean_us=mean(v), median_us=median(v), p95_us=sorted(v)[int(0.95 * ticks)])
        for n, v in zip(names, zip(*rows), strict=True)
    }


def sample(lab, method, high, profile, *, side=24, start=720, ticks=1800):
    source = Path(__file__).with_suffix(".lua")
    (lab.mod / "control.lua").write_text(source.read_text(encoding="utf-8"), encoding="utf-8")
    cfg = dict(FIXTURES[method], high=high, side=side, start=start, ticks=ticks)
    (lab.mod / "cases.lua").write_text("return " + json.dumps(json.dumps(cfg)), encoding="ascii")
    save = lab.root / "empty.zip"
    if not save.exists():
        lab.command("create", "--create", save, "--map-gen-seed", 1907)
    counters = lab.output / "throughput.json"
    counters.unlink(missing_ok=True)
    which = "all" if profile else "wholeUpdate,entityUpdate,transportLinesUpdate"
    log = lab.command(
        "profile" if profile else "sample",
        "--benchmark",
        save,
        "--benchmark-ticks",
        start + ticks + 2,
        "--benchmark-verbose",
        which,
    )
    r = json.loads(counters.read_text(encoding="utf-8"))
    return dict(
        method=method,
        high=high,
        profile=profile,
        throughput=r,
        timing=statistics(log, start, ticks, profile),
        ticks=ticks,
    )


def run(*, repeats=4, side=24, ticks=1800, profiles=1):
    if min(repeats, profiles, ticks, side) < 1:
        raise ValueError("positive repetition counts, durations and fixture sizes required")
    lab = Lab("ups")
    path = ROOT / "results/perf.json"
    out = dict(
        control_sha256=digest(Path(__file__).with_suffix(".lua")),
        side=side,
        repeats=repeats,
        ticks=ticks,
        fixtures=FIXTURES,
        samples=[],
        summary=[],
    )
    rng = Random(19)
    order = [(name, high) for name in FIXTURES for high in (False, True)]
    out.update(repeats=repeats, profiles=profiles, dependencies=lab.mods)
    for i in range(repeats + profiles):
        if i % 2 == 0:
            rng.shuffle(order)
        else:
            order.reverse()
        for method, high in order:
            a = sample(lab, method, high, i >= repeats, side=side, ticks=ticks)
            print(
                i,
                method,
                high,
                round(a["throughput"]["mean"], 3),
                round(a["timing"]["wholeUpdate"]["mean_us"], 2),
                flush=True,
            )
            out["samples"].append(a)
            write_json(lab.root / "samples.json", out)
    for method, high in sorted(order):
        group = [a for a in out["samples"] if a["method"] == method and a["high"] == high]
        rates = [a["throughput"]["mean"] for a in group]
        whole = [a["timing"]["wholeUpdate"]["mean_us"] for a in group if not a["profile"]]
        loaded = median(rates) / group[0]["throughput"]["capacity"]
        out["summary"].append(
            dict(
                method=method,
                high=high,
                rate=median(rates),
                utilization=loaded,
                equal_output=loaded > 0.997,
                tick_us=median(whole),
                low=min(whole),
                high_us=max(whole),
                inserter_us=median(a["timing"]["Inserter"]["mean_us"] for a in group if a["profile"]),
                transport_us=median(
                    a["timing"]["transportLinesUpdate"]["mean_us"] for a in group if not a["profile"]
                ),
            )
        )
    write_json(path, out)
    return out


def compare(folders, dest, *, repeats=4, seconds=65, warmup=345, job="timing", profiles=1):
    """Measure each exchange string on its own empty map without per-tick observers."""
    from hashlib import sha256

    from fbg.board import decode
    from fbg.planning.model import REC
    from fbg.routing.interface import check_edge
    from fbg.validation.simulation import CONTROL, spec

    lab = Lab(job)
    (lab.mod / "control.lua").write_text(CONTROL.read_text(encoding="utf-8"), encoding="utf-8")
    cases = {}
    levels = None
    demands = None
    refs = {}
    for p in map(Path, folders):
        prev = json.loads((p / "validation.json").read_text(encoding="utf-8"))
        (c,) = prev["cases"]
        text = (p / "blueprint.txt").read_text(encoding="utf-8").strip()
        if not c["passed"] or sha256(text.encode()).hexdigest() != c["blueprint_sha256"]:
            raise ValueError(f"unverified blueprint {p}")
        if p.name in cases:
            raise ValueError(f"duplicate design name {p.name}")
        check_edge(decode(text)["blueprint"]["entities"])
        targets = [(v["name"], v["target"]) for v in c["outputs"]]
        if levels is None:
            levels = prev["levels"]
            demands = sorted(targets)
        elif levels != prev["levels"] or demands != sorted(targets):
            raise ValueError("research and targets must match")
        surface = c.get("surface", "nauvis")
        if cases and next(iter(cases.values()))["surface"] != surface:
            raise ValueError("all layouts must use the same surface")
        cases[p.name] = spec(p.name, text, targets, surface=surface)
        cases[p.name]["clean_edges"] = True
        refs[p.name] = c["blueprint_sha256"]
    save = lab.root / "empty.zip"
    samples = []
    rng = Random(13)
    order = list(cases)
    start, ticks = warmup * 60, seconds * 60
    out = dict(
        warmup=warmup,
        seconds=seconds,
        blueprints=refs,
        control_sha256=digest(CONTROL),
        surface=surface,
        levels=levels,
        demands=demands,
        samples=samples,
        summary={},
    )
    materials = sorted({item for rec in REC.values() for k in ("inputs", "outputs") for item in rec[k]})
    if min(repeats, profiles, seconds, warmup) < 1:
        raise ValueError("positive repetition count and timing windows required")
    out.update(repeats=repeats, profiles=profiles, dependencies=lab.mods)
    for i in range(repeats + profiles):
        if i % 2:
            order.reverse()
        else:
            rng.shuffle(order)
        profile = i >= repeats
        for name in order:
            cfg = dict(
                cases=[cases[name]],
                warmup=warmup,
                seconds=seconds,
                timing=True,
                materials=materials,
                levels=levels,
            )
            (lab.mod / "cases.lua").write_text("return " + json.dumps(json.dumps(cfg)), encoding="ascii")
            if not save.exists():
                lab.command("create", "--create", save, "--map-gen-seed", 1907)
            counters = lab.output / "timing.json"
            counters.unlink(missing_ok=True)
            which = "all" if profile else "wholeUpdate,entityUpdate,transportLinesUpdate"
            log = lab.command(
                "factory",
                "--benchmark",
                save,
                "--benchmark-ticks",
                start + ticks + 2,
                "--benchmark-verbose",
                which,
            )
            timing = statistics(log, start + 1, ticks, profile)
            stats = json.loads(counters.read_text(encoding="utf-8"))
            if any(stats.get("errors", [])):
                raise ValueError(f"benchmark assembly failed for {name}: {stats['errors']}")
            out["version"] = stats["version"]
            samples.append(
                dict(name=name, block=i, profile=profile, rates=stats["rates"][0], timing=timing)
            )
            print(i, name, round(timing["wholeUpdate"]["mean_us"], 2), flush=True)
            write_json(lab.root / "partial.json", out)
    for name in cases:
        group = [s for s in samples if s["name"] == name]
        whole = [s["timing"]["wholeUpdate"]["mean_us"] for s in group if not s["profile"]]

        def center(key, profile=False, field="mean_us"):
            return median(s["timing"][key][field] for s in group if s["profile"] == profile)

        out["summary"][name] = dict(
            tick_us=median(whole),
            min_us=min(whole),
            max_us=max(whole),
            p95_us=center("wholeUpdate", field="p95_us"),
            entity_us=center("entityUpdate"),
            inserter_us=center("Inserter", True),
            machine_us=center("AssemblingMachine", True),
            transport_us=center("transportLinesUpdate"),
            produced_s={k: median(s["rates"][k] for s in group) for k in group[0]["rates"]},
        )
    write_json(dest, out)
    return out


if __name__ == "__main__":
    run()
