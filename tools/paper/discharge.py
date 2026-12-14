"""Extract the trace interval used to render the discharge diagram."""

import argparse
import csv
from pathlib import Path

FIGURES = Path(__file__).resolve().parents[2] / "docs" / "figures"
EXAMPLE = FIGURES / "paper-discharge-example.csv"
PRODUCT = "automation-science-pack"
PAIR = ("D00", "D10")

def read_csv(path):
    with path.open(encoding="utf-8", newline="") as f:
        yield from csv.DictReader(f)


def example(folder):
    # Choose the first long interval with its preceding stack inside the measured window.
    gap = next(
        r
        for r in read_csv(FIGURES / "paper-discharge-gaps.csv")
        if r["layout"] == PAIR[0] and r["product"] == PRODUCT and int(r["outlet_before"]) > 0
    )
    start = int(gap["hand_emptied"])
    shift = int(gap["outlet_before"]) - int(gap["next_before"])
    stop = int(gap["next_after"]) + 3
    if folder:
        data = []
        for layout in PAIR:
            rows = {int(r["tick"]): r for r in read_csv(folder / f"{layout}-{PRODUCT}.csv")}
            # Retain earlier checkpoint crossings for every stack in the outlet window.
            ids = {rows[t + shift]["outlet_id"] for t in range(start, stop)} - {"0"}
            for t, row in rows.items():
                upstream = {row[k] for k in ("upstream_a", "upstream_b", "next_id")}
                if start <= t < stop or start + shift <= t < stop + shift or upstream & ids:
                    data.append({"layout": layout, **row})
        with EXAMPLE.open("w", encoding="utf-8", newline="") as f:
            writer = csv.DictWriter(f, fieldnames=list(data[0]), lineterminator="\n")
            writer.writeheader()
            writer.writerows(data)
    rows = list(read_csv(EXAMPLE))
    cases = [{int(r["tick"]): r for r in rows if r["layout"] == name} for name in PAIR]
    direct = cases[0]
    for t in range(start, stop):
        if direct[t]["next_id"] != direct[t + shift]["outlet_id"]:
            raise ValueError("the time offset is inconsistent with the direct path")
    return gap, cases, list(range(start, stop)), shift


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--traces", type=Path)
    args = parser.parse_args()
    example(args.traces)


if __name__ == "__main__":
    main()
