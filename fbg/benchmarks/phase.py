"""Measure single-hand output interventions against the same machines and belt inputs."""

from fbg.placement.floorplan import Floor, assemble
from fbg.planning.model import REC, Plan
from fbg.planning.recipes import PACKS, RAW
from fbg.runtime import ROOT, write_json
from fbg.solver.allocation import Allocation, allocate
from fbg.synthesis.cells import Settings
from fbg.synthesis.graph import Graph
from fbg.validation.simulation import setup, test


def experiments():
    for item in PACKS[:2]:
        plan = Plan(raw=tuple(REC[item]["inputs"])).solve({item: 240})
        for edits in ((), (1,), (2,), (1, 2)):
            g = Graph(plan, Settings(towers=4, reserve=0.01, buffers=edits, shared=False)).lower()
            b, _ = assemble(g, Floor(rows=2, gap=4, aisle=3, seed=1))
            name = item[:3] + "-" + ("".join(map(str, edits)) or "0")
            yield dict(case=setup(name, b), edits=list(edits), metrics=b.metrics())


def branches():
    from fbg.search import specimen

    item = PACKS[4]
    p = Plan(raw=RAW + ("electric-furnace", "productivity-module")).solve({item: 240})
    for pitch in (12, 14):
        for split in (True, False):
            for tails in ((), (-1,), (-1, 1)):
                cfg = Settings(
                    max_taps=1,
                    shared=True,
                    fan_tails=tails,
                    fan_pitch=pitch,
                    split_feeds=split,
                    side_ports=True,
                )
                g = Graph(p, cfg).lower()
                b, _ = allocate(
                    g,
                    Floor(aisle=4, border=5, pivot=True, rounds=55),
                    Allocation(turns=True, express=70, simplify=3, shorten=2),
                )
                label = f"{pitch}-{'split' if split else 'full'}-{len(tails)}"
                yield dict(
                    case=specimen(label, b, g),
                    edits=list(tails),
                    metrics=b.metrics(),
                    pitch=pitch,
                    split_feeds=split,
                )


def main(seconds=120):
    samples = [*experiments(), *branches()]
    report = test([d["case"] for d in samples], 100, seconds, job="phase")
    rows = []
    for sample, c in zip(samples, report["cases"], strict=True):
        m = sample["metrics"]
        t = c["outputs"][0]
        rows.append(
            dict(
                product=t["name"],
                buffered_rows=sample["edits"],
                machines=m["machines"],
                beacons=m["counts"]["beacon"],
                arms=m["arms"],
                area=m["area"],
                rate=t["rate"],
                minimum=t["minimum"],
                misses=t["misses"],
                passed=c["passed"],
                errors=c["errors"],
                lane_short=t["lane_short"],
                pitch=sample.get("pitch"),
                split_feeds=sample.get("split_feeds"),
                blueprint_sha256=c["blueprint_sha256"],
            )
        )
    write_json(
        ROOT / "results/phase.json",
        dict(
            seconds=seconds,
            warmup=100,
            measurements=rows,
            version=report["version"],
            levels=report["levels"],
            control_sha256=report["control_sha256"],
        ),
    )


if __name__ == "__main__":
    main()
