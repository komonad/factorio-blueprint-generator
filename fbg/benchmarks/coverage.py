"""Exercise isolated recipes using the same layout and game paths as the CLI."""

from __future__ import annotations

import argparse
from collections import Counter
from contextlib import redirect_stdout
from dataclasses import dataclass, field, replace
from fractions import Fraction
from pathlib import Path

from fbg.config import Job
from fbg.planning.catalog import catalog
from fbg.planning.model import Plan
from fbg.reports.audit import audited
from fbg.runtime import write_json
from fbg.search import NoLayoutError, run
from fbg.synthesis.eligibility import limitations
from fbg.validation.simulation import native_site, replay, test


def examples(surface=None):
    """One local crafting step per recipe, with bounded belt demand for each material."""
    seen = set()
    for site in (surface,) if surface else catalog().data["surfaces"]:
        model = Plan(surface=site)
        rules = model.rules
        for name, recipe in rules.recipes.items():
            outputs = recipe["outputs"].keys()
            if name in seen or not outputs or len(outputs - rules.fluids) > 1:
                continue
            inputs = model.ingredients(name)
            if rules.machines[model.building(name)].get("planning_only"):
                continue
            if outputs & inputs.keys():
                continue
            seen.add(name)
            # Nominal load is at most five crafts/s and 75% of a belt per solid.
            amounts = {item: model.output(name, item) for item in outputs}
            belt_limits = (
                Fraction(45 * rules.belt_rate(k), q)
                for k, q in (dict(inputs) | amounts).items()
                if k not in rules.fluids
            )
            crafts = min(300, int(min(belt_limits, default=300)))
            yield (
                name,
                Job.from_dict(
                    dict(
                        surface=site,
                        per_min={item: str(amount * crafts) for item, amount in amounts.items()},
                        raw=list(inputs),
                        recipes=dict.fromkeys(outputs, name),
                    )
                ),
            )


def outlets(case, targets):
    results = {t["name"]: dict(mean_s=t["rate"], minimum=t["minimum"]) for t in case["outputs"]}
    if len(results) != len(case["outputs"]) or results.keys() != targets.keys():
        raise ValueError("incomplete or repeated product in single-recipe measurement")
    return results


