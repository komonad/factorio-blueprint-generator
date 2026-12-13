"""Per-inserter utilization from observed changes in the held stack."""

import csv
from collections import Counter

from fbg.planning.model import MACH


def mode(h):
    if h["source_name"] in MACH and h["destination_name"] in MACH:
        return "direct"
    if h["source_name"] in MACH and h["destination_name"].endswith("belt"):
        return "extract"
    if h["source_name"].endswith("belt") and h["destination_name"] in MACH:
        return "feed"
    return "buffer"


def summary(hands):
    modes = Counter()
    counts = Counter()
    for h in hands:
        op = mode(h)
        modes[op] += h["rate"]
        counts[op] += 1
    return dict(
        arms=counts,
        total_per_second=sum(modes.values()),
        by_mode=modes,
        unobserved=sum(h["moved"] == 0 for h in hands),
        below_five=sum(h["rate"] < 5 for h in hands),
    )


def table(path, hands):
    with path.open("w", encoding="utf-8-sig", newline="") as out:
        writer = csv.writer(out)
        writer.writerow(
            [
                "x",
                "y",
                "inserter",
                "quality",
                "mode",
                "source",
                "destination",
                "items",
                "per_second",
                "moved",
                "transfers",
                "holding_pct",
                "largest_stack",
            ]
        )
        for h in sorted(hands, key=lambda x: x["rate"]):
            writer.writerow(
                [
                    h["position"]["x"],
                    h["position"]["y"],
                    h["name"],
                    h["quality"],
                    mode(h),
                    h["source_name"],
                    h["destination_name"],
                    " / ".join(sorted(h["items"])),
                    round(h["rate"], 3),
                    h["moved"],
                    h["transfers"],
                    round(100 * h["holding_fraction"], 2),
                    h["peak"],
                ]
            )
