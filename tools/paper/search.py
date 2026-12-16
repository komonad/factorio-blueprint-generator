"""Rebuild the fixed-budget search tables from layouts and native delivery records."""

import argparse
import csv
import hashlib
import json
import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "target/paper"


def read(path):
    return json.loads(path.read_text(encoding="utf-8"))


def write(name, rows):
    with (OUT / name).open("w", encoding="utf-8", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=list(rows[0]), lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)


def check(condition, key):
    if not condition:
        raise ValueError(f"Inconsistent experiment record for {key}")


def measure(args, digest, config):
    source = OUT / "layouts" / f"{digest}.json"
    folder = OUT / "measurements" / digest
    warmup, window = config["warmup"], config["seconds"]
    if args.fbg:
        subprocess.run(
            [
                args.fbg, "validate", source, "--native", "--warmup", str(warmup),
                "--seconds", str(window), "--period", "1", "--copies", "1",
                "--job", f"paper-{digest[:16]}", "-o", folder,
            ],
            check=True,
            stdout=subprocess.DEVNULL,
        )
    report = read(folder / "measurement.json")
    case, = report["cases"]
    check(case["blueprint_sha256"] == digest and report["version"]["base"] == "2.1.25", digest)
    check((report["warmup"], report["seconds"]) == (warmup, window), digest)
    check(case["delivery"]["period_s"] == 1 and not case["errors"], digest)
    ports = []
    for index, output in enumerate(case["outputs"]):
        check(output["criterion"] == "demand", digest)
        demand = output["demand"]
        ports.append(dict(
            sha256=digest, port=index, product=output["name"], target=output["target"],
            warmup_s=warmup, window_s=window, period_s=case["delivery"]["period_s"],
            arrival_min=output["minimum"], arrivals=output["total"],
            withdrawn=demand["withdrawn"], late_ticks=demand["late_ticks"],
            end_debt=output["delivery"]["end_debt"], passed=int(output["passed"]),
        ))
    check(ports and bool(report["passed"]) == all(p["passed"] for p in ports), digest)
    print(digest[:12], len(ports), report["passed"], flush=True)
    return ports


def feedback(args, pool):
    with (OUT / "paper-feedback.csv").open(encoding="utf-8", newline="") as stream:
        hashes = sorted({r["sha256"] for r in csv.DictReader(stream) if r["sha256"]})
    config = read(ROOT / "examples/green-circuits.json")
    reports = pool.map(lambda h: measure(args, h, config), hashes)
    write("paper-feedback-delivery.csv", [p for result in reports for p in result])


def examples(args, pool):
    gallery = read(ROOT / "dist/web/examples.json")
    measured = read(ROOT / "web/measurements.json")
    entries = {e["id"]: e["result"] for e in gallery if "result" in e}
    check(entries.keys() == measured.keys(), "gallery")
    configs, rows = {}, []
    for name, result in sorted(entries.items()):
        config = read(ROOT / f"examples/{name}.json")
        digest = hashlib.sha256(result["blueprint"].encode()).hexdigest()
        check(result["measurement"] == measured[name], name)
        check(digest == measured[name]["blueprint_sha256"], name)
        check(config["attempts"] > 0 and "effort" not in config, name)
        configs[name] = config
        metrics = result["metrics"]
        fields = (
            "depth", "interface_width", "area", "used", "empty_tiles", "machines",
            "beacons", "arms", "direct", "belt_entities", "splitters", "belt_tiles",
            "pipe_entities", "pipe_tiles", "turns", "input_belts",
        )
        rows.append(dict(
            id=name, version=result["generator_version"], seed=config.get("seed", 0),
            trials=config["attempts"], trial=result["search"]["trial"],
            **{key: metrics[key] for key in fields}, sha256=digest,
        ))
        if args.fbg:
            (OUT / "layouts" / f"{digest}.json").write_text(json.dumps(result), encoding="utf-8")
    reports = pool.map(lambda row: measure(args, row["sha256"], configs[row["id"]]), rows)
    ports = []
    for row, observations in zip(rows, reports, strict=True):
        name = row["id"]
        for p in observations:
            check(p["passed"] and not p["late_ticks"] and not p["end_debt"], name)
            ports.append(dict(id=name, **p))
        for product in measured[name]["products"]:
            group = [p for p in observations if p["product"] == product["product"]]
            for field, key in (("target", "target"), ("arrivals", "total"), ("withdrawn", "withdrawn")):
                check(group and sum(p[field] for p in group) == product[key], name)
    write("paper-search.csv", rows)
    write("paper-search-ports.csv", ports)
    (OUT / "paper-search-jobs.json").write_text(
        json.dumps(configs, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n"
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("study", choices=("feedback", "examples"))
    parser.add_argument("--fbg", type=Path, help="run native measurements with this fbg executable")
    parser.add_argument("--jobs", type=int, default=1)
    args = parser.parse_args()
    (OUT / "layouts").mkdir(parents=True, exist_ok=True)
    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        (feedback if args.study == "feedback" else examples)(args, pool)


if __name__ == "__main__":
    main()
