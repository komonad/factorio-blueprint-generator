import io
import json
import unittest
from contextlib import redirect_stdout

from fbg.cli import main
from fbg.config import Job
from fbg.synthesis.eligibility import limitations, require_layout
from fbg.validation.throughput import failures, passed


class ProfileTests(unittest.TestCase):
    def invoke(self, *args):
        output = io.StringIO()
        with redirect_stdout(output):
            self.assertEqual(main(list(args)), 0)
        return json.loads(output.getvalue())

    def test_surface_restricts_recipe_and_matches_output(self):
        data = dict(
            surface="vulcanus",
            raw=["tungsten-carbide", "tungsten-plate", "molten-copper"],
            per_min={"metallurgic-science-pack": 1200},
        )
        job = Job.from_dict(data)
        plan, _ = job.plan()
        self.assertEqual(plan.inputs, {"tungsten-carbide": 24, "tungsten-plate": 16, "molten-copper": 1600})
        self.assertFalse(list(limitations(plan)))
        self.assertEqual(json.loads(json.dumps(job.goals())), data)
        with self.assertRaisesRegex(ValueError, "surface conditions"):
            Job.from_dict(data | {"surface": "nauvis"}).plan()

    def test_catalog_distinguishes_probability_from_static_counts(self):
        data = self.invoke("recipes", "uranium-processing", "--game", "base", "--json")
        rec = data["recipes"]["uranium-processing"]
        self.assertEqual(data["game"], "base")
        self.assertIn("random output", rec["excluded"])
        self.assertIn("uranium-235", rec["shared_probability"])

    def test_base_and_feedback_plans_report_limits_before_layout(self):
        base = self.invoke("plan", "--game", "base", "--target", "iron-chest=60")
        self.assertIn("iron-ore", base["summary"]["inputs"])
        self.assertIsNone(base["lower_bound"])
        self.assertTrue(base["layout_limitations"])
        p = self.invoke("plan", "--target", "uranium-235=60", "--raw", "uranium-238")
        self.assertEqual(
            p["summary"]["startup_blocked"], {"kovarex-enrichment-process": {"uranium-235": 40}}
        )
        self.assertIsNone(p["lower_bound"])

    def test_no_robot_network_in_space_or_unheated_aquilo_verification(self):
        p, _ = Job(per_min={"iron-chest": 60}, surface="space-platform").plan()
        require_layout(p)
        with self.assertRaisesRegex(ValueError, "roboports"):
            require_layout(p, construction=True)
        p, _ = Job(per_min={"iron-chest": 60}, surface="aquilo").plan()
        with self.assertRaisesRegex(ValueError, "heat network"):
            require_layout(p)

    def test_invalid_specifications_are_actionable(self):
        for bad in [
            dict(raw="coal"),
            dict(raw=["fake-input"]),
            dict(per_min=[]),
            dict(unknown_option=1),
            dict(game="banana"),
            dict(surface="moon"),
            dict(per_min={"stone-brick": "1/0"}),
            dict(copies=True),
            dict(levels={"invented": 2}),
            dict(strict=1),
            dict(floor=[]),
            dict(design="foo"),
            dict(raw=None),
        ]:
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                Job.from_dict(bad)

    def test_full_belt_requires_both_lanes_and_every_second(self):
        self.assertFalse(passed([236, 244], [240, 240], 240))
        self.assertFalse(passed([240, 240], [239, 241], 240))
        self.assertTrue(passed([240, 240], [240, 240], 240))
        self.assertEqual(failures([116, 124], 120), 0)
        self.assertEqual(failures([116, 124], 120, True), 1)
