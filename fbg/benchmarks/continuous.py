"""Continuous outlet measurements for cold starts and fixed warmup boundaries."""

import json
from hashlib import sha256
from pathlib import Path

from fbg.planning.model import belt_rate
from fbg.runtime import write_json
from fbg.validation.simulation import CONTROL
from fbg.validation.throughput import failures


def capture(lab, specimen, levels, settings, *, start, stop, traces=(), inventory=(), control=CONTROL):
    if not 0 <= start < stop:
        raise ValueError("invalid capture interval")
    copies = settings["rows"] * settings["cols"]
    if not copies or any(not 1 <= v <= copies for v in traces):
        raise ValueError("invalid monitored positions")
    targets = sorted({sink["name"] for sink in specimen["sinks"]})
    source = (
        Path(control).read_text(encoding="utf8")
        + "\n"
        + Path(__file__).with_suffix(".lua").read_text(encoding="utf8")
    )
    cfg = dict(
        cases=[specimen],
        array=settings,
        levels=levels,
        warmup=start,
        start=start,
        stop=stop,
        materials=targets,
        traces=list(traces),
        inventory=dict.fromkeys(inventory, True),
    )
    (lab.mod / "control.lua").write_text(source, encoding="utf8")
    (lab.mod / "cases.lua").write_text("return " + json.dumps(json.dumps(cfg)), encoding="ascii")
    save = lab.root / "empty.zip"
    if not save.exists():
        lab.command("create", "--create", save, "--map-gen-seed", 1907)
    for name in ("continuous.jsonl", "trace.jsonl"):
        (lab.output / name).unlink(missing_ok=True)
    write_json(
        lab.root / "capture.json",
        dict(
            array=settings,
            levels=levels,
            start=start,
            stop=stop,
            inventory=list(inventory),
            traces=list(traces),
            targets=targets,
            blueprint_sha256=sha256(specimen["text"].encode()).hexdigest(),
            control_sha256=sha256(source.encode()).hexdigest(),
            dependencies=lab.mods,
        ),
    )
    lab.command(
        "continuous",
        "--benchmark",
        save,
        "--benchmark-ticks",
        60 * stop + 2,
        "--benchmark-runs",
        1,
        timeout=7200,
    )
    return lab.output / "continuous.jsonl"


