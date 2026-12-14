"""Replay the paired single-lane discharge experiment in a read-only instrumented lab.

Run `python -m fbg.benchmarks.discharge` in a checkout. Tick 0 closes warmup.
The trace starts 20 s before tick 0 for stack matching. Only ticks 1..60T
count towards the outcome. Coordinates of the hand are in 1/256 tile units
relative to its base. Zero IDs mean that no new stack entered that tile.

The upstream checkpoint is under the preceding hand. The next checkpoint
is one tile east of the final landing. A through stack crosses both in
the direct layout, only the first when the main belt bypasses the landing.
The outlet is the last belt before the sink. A gap is an interarrival time
above two ticks, classified by its later endpoint. An opening tests only
the midpoint of the far lane. It does not test inserter-specific placement.

In paper-discharge-gaps.csv each sequence covers the inclusive interval
hand_emptied..hand_returned. The timing digest compares all snapshots,
including the lead-in, with stack IDs replaced by arrival indicators.
"""

import argparse
import csv
import hashlib
import json
from collections import Counter, defaultdict
from itertools import pairwise
from math import floor
from pathlib import Path
from typing import NamedTuple

from fbg.board import BELT, STACK, E, N, decode, tiles
from fbg.planning.model import LEVELS, REC
from fbg.runtime import Lab
from fbg.validation.simulation import CONTROL, pipe_probes, spec

PROBE = Path(__file__).with_suffix(".lua")
WAIT = "waiting_for_space_in_destination"
LOOKBACK = 20 * 60


class Tick(NamedTuple):
    held: int
    status: str
    dx256: int
    dy256: int
    stock: int
    on_belt: int
    open_midpoint: int
    next_id: int
    outlet_id: int
    upstream_a: int
    upstream_b: int

    @property
    def at_drop(self):
        return self.dx256 == 0 and self.dy256 >= 256


def focus(text, items):
    """Locate the two easternmost north-facing discharge hands per product row."""
    entities = decode(text)["blueprint"]["entities"]
    board = {xy: e for e in entities for xy in tiles(e)}
    hands = defaultdict(list)
    for arm in entities:
        if arm["name"] != STACK or arm.get("direction", N) != N:
            continue
        x, y = (floor(arm["position"][axis]) for axis in ("x", "y"))
        item = board.get((x, y - 1), {}).get("recipe")
        drop = board.get((x, y + 1), {})
        if item in items and drop.get("name") == BELT and drop.get("direction") == E:
            hands[item].append((x + 0.5, y + 0.5))
    result = []
    for item in items:
        if len(hands[item]) < 2 or len({y for x, y in hands[item]}) != 1:
            raise ValueError(f"{item} requires a single eastbound discharge row")
        (upstream, _), (x, y) = sorted(hands[item])[-2:]
        result.append(dict(item=item, x=x, y=y, upstream=upstream))
    return result


def entries(rows, *fields):
    seen = {}
    for t, row in rows.items():
        for key in fields:
            uid = getattr(row, key)
            if uid:
                if uid in seen:
                    raise ValueError(f"stack {uid} crosses one checkpoint twice")
                seen[uid] = t
    return seen


def gap(rows, a, b, at, identity):
    """Follow both bounding stacks upstream. Inspect the preceding empty-hand cycle."""
    left, right = at.get(rows[a].outlet_id), at.get(rows[b].outlet_id)
    if left is None or right is None:
        raise ValueError("unmatched stack before the gap, extend the lead-in")
    # Require both ends inside the recorded interval. Never impute the first cycle.
    start = max(
        (t for t in rows if t <= left and t - 1 in rows and rows[t - 1].held and not rows[t].held),
        default=None,
    )
    if start is None:
        raise ValueError("left-truncated hand cycle, extend the lead-in")
    pickup = next((t for t in rows if t > start and rows[t].held), None)
    if pickup is None:
        raise ValueError("trace ends before pickup")
    back = next((t for t in rows if t >= pickup and rows[t].at_drop), None)
    if back is None:
        raise ValueError("trace ends before hand returns")
    cycle = range(start, back + 1)
    openings = [t for t in cycle if rows[t].open_midpoint]
    return dict(
        **identity,
        outlet_before=a,
        outlet_after=b,
        stack_before=rows[a].outlet_id,
        stack_after=rows[b].outlet_id,
        next_before=left,
        next_after=right,
        hand_emptied=start,
        hand_refilled=pickup,
        hand_returned=back,
        open_ticks=" ".join(map(str, openings)),
        open_min_stock=min((rows[t].stock for t in openings), default=None),
        open_wait=sum(rows[t].status == WAIT for t in openings),
        open_away=sum(not rows[t].at_drop for t in openings),
        open_released=sum(max(0, rows[t - 1].held - rows[t].held) for t in openings),
        **{
            k: " ".join(str(getattr(rows[t], k)) for t in cycle)
            for k in ("held", "dx256", "dy256", "stock", "on_belt", "open_midpoint", "status")
        },
    )


