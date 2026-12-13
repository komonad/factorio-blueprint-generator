"""Throughput-checked timing of repeated lane junctions in an isolated game."""

from __future__ import annotations

import json
from math import ceil, sqrt
from pathlib import Path
from random import Random
from statistics import median

from fbg.benchmarks.timing import statistics
from fbg.board import Board, E, N, S, encode
from fbg.planning.model import BELT_CAPACITY
from fbg.runtime import ROOT, Lab, digest, write_json

STYLES = ("single", "parallel", "two-way", "side", "merge", "fork")


def fixture(style, count):
    """Parallel and two-way use two saturated lines. Side and merge use two inputs and one drain."""
    if style not in STYLES or count < 1:
        raise ValueError("unknown junction or invalid count")
    b = Board()
    cols = ceil(sqrt(count * 5 / 12))
    for i in range(count):
        x, y = (i % cols) * 12, (i // cols) * 5
        inputs = (-1, 1) if style == "side" else (0,) if style in ("single", "fork") else (0, 1)
        outputs = (0,) if style in ("single", "merge", "side") else (0, 1)
        for dy in inputs:
            b.source(x, y + dy, "iron-plate")
            b.path((x + 1, y + dy), (x + 5, y + dy))
        if style in ("two-way", "merge", "fork"):
            b.add("turbo-splitter", x + 5, y + 1, E)
        elif style == "side":
            b.belt(x + 5, y - 1, S)
            b.belt(x + 5, y + 1, N)
            b.belt(x + 5, y)
        else:
            for dy in inputs:
                b.belt(x + 5, y + dy)
        for dy in outputs:
            b.path((x + 6, y + dy), (x + 9, y + dy))
            b.sink(x + 9, y + dy, "iron-plate")
    m = b.metrics()
    return dict(
        text=encode(b.blueprint("Transport " + style)),
        width=m["width"],
        height=m["height"],
        entities=len(b.entities),
        outputs=len(b.sinks),
        expected=BELT_CAPACITY * min(len(inputs), len(outputs)) / len(outputs),
    )


def cascade(style, streams, stages):
    """Amortize the cost of the source and drain over many consecutive junctions."""
    if style not in ("parallel", "two-way", "sparse", "alternating") or min(streams, stages) < 1:
        raise ValueError("unknown chain or invalid dimensions")
    sparse = style in ("sparse", "alternating")
    split = style in ("two-way", "alternating")
    b = Board()
    for i in range(streams):
        y = i * 3
        b.source(0, y, "iron-plate")
        if not sparse:
            b.source(0, y + 1, "iron-plate")
        for x in range(1, 4 * stages + 9):
            if (sparse and x == 3) or (split and 4 <= x <= 4 * stages and x % 4 == 0):
                b.add("turbo-splitter", x, y + 1, E)
            else:
                b.belt(x, y)
                if not sparse or x > 3:
                    b.belt(x, y + 1)
        for dy in (0, 1):
            b.sink(4 * stages + 9, y + dy, "iron-plate")
    m = b.metrics()
    return dict(
        text=encode(b.blueprint("Transport " + style)),
        width=m["width"],
        height=m["height"],
        entities=len(b.entities),
        outputs=len(b.sinks),
        expected=BELT_CAPACITY / (2 if sparse else 1),
    )


def sample(lab, cfg, ticks, start=300, check=120, profile=False):
    source = Path(__file__).with_suffix(".lua")
    (lab.mod / "control.lua").write_text(source.read_text(encoding="utf-8"), encoding="utf-8")
    params = dict(cfg, ticks=ticks, start=start, check=check)
    (lab.mod / "cases.lua").write_text("return " + json.dumps(json.dumps(params)), encoding="ascii")
    save = lab.root / "empty.zip"
    if not save.is_file():
        lab.command("create", "--create", save, "--map-gen-seed", 1907)
    result = lab.output / "transport.json"
    result.unlink(missing_ok=True)
    mode = "all" if profile else "wholeUpdate,entityUpdate,transportLinesUpdate"
    log = lab.command(
        "junction",
        "--benchmark",
        save,
        "--benchmark-ticks",
        start + ticks + check + 1,
        "--benchmark-verbose",
        mode,
    )
    flow = json.loads(result.read_text(encoding="utf-8"))
    timing = statistics(log, start, ticks, profile)
    if max(abs(flow[k] - cfg["expected"]) for k in ("minimum", "maximum")) > 0.001:
        raise ValueError(f"unexpected output rate {flow}")
    return dict(flow=flow, timing=timing)


def run(
    *, count=576, ticks=1800, repeats=6, dest=ROOT / "results/transport.json", job="transport", stages=1
):
    """Pair runs in opposite orders. Report paired median costs with a per-block range."""
    if count < 1 or repeats < 1 or ticks < 1:
        raise ValueError("positive sample count required")
    lab = Lab(job)
    if stages < 1 or count % stages:
        raise ValueError("choose a whole number of parallel chains")
    if stages == 1:
        cfgs = {s: fixture(s, count) for s in STYLES}
        comparisons = [("two-way", "parallel"), ("merge", "side")]
    else:
        cfgs = {
            s: cascade(s, count // stages, stages) for s in ("parallel", "two-way", "sparse", "alternating")
        }
        comparisons = [("two-way", "parallel"), ("alternating", "sparse")]
    data = dict(
        count=count,
        stages=stages,
        ticks=ticks,
        repeats=repeats,
        control_sha256=digest(Path(__file__).with_suffix(".lua")),
        fixtures={k: {i: v for i, v in c.items() if i != "text"} for k, c in cfgs.items()},
        samples=[],
    )
    order = list(cfgs)
    rng = Random(72)
    timings = {k: [] for k in order}
    for r in range(repeats):
        if r % 2:
            order.reverse()
        else:
            rng.shuffle(order)
        for key in order:
            trial = sample(lab, cfgs[key], ticks, start=max(300, 48 * stages))
            data["samples"].append(dict(style=key, block=r, **trial))
            elapsed = trial["timing"]["wholeUpdate"]["mean_us"]
            timings[key].append(elapsed)
            print(r, key, round(trial["flow"]["mean"], 3), round(elapsed, 3), flush=True)
            write_json(lab.root / "partial.json", data)
    data["summary"] = {
        k: dict(tick_us=median(v), minimum_us=min(v), maximum_us=max(v)) for k, v in timings.items()
    }
    data["differences"] = []
    for experiment, base in comparisons:
        delta = [1000 * (a - b) / count for a, b in zip(timings[experiment], timings[base], strict=True)]
        data["differences"].append(
            dict(
                experiment=experiment,
                base=base,
                median_ns=median(delta),
                min_ns=min(delta),
                max_ns=max(delta),
                raw_ns=delta,
            )
        )
    write_json(dest, data)
    return data


if __name__ == "__main__":
    run()