def read_chunks(path, specimen, settings, start, stop, *, partial=False):
    """Join the exact same plots across the file, detecting duplicates and missing seconds."""
    from collections import Counter

    targets = Counter((s["name"], s["rate"]) for s in specimen["sinks"])
    positions = set()
    streams = {}
    last = start
    version = None
    with open(path, "rb") as fh:
        for line in fh:
            if partial and not line.endswith(b"\n"):
                break
            chunk = json.loads(line)
            end = chunk["second"]
            size = end - last
            if end != min(stop, 30 * (last // 30 + 1)) or size <= 0:
                raise ValueError("invalid capture interval")
            if len(chunk["plots"]) != settings["cols"] * settings["rows"]:
                raise ValueError("missing plots")
            current = set()
            for i, plot in enumerate(chunk["plots"], 1):
                if (
                    plot["errors"]
                    or plot["entities"] != specimen["entities"]
                    or plot["modules"] != specimen["modules"]
                ):
                    raise ValueError(f"invalid plot {i} at {end}: {plot['errors']}")
                xy = (plot["x"], plot["y"])
                if xy in current:
                    raise ValueError("duplicate capture position")
                current.add(xy)
                sinks = plot["outputs"]
                if Counter((r["item"], r["target"]) for r in sinks) != targets:
                    raise ValueError("capture outlet mismatch")
                for j, sink in enumerate(sinks, 1):
                    samples = sink["samples"]
                    if len(samples) != size or any(type(x) is not int or x < 0 for x in samples):
                        raise ValueError("missing or invalid outlet samples")
                    key = (i, j)
                    identity = (xy, sink["item"], sink["target"])
                    if key not in streams:
                        streams[key] = (identity, [])
                    previous, sequence = streams[key]
                    if previous != identity:
                        raise ValueError("outlet moved across observations")
                    sequence.extend(samples)
            if positions and positions != current:
                raise ValueError("plots moved across observations")
            positions = current
            version = chunk.get("version")
            last = end
    if not partial and (last != stop or not version):
        raise ValueError("incomplete capture")
    return streams, last, version


def window(streams, origin, start, stop, *, strict=False):
    """Each second t represents ticks 60(t-1)+1 through 60t inclusive."""
    if start < origin or start >= stop or not streams:
        raise ValueError("empty capture window")
    left, right = start - origin, stop - origin
    items = {}
    defects = []
    total = 0
    for (plot, index), (((x, y), key, target), data) in streams.items():
        if right > len(data):
            raise ValueError("incomplete capture window")
        values = data[left:right]
        row = items.setdefault(
            key,
            dict(
                samples=0,
                minimum=min(values),
                maximum=max(values),
                total=0,
                failures=0,
                missing=0,
                excess=0,
                first=None,
                last=None,
            ),
        )
        row["total"] += sum(values)
        row["samples"] += len(values)
        row["minimum"] = min(row["minimum"], min(values))
        row["maximum"] = max(row["maximum"], max(values))
        total += len(values)
        bad = failures(values, target, strict, item=key)
        row["failures"] += bad
        if not bad:
            continue
        failed = [
            t
            for t, v in enumerate(values, start + 1)
            if v < target or target == belt_rate(key) and v != target
        ]
        row["missing"] += sum(max(target - v, 0) for v in values)
        row["excess"] += sum(max(v - target, 0) for v in values)
        if failed:
            row["first"] = min(row["first"] or failed[0], failed[0])
            row["last"] = max(row["last"] or failed[-1], failed[-1])
        defects.append(
            dict(
                plot=plot,
                outlet=index,
                item=key,
                position=[x, y],
                target=target,
                failures=bad,
                minimum=min(values),
                mean=sum(values) / len(values),
                deviations=[[t, data[t - 1 - origin]] for t in failed],
            )
        )
    for row in items.values():
        row["mean"] = row["total"] / row["samples"]
    return dict(
        start=start,
        stop=stop,
        samples=total,
        passed=not defects,
        items=items,
        failures=sum(v["failures"] for v in items.values()),
        defects=defects,
    )


def verify_window(q, settings, targets, start, seconds):
    """Check sample coverage and per-item hard capacity limits, including repeated outlets."""
    from collections import Counter

    copies = settings["cols"] * settings["rows"]
    counts = Counter(k for k, v in targets)
    if (
        seconds <= 0
        or copies <= 0
        or not counts
        or q["start"] != start
        or q["stop"] != start + seconds
        or q["samples"] != seconds * copies * len(targets)
        or set(counts) != set(q["items"])
        or q["passed"] != (q["failures"] == 0)
        or q["passed"] != (not q["defects"])
        or q["failures"] != sum(r["failures"] for r in q["defects"])
        or q["failures"] != sum(r["failures"] for r in q["items"].values())
    ):
        raise ValueError("inconsistent continuous sample coverage")
    for name, n in counts.items():
        item = q["items"][name]
        rates = [v for k, v in targets if k == name]
        if (
            item["samples"] != seconds * copies * n
            or item["total"] < 0
            or item["minimum"] < 0
            or not item["minimum"] <= item["mean"] <= item["maximum"]
            or abs(item["total"] / item["samples"] - item["mean"]) > 1e-8
        ):
            raise ValueError(f"inconsistent totals for {name}")
        if not item["failures"] and (
            item["total"] + 1e-8 < seconds * copies * sum(rates)
            or (
                min(rates) == max(rates) == belt_rate(name)
                and (item["minimum"] != rates[0] or item["maximum"] != rates[0])
            )
            or (settings.get("strict") and item["minimum"] < min(rates))
        ):
            raise ValueError(f"inconsistent throughput for {name}")
    return q