def analyse(rows, identity, expected):
    """Verify the outlet trace independently of the original delivery counters."""
    if list(rows) != list(range(-LOOKBACK, 60 * len(expected) + 1)):
        raise ValueError("incomplete trace")
    measured = range(1, 60 * len(expected) + 1)
    delivered = [0] * len(expected)
    outlet = entries(rows, "outlet_id")
    upstream = entries(rows, "upstream_a", "upstream_b")
    after = entries(rows, "next_id")
    delays = []
    from_main = 0
    times = []
    for uid, t in outlet.items():
        if t <= 0:
            continue
        if uid not in upstream and uid not in after:
            raise ValueError(f"unmatched stack {uid}, extend the lead-in")
        if t <= max(upstream.get(uid, -LOOKBACK), after.get(uid, -LOOKBACK)):
            raise ValueError("stack reaches the outlet before its source")
        times.append(t)
        delivered[(t - 1) // 60] += 4
        from_main += uid in upstream
        if uid in after:
            delays.append(t - after[uid])
    if delivered != expected:
        raise ValueError(f"{identity} does not reproduce every second of the paired experiment")
    direct = len(delays) == len(times)
    if not delays or (not direct and from_main + len(delays) != len(times)):
        raise ValueError("cannot separate the two branches")
    prev = max((t for t in outlet.values() if t <= 0), default=None)
    if prev is None:
        raise ValueError("left-truncated outlet interval, extend the lead-in")
    spans = list(pairwise([prev, *times]))
    gaps = [(a, b) for a, b in spans if b - a > 2]
    events = [gap(rows, a, b, after, identity) for a, b in gaps] if direct else []
    summary = dict(
        **identity,
        mode="direct" if direct else "spur",
        measured_ticks=len(measured),
        held_ticks=sum(bool(rows[t].held) for t in measured),
        wait_ticks=sum(rows[t].status == WAIT for t in measured),
        emptied=sum(rows[t - 1].held > 0 and rows[t].held == 0 for t in measured),
        released=sum(max(0, rows[t - 1].held - rows[t].held) for t in measured),
        min_stock=min(rows[t].stock for t in measured),
        open_ticks=sum(rows[t].open_midpoint for t in measured),
        upstream_stacks=from_main,
        last_hand_stacks=len(times) - from_main,
        outlet_stacks=len(times),
        next_stacks=len(delays),
        next_delay_min=min(delays),
        next_delay_max=max(delays),
        min_interval=min(b - a for a, b in spans),
        max_interval=max(b - a for a, b in spans),
        gap_open_ticks=sum(len(g["open_ticks"].split()) for g in events),
        gap_open_away=sum(g["open_away"] for g in events),
        gap_open_wait=sum(g["open_wait"] for g in events),
        gap_open_released=sum(g["open_released"] for g in events),
        gap_open_min_stock=min(
            (g["open_min_stock"] for g in events if g["open_min_stock"] is not None), default=None
        ),
        gap_counts=json.dumps(Counter(b - a for a, b in gaps), sort_keys=True),
        deficit_seconds=sum(v < 120 for v in delivered),
    )
    return summary, events


def records(path):
    with path.open(encoding="utf-8", newline="") as stream:
        yield from csv.DictReader(stream)


def write_csv(path, rows):
    with path.open("w", encoding="utf-8", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=list(rows[0]), lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)


def run(source, out, job):
    expected = defaultdict(dict)
    for row in records(source / "paper-duo.csv"):
        if row["group"] != "single":
            continue
        misses = set(map(int, row["indices_116"].split()))
        n = int(row["window_s"])
        target = int(row["target"])
        if target != 120 or 120 * n - 4 * len(misses) != int(row["total"]):
            raise ValueError("expected a four-high, single-lane reference trace")
        by_product = expected[row["layout"]]
        by_product[row["product"]] = (
            int(row["warmup_s"]),
            [116 if s in misses else target for s in range(1, n + 1)],
        )

    lab = Lab(job)
    control = CONTROL.read_text(encoding="utf-8") + "\n" + PROBE.read_text(encoding="utf-8")
    materials = sorted({k for rec in REC.values() for io in ("inputs", "outputs") for k in rec[io]})
    out.mkdir(exist_ok=True, parents=True)
    summaries, events = [], []
    for design in records(source / "paper-duo-designs.csv"):
        layout, text = design["layout"], design["blueprint"]
        if hashlib.sha256(text.encode()).hexdigest() != design["sha256"]:
            raise ValueError("exchange string differs from reference digest")
        goals = expected[layout]
        ((warmup, seconds),) = {(w, len(seq)) for w, seq in goals.values()}
        case = spec(layout, text, [(k, 120) for k in goals]) | json.loads(design["probes"])
        cfg = dict(
            cases=[pipe_probes(case)],
            warmup=warmup,
            seconds=seconds,
            materials=materials,
            levels=LEVELS,
            activity=True,
            arm_activity=True,
            focus=focus(text, goals),
            lookback=LOOKBACK,
        )
        report = lab.benchmark(control, cfg, 60 * (warmup + seconds) + 2)
        (measured,) = report["cases"]
        if measured["errors"] or measured["id"] != layout:
            raise ValueError(f"commissioning failed for {layout}: {measured['errors']}")
        for meter in measured["outputs"]:
            if meter["series"][warmup:] != goals[meter["name"]][1]:
                raise ValueError(f"standard outlet meter differs for {layout}")
        logged = json.loads((lab.output / "discharge.json").read_bytes())
        if logged["id"] != layout:
            raise ValueError("discharge log belongs to another layout")
        raw = logged["samples"]
        for i, p in enumerate(cfg["focus"], 1):
            item = p["item"]
            rows = {row[0]: Tick(*row[i]) for row in raw}
            trace = out / f"{layout}-{item}.csv"
            with trace.open("w", encoding="utf-8", newline="") as stream:
                writer = csv.writer(stream, lineterminator="\n")
                writer.writerow(["tick", *Tick._fields])
                writer.writerows((t, *r) for t, r in rows.items())
            # IDs are local to a running game. Compare entry times and arm states across layouts.
            neutral = [[*r[:7], *map(bool, r[7:])] for r in rows.values()]
            summary, gaps = analyse(rows, dict(layout=layout, product=item), goals[item][1])
            summaries.append(
                summary
                | dict(
                    arm_x=p["x"],
                    arm_y=p["y"],
                    upstream_x=p["upstream"],
                    game=report["version"]["base"],
                    warmup_s=warmup,
                    lookback_ticks=LOOKBACK,
                    blueprint_sha256=design["sha256"],
                    control_sha256=hashlib.sha256(control.encode()).hexdigest(),
                    timing_sha256=hashlib.sha256(json.dumps(neutral).encode()).hexdigest(),
                )
            )
            events.extend(gaps)
    write_csv(out / "paper-discharge.csv", summaries)
    if events:
        write_csv(out / "paper-discharge-gaps.csv", events)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, default=Path("docs/figures"))
    parser.add_argument("--out", type=Path, default=Path("output/discharge"))
    parser.add_argument("--job", default="discharge")
    args = parser.parse_args()
    run(args.source, args.out, args.job)


if __name__ == "__main__":
    main()
