import csv
import json
import tempfile
import unittest
from contextlib import redirect_stdout
from hashlib import sha256
from io import StringIO
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

from fbg.benchmarks import matrix
from fbg.benchmarks.coverage import examples
from fbg.board import decode, encode
from fbg.planning.catalog import catalog
from fbg.runtime import write_json


def sample(case, warmup, seconds):
    (sink,) = case["sinks"]
    out = dict(
        name=sink["name"],
        target=sink["rate"],
        lanes=[4 * seconds, 4 * seconds],
        series=[0] * warmup + [8] * seconds,
        rate=8,
        minimum=8,
        total=8 * seconds,
        passed=True,
    )
    measured = dict(
        id=case["id"],
        surface=case["surface"],
        properties=case["properties"],
        environment=dict(kind="planet", name=case["surface"]),
        blueprint_sha256=sha256(case["text"].encode()).hexdigest(),
        machines=[],
        outputs=[out],
        errors=[],
        passed=True,
    )
    if h := case.get("heating"):
        measured["heating"] = dict(
            h,
            planet=case["surface"],
            freezable=h["consumers"],
            initial_c=15,
            minimum_c=40,
            maximum_c=80,
            net_watts=h["watts"],
            prototype_watts=h["watts"],
            stored_delta_j=0,
            checked_ticks=seconds * 60,
            frozen_ticks=0,
            fueled_sources=h["sources"],
            ready_tick=warmup * 60,
            fuel_used=h["fuel_per_s"] * seconds,
            startup_fuel=5,
            feeder_fuel=0,
        )
    return measured


class MatrixTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.dest = self.root / "table.csv"
        self.cold = self.root / "aquilo"
        self.record = self.cold / "measurements" / "1.json"
        sites = ["nauvis", "aquilo"]
        jobs = {site: dict(examples(site))["accumulator"] for site in sites}
        rules = SimpleNamespace(data=catalog().data | {"surfaces": sites})
        self.enterContext(patch.object(matrix, "catalog", lambda **kw: catalog(**kw) if kw else rules))
        self.enterContext(patch.object(matrix, "examples", lambda site: [("accumulator", jobs[site])]))
        self.log = self.enterContext(redirect_stdout(StringIO()))

        def measure(cases, warmup, seconds, *, job, quiet, activity):
            self.assertTrue(quiet and activity and all(c["native"] for c in cases))
            self.assertEqual(job, f"test-matrix-{warmup}")
            return dict(
                warmup=warmup,
                seconds=seconds,
                strict=False,
                levels=jobs[cases[0]["surface"]].levels,
                version={"base": rules.data["version"]},
                cases=[sample(c, warmup, seconds) for c in cases],
            )

        with patch("fbg.validation.simulation.test", side_effect=measure):
            matrix.evaluate_matrix(self.root, lab="test-matrix")

    def test_each_surface_reports_its_window_without_changing_product_columns(self):
        matrix.export(self.root, self.dest)
        for site, warmup in (("nauvis", 90), ("aquilo", 660)):
            self.assertIn(f"{site} {warmup}s warmup, 60s measurement", self.log.getvalue())
        with self.dest.open(encoding="utf8", newline="") as stream:
            header, row = csv.reader(stream)
        self.assertEqual(
            header,
            [
                "recipe",
                "product",
                "target_s",
                "nauvis_mean_s",
                "nauvis_minimum",
                "aquilo_mean_s",
                "aquilo_minimum",
            ],
        )
        self.assertEqual(row, ["accumulator", "accumulator", "7.5", "8.00000", "8", "8.00000", "8"])

    def test_mixed_measurement_lengths_and_within_surface_drift_prevent_export(self):
        report = json.loads(self.record.read_bytes())
        write_json(self.record, report | dict(warmup=90))
        with self.assertRaisesRegex(ValueError, "sampling conditions on aquilo"):
            matrix.export(self.root, self.dest)
        path = self.cold / "coverage.json"
        write_json(path, json.loads(path.read_bytes()) | dict(seconds=20))
        with self.assertRaisesRegex(ValueError, "duration differs"):
            matrix.export(self.root, self.dest)
        self.assertFalse(self.dest.exists())

    def test_cold_record_requires_thaw_and_matching_fuel_and_consumers(self):
        report = json.loads(self.record.read_bytes())
        (case,) = report["cases"]
        heating = case["heating"]
        for change in (
            None,
            dict(frozen_ticks=1),
            dict(ready_tick=660 * 60 + 1),
            dict(fuel_used=0),
            dict(pipes=0),
        ):
            case["heating"] = heating | change if change else None
            write_json(self.record, report)
            with self.subTest(change=change), self.assertRaisesRegex(ValueError, "aquilo/accumulator"):
                matrix.export(self.root, self.dest)
        self.assertFalse(self.dest.exists())

    def test_debug_heat_source_is_detected_even_with_matching_hashes(self):
        path = self.cold / "drafts" / "accumulator" / "layout" / "blueprint.txt"
        blueprint = decode(path.read_text(encoding="utf8").strip())
        tower = next(e for e in blueprint["blueprint"]["entities"] if e["name"] == "heating-tower")
        tower["name"] = "heat-interface"
        text = encode(blueprint)
        path.write_text(text, encoding="utf8")
        digest = sha256(text.encode()).hexdigest()
        report = json.loads(self.record.read_bytes())
        report["cases"][0]["blueprint_sha256"] = digest
        write_json(self.record, report)
        path = self.cold / "coverage.json"
        summary = json.loads(path.read_bytes())
        summary["recipes"]["accumulator"]["blueprint_sha256"] = digest
        write_json(path, summary)
        with self.assertRaisesRegex(ValueError, "debug heat interface"):
            matrix.export(self.root, self.dest)
        self.assertFalse(self.dest.exists())
