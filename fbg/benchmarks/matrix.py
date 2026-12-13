"""Check native single-recipe measurements and export one row per recipe product."""

import argparse
import csv
import json
from hashlib import sha256
from math import isclose
from pathlib import Path

from fbg.benchmarks.coverage import Coverage, examples
from fbg.planning.catalog import catalog
from fbg.reports.audit import check_output
from fbg.validation.simulation import check_environment
from fbg.validation.utilization import reconcile


def check_sample(job, row, layout, report, case, window):
    rules = catalog(surface=job.surface)
    warmup, seconds = window
    if (
        (report["warmup"], report["seconds"]) != window
        or report["levels"] != job.levels
        or report["strict"] != job.strict
        or report["version"]["base"] != rules.data["version"]
        or case["surface"] != job.surface
        or row["surface"] != job.surface
    ):
        raise ValueError("inconsistent sampling conditions")
    check_environment(dict(surface=job.surface, native=True, properties=rules.properties), case)
    text = (layout / "blueprint.txt").read_text(encoding="utf8").strip()
    if not sha256(text.encode()).hexdigest() == row["blueprint_sha256"] == case["blueprint_sha256"]:
        raise ValueError("exchange string differs from sample")
    if not case["passed"] or case["errors"] or reconcile(case, job.levels, seconds):
        raise ValueError("invalid production measurement")
    targets = row["targets_s"]
    if (
        targets.keys() != job.rates.keys()
        or row["outlets"].keys() != targets.keys()
        or len(case["outputs"]) != len(targets)
        or {t["name"] for t in case["outputs"]} != targets.keys()
        or row["environment"] != case["environment"]
    ):
        raise ValueError("recipe products differ from sample")

    values = {}
    for out in case["outputs"]:
        item = out["name"]
        rate = float(job.rates[item])
        measured = row["outlets"][item]
        check_output(out, warmup, seconds, job.strict)
        minimum = min(out["series"][warmup:])
        if not (
            isclose(out["target"], rate)
            and isclose(targets[item], rate)
            and isclose(measured["mean_s"], out["rate"])
            and minimum == out["minimum"] == measured["minimum"]
        ):
            raise ValueError(f"summary for {item} differs from measurement")
        values[item] = (rate, out["rate"], minimum)
    return values


def measurements(root, surface, window):
    data = json.loads((root / "coverage.json").read_bytes())
    jobs = dict(examples(surface))
    if (
        not data["native"]
        or (data["warmup"], data["seconds"]) != window
        or data["recipes"].keys() != jobs.keys()
    ):
        raise ValueError(f"incomplete native recipe coverage on {surface}")
    seen = set()
    for path in (root / "measurements").glob("*.json"):
        report = json.loads(path.read_bytes())
        for case in report["cases"]:
            name = case["id"]
            if name not in jobs or name in seen:
                raise ValueError(f"unexpected sample on {surface} for {name}")
            seen.add(name)
            row = data["recipes"][name]
            layout = root / "drafts" / name / "layout"
            sample = report
            if row["status"] == "recovered":
                retry = root / "retries" / name
                layout = retry / "verified"
                result = retry / "native.json"
                sample = json.loads(
                    (result if result.exists() else layout / "validation.json").read_bytes()
                )
                (case,) = sample["cases"]
            elif row["status"] != "passed":
                raise ValueError(f"{surface}/{name} has status {row['status']}")
            try:
                values = check_sample(jobs[name], row, layout, sample, case, window)
            except ValueError as exc:
                raise ValueError(f"{surface}/{name}: {exc}") from exc
            yield name, values
    if missing := jobs.keys() - seen:
        raise ValueError(f"missing samples on {surface} for {sorted(missing)}")


def export(root, dest):
    sites = list(catalog().data["surfaces"])
    header = json.loads((root / sites[0] / "coverage.json").read_bytes())
    window = (header["warmup"], header["seconds"])
    rows = {}
    fields = ["recipe", "product", "target_s"]
    for site in sites:
        fields.extend([f"{site}_mean_s", f"{site}_minimum"])
        count = steady = 0
        for name, outputs in measurements(root / site, site, window):
            count += 1
            steady += all(low + 1e-6 >= rate for rate, _, low in outputs.values())
            for item, (rate, mean, low) in outputs.items():
                rows.setdefault((name, item, rate), {})[site] = (f"{mean:.5f}", f"{low:.10g}")
        print(site, count, "mean passes,", steady, "per-second passes")
    dest.parent.mkdir(parents=True, exist_ok=True)
    with dest.open("w", newline="", encoding="utf8") as stream:
        writer = csv.writer(stream, lineterminator="\n")
        writer.writerow(fields)
        for k, values in sorted(rows.items()):
            writer.writerow([*k, *(v for site in sites for v in values.get(site, ("", "")))])
    print(
        len({k[0] for k in rows}), "recipes,", len(rows), "products, warmup and measurement seconds", window
    )


def evaluate_matrix(root, *, warmup=90, seconds=60):
    """Share one simulation across independent production counters on different surfaces."""
    from collections import defaultdict

    from fbg.validation.simulation import test

    sites = catalog().data["surfaces"]
    lab = "recipe-matrix"
    studies = {site: Coverage(root / site, lab, True, warmup, seconds) for site in sites}
    tasks = defaultdict(dict)
    for site in sites:
        for name, job in examples(site):
            tasks[name][site] = job
    for i, (name, group) in enumerate(tasks.items(), 1):
        cases = [md for site, job in group.items() if (md := studies[site].draft(name, job))]
        if cases:
            result = test(cases, warmup, seconds, job=lab, quiet=True, activity=True)
            for case in result["cases"]:
                studies[case["surface"]].record(result | {"cases": [case]})
        for site in group:
            studies[site].checkpoint()
        print(i, "/", len(tasks), name, len(cases), "locations", flush=True)
    for study in studies.values():
        study.retry()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path, help="directory containing one coverage run per surface")
    parser.add_argument("-o", "--out", type=Path, required=True)
    parser.add_argument("--run", action="store_true", help="generate and measure the entire matrix first")
    args = parser.parse_args()
    if args.run:
        evaluate_matrix(args.root)
    export(args.root, args.out)


if __name__ == "__main__":
    main()
