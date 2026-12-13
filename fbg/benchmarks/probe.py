"""Measure actual inserter hand deliveries on independent fixtures."""

import csv
from pathlib import Path

from fbg.runtime import ROOT, Lab, digest, write_json

ARMS = (
    "burner-inserter",
    "inserter",
    "long-handed-inserter",
    "fast-inserter",
    "bulk-inserter",
    "stack-inserter",
)
QUALITIES = ("normal", "uncommon", "rare", "epic", "legendary")
MODES = (
    "direct",
    "extract",
    "extract-express",
    "feed",
    "feed-running",
    "feed-near",
    "feed-far",
    "feed-mixed",
    "feed-filtered",
    "feed-ug-in",
    "feed-ug-out",
    "feed-single-stack",
    "feed-running-single",
)


def main():
    src = Path(__file__).with_suffix(".lua")
    lab = Lab("probe")
    cfg = dict(
        arms=ARMS,
        qualities=QUALITIES,
        modes=MODES,
        payloads=(4, 8, 12),
        seconds=120,
        warmup=10,
        levels={"processing-unit": 1, "plastic-bar": 0, "steel-plate": 6, "low-density-structure": 1},
    )
    r = lab.benchmark(src.read_text(encoding="utf-8"), cfg, (cfg["seconds"] + cfg["warmup"]) * 60 + 2)
    r["control_sha256"] = digest(src)
    r["dependencies"] = lab.mods
    rates = {(x["quality"], x["arm"], x["mode"]): x["rate"] for x in r["trials"] if "payload" not in x}
    for row in r["trials"]:
        if size := row.get("payload"):
            assert row["max_hand"] == size
            assert row["rate"] >= rates[row["quality"], row["arm"], "extract"] * size / 16
    assert len(rates) == len(QUALITIES) * len(ARMS) * len(MODES) and min(rates.values()) > 0
    write_json(ROOT / "results/inserters.json", r)
    with (ROOT / "results/inserters.csv").open("w", encoding="utf-8", newline="") as file:
        writer = csv.writer(file)
        writer.writerow(["quality", "arm", *MODES])
        for q in QUALITIES:
            for arm in ARMS:
                writer.writerow([q, arm, *(round(rates[q, arm, m], 4) for m in MODES)])


if __name__ == "__main__":
    main()
