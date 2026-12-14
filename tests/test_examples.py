"""Public task files use the same parsers and mass checks as the command line."""

import json
import unittest
from pathlib import Path

from fbg.config import Job
from fbg.planning.network import solve

EXAMPLES = Path(__file__).resolve().parents[1] / "examples"


class ExampleTests(unittest.TestCase):
    def test_material_balance_and_site_jobs(self):
        tasks = sorted(EXAMPLES.glob("*.json"))
        self.assertTrue(tasks)
        for path in tasks:
            with self.subTest(task=path.name):
                data = json.loads(path.read_bytes())
                if "recycle" in data:
                    # A closed disposal loop requires the native planning model.
                    with self.assertRaisesRegex(ValueError, "unknown job fields.*recycle"):
                        Job.read(path)
                    continue
                if "sites" not in data:
                    job = Job.read(path)
                    plan, _ = job.plan()
                    plan.check()
                    self.assertEqual(plan.targets, job.rates)
                    continue
                result = solve(data)
                self.assertEqual(result["sites"].keys(), data["sites"].keys())
                for site, local in result["sites"].items():
                    with self.subTest(surface=site):
                        self.assertFalse(local["layout_limitations"])
                        job = Job.from_dict(local["job"])
                        plan, _ = job.plan()
                        plan.check()
                        self.assertEqual(plan.surface, site)
                        self.assertEqual(
                            {k: float(v) for k, v in plan.inputs.items()},
                            local["production"]["inputs"],
                        )