@dataclass
class Coverage:
    out: Path
    lab: str
    native: bool
    warmup: int = 90
    seconds: int = 60
    attempts: int = 8
    rows: dict = field(default_factory=dict, init=False)
    jobs: dict = field(default_factory=dict, init=False)

    def __post_init__(self):
        if self.out.exists() and (not self.out.is_dir() or any(self.out.iterdir())):
            raise ValueError("use a new or empty output directory")
        self.out.mkdir(parents=True, exist_ok=True)

    def checkpoint(self):
        counts = dict(Counter(row["status"] for row in self.rows.values()))
        write_json(
            self.out / "coverage.json",
            dict(
                game=catalog().data["version"],
                warmup=self.warmup,
                seconds=self.seconds,
                native=self.native,
                attempts=self.attempts,
                counts=counts,
                recipes=self.rows,
            ),
        )
        return counts

    def record(self, result):
        pending = {}
        for case in result["cases"]:
            name = case["id"]
            row = self.rows.get(name)
            if not row or name in pending or row["surface"] != case["surface"] or row["status"] != "draft":
                raise ValueError("unexpected measurement for recipe or site")
            pending[name] = dict(
                status="passed" if case["passed"] else "shortfall" if not case["errors"] else "invalid",
                environment=case["environment"],
                outlets=outlets(case, row["targets_s"]),
                errors=case["errors"],
                blueprint_sha256=case["blueprint_sha256"],
            )
        write_json(self.out / "measurements" / f"{len(self.rows)}.json", result)
        for name, record in pending.items():
            self.rows[name].update(record)

    def draft(self, name, task):
        job = self.jobs[name] = replace(
            task,
            attempts=self.attempts,
            warmup=self.warmup,
            seconds=self.seconds,
            sample=min(48, self.seconds),
            job=self.lab,
        )
        row = self.rows[name] = dict(
            surface=job.surface,
            targets_s={k: float(v) for k, v in job.rates.items()},
        )
        if issues := list(limitations(job.plan()[0])):
            row.update(status="unsupported", issues=issues)
            return None
        path = self.out / "drafts" / name
        path.mkdir(parents=True)
        with (path / "search.log").open("w", encoding="utf-8") as log, redirect_stdout(log):
            try:
                selected = run(job, path / "layout", layout_only=True)
            except NoLayoutError:
                row.update(status="unrouted")
                return None
        md, _ = replay(path / "layout", name)
        row.update(status="draft", area=selected["metrics"]["area"])
        if self.native:
            md["native"] = True
        return md

    def retry(self):
        for name, row in self.rows.items():
            if row["status"] != "shortfall":
                continue
            folder = self.out / "retries" / name
            folder.mkdir(parents=True)
            with (folder / "search.log").open("w", encoding="utf8") as log, redirect_stdout(log):
                try:
                    run(self.jobs[name], folder / "verified")
                except NoLayoutError:
                    continue
            audit = audited(folder / "verified")
            specimen, verified = replay(folder / "verified", name)
            if self.native and not native_site(specimen):
                verified = test(
                    [specimen | {"native": True}],
                    self.warmup,
                    self.seconds,
                    job=self.lab,
                    quiet=True,
                    activity=True,
                )
                write_json(folder / "native.json", verified)
                if not verified["cases"][0]["passed"]:
                    continue
            row["draft"] = {key: row[key] for key in ("blueprint_sha256", "outlets", "area", "errors")}
            row.update(
                status="recovered",
                blueprint_sha256=audit["sha256"],
                environment=verified["cases"][0]["environment"],
                outlets=outlets(verified["cases"][0], row["targets_s"]),
                area=audit["metrics"]["area"],
                errors=[],
            )
            self.checkpoint()


def evaluate(
    out, *, warmup=90, seconds=60, batch=24, attempts=8, offline=False, surface=None, native=False
):
    if offline and native:
        raise ValueError("native surface tests require the game")
    if min(batch, warmup, seconds, attempts) < 1:
        raise ValueError("positive windows, attempts and batch size required")
    lab = f"recipe-coverage-{surface}" if surface else "recipe-coverage"
    study = Coverage(out, lab, native, warmup, seconds, attempts)
    pending = []

    def checkpoint():
        if pending:
            study.record(test(pending, warmup, seconds, job=lab, quiet=True, activity=True))
            pending.clear()
        print(len(study.rows), study.checkpoint(), flush=True)

    for name, task in examples(surface):
        md = study.draft(name, task)
        if md and not offline:
            pending.append(md)
        if len(study.rows) % batch == 0 or (md and pending and native_site(md)):
            checkpoint()
    checkpoint()
    study.retry()
    return study.rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("-o", "--out", type=Path, required=True)
    parser.add_argument(
        "--native", action="store_true", help="test each layout on its actual planet or orbital platform"
    )
    parser.add_argument("--offline", action="store_true", help="only synthesize and reload the drafts")
    parser.add_argument(
        "--surface",
        choices=tuple(catalog().data["surfaces"]),
        help="test every eligible recipe on this surface, including those available elsewhere",
    )
    parser.add_argument("--attempts", type=int, default=8)
    parser.add_argument("--warmup", type=int, default=90)
    parser.add_argument("--seconds", type=int, default=60)
    parser.add_argument("--batch", type=int, default=24)
    args = parser.parse_args()
    rows = evaluate(**vars(args))
    accepted = ("draft",) if args.offline else ("passed", "recovered")
    return int(not rows or any(r["status"] not in accepted for r in rows.values()))


if __name__ == "__main__":
    raise SystemExit(main())
