"""Repeat the two-product delivery experiment or recompute the paired timing statistics."""

import argparse
import csv
import hashlib
import json
from collections import defaultdict
from math import isclose
from pathlib import Path
from statistics import mean, median

DATA = Path(__file__).resolve().parents[2] / "docs" / "figures"


def rows(path):
    with path.open(encoding="utf-8", newline="") as f:
        yield from csv.DictReader(f)


def duo():
    """Start from the archived exchange strings to keep placement and wiring fixed."""
    from fbg.benchmarks.array import sample
    from fbg.planning.model import LEVELS
    from fbg.runtime import Lab
    from fbg.validation.replicas import settings
    from fbg.validation.simulation import spec, test

    items = [("automation-science-pack", 120), ("logistic-science-pack", 120)]
    lab = Lab("paper-array-replay")
    for row in rows(DATA / "paper-duo-designs.csv"):
        text = row["blueprint"]
        if hashlib.sha256(text.encode()).hexdigest() != row["sha256"]:
            raise ValueError(f"Exchange string differs from the archive for {row['layout']}")
        case = spec(row["layout"], text, items) | json.loads(row["probes"])
        result = test(
            [case],
            120,
            70,
            job="paper-single-replay",
            levels=LEVELS,
            strict=True,
            activity=True,
            arm_activity=True,
            quiet=True,
        )
        (one,) = result["cases"]
        if one["errors"]:
            raise ValueError(f"{row['layout']}: {one['errors']}")
        misses = {o["name"]: o["misses"] for o in one["outputs"]}
        cfg = settings(32, case, strict=True) | dict(consecutive_s=166, rounds=1, timed=60)
        many = sample(lab, cfg, LEVELS, 120, case)["validation"]
        print(row["layout"], [misses[name] for name, _ in items], many["failures"], flush=True)


def timing(path):
    """Pair the measured processes by block. The controls must share their source's save."""
    from fbg.benchmarks.repeat import pairs

    observations = defaultdict(dict)
    saves = {}
    sources = {}
    for r in rows(path):
        name, source = r["name"], r["source"]
        block = int(r["block"])
        if source != sources.setdefault(name, source) or block in observations[name]:
            raise ValueError(f"Ambiguous observation for {name}, block {block}")
        identity = r["blueprint_sha256"], r["save_sha256"]
        if identity != saves.setdefault(source, identity):
            raise ValueError(f"Inconsistent blueprint or save for {source}")
        elapsed = float(r["whole_update_us"])
        windows = [
            float(value)
            for key, value in r.items()
            if key.startswith("w") and key[1:-3].isdigit() and key.endswith("_us")
        ]
        if not windows or not isclose(elapsed, mean(windows), rel_tol=1e-10):
            raise ValueError(f"Inconsistent time windows for {name}, block {block}")
        observations[name][block] = elapsed
    controls = {n: s for n, s in sources.items() if n != s}
    if not observations or not set(controls.values()) <= observations.keys():
        raise ValueError("No measurements or missing control source")
    blocks = sorted(set().union(*observations.values()))
    if any(len(values) != len(blocks) for values in observations.values()):
        raise ValueError("Incomplete timing blocks")
    data = {n: [seq[b] for b in blocks] for n, seq in observations.items()}
    result = pairs(data, controls)
    result["median_ms"] = {n: median(seq) / 1000 for n, seq in data.items() if n not in controls}
    print(json.dumps(result, indent=2))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="task", required=True)
    commands.add_parser("duo", help="run the fixed designs in Factorio")
    analysis = commands.add_parser("timing", help="recompute the paired timing results offline")
    analysis.add_argument("csv", type=Path, nargs="?", default=DATA / "paper-timing.csv")
    args = parser.parse_args()
    if args.task == "duo":
        duo()
    else:
        timing(args.csv)


if __name__ == "__main__":
    main()
