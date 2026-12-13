import unittest
from fractions import Fraction as F

from fbg.config import Job
from fbg.planning.catalog import catalog, chance
from fbg.planning.model import Plan
from fbg.synthesis.eligibility import limitations
from fbg.validation.utilization import fuel_usage


class ProductionTests(unittest.TestCase):
    def test_recovery_reduces_makeup_even_for_external_coolant(self):
        for mode in ("fixed", "auto", "milp"):
            job = Job(
                per_min={"cryogenic-science-pack": 1200},
                raw=("ice", "lithium-plate", "fluoroketone-cold"),
                planner=mode,
                surface="aquilo",
            )
            p, _ = job.plan()
            self.assertEqual(p.inputs["fluoroketone-cold"], 20)
            self.assertEqual(p.runs["fluoroketone-cooling"], 2)
            details = p.summary()["operations"]["cryogenic-science-pack"]
            self.assertEqual(details["inputs"]["fluoroketone-cold"], 40)
            self.assertEqual(details["outputs"]["fluoroketone-hot"], 20)
            p.check()

    def test_shared_draws_use_the_width_of_each_interval(self):
        options = dict(surface="fulgora", raw=("scrap",), expected=True)
        with self.assertRaises(ValueError):
            Plan(**options).solve({"holmium-ore": 1})
        p = Plan(**options, byproducts=True).solve({"holmium-ore": 1})
        recipe = p.rules.recipes["scrap-recycling"]
        self.assertEqual(chance(recipe, "holmium-ore"), F(1, 100))
        self.assertEqual(p.inputs, {"scrap": 100})
        self.assertEqual(p.surplus["steel-plate"], 4)
        self.assertEqual(len(p.surplus), 11)
        self.assertTrue(any("probabilistic" in issue for issue in limitations(p)))
        p.check()

    def test_independent_roll_applies_after_productivity(self):
        item = "metallic-asteroid-chunk"
        p = Plan(raw=(item,), surface="space-platform", expected=True).solve({"iron-ore": 100})
        self.assertEqual(p.inputs[item], F(11, 6))
        self.assertEqual(p.runs["metallic-asteroid-crushing"], F(10, 3))
        self.assertTrue(p.summary()["operations"]["metallic-asteroid-crushing"]["expected_output"])
        self.assertFalse(p.surplus)

    def test_joint_production_exports_are_explicit(self):
        job = Job(surface="vulcanus", per_min={"iron-plate": 1200}, raw=("lava", "calcite"))
        with self.assertRaises(ValueError):
            job.plan()
        job.byproducts = True
        p, _ = job.plan()
        self.assertEqual(p.surplus, {"stone": F(16, 5)})
        self.assertEqual(p.inputs["lava"], 64)
        self.assertEqual(p.outlets(), {"iron-plate": 20, "stone": F(16, 5)})
        self.assertFalse(list(limitations(p)))
        p.check()

    def test_burner_power_at_zero_and_four_beacons(self):
        rules = catalog(surface="gleba")
        r = "agricultural-science-pack"
        self.assertEqual(rules.fuel(r, 0, "biochamber", 4), ("nutrients", F(21, 10)))
        self.assertEqual(rules.fuel(r, 4, "biochamber", 4), ("nutrients", F(112, 645)))
        p = Plan(raw=("pentapod-egg", "nutrients", "bioflux"), surface="gleba").solve({r: 20})
        self.assertEqual(p.inputs["pentapod-egg"], 8)
        self.assertEqual(p.inputs["nutrients"], 8 * rules.fuel(r, 8, "biochamber", 4)[1])
        self.assertFalse(list(limitations(p)))
        p.check()
        sample = {
            "machines": [
                {},
                {"fuel": "nutrients", "fuel_used": 45.5},
                {"fuel": "nutrients", "fuel_used": 14.5},
            ]
        }
        self.assertEqual(fuel_usage(sample, 30), {"nutrients": 2})

    def test_burner_ingredient_and_fuel_sum_and_keep_seed(self):
        p = Plan(surface="gleba", raw=("water", "nutrients")).solve({"pentapod-egg": 1})
        self.assertEqual(p.startup(), {"pentapod-egg": {"pentapod-egg": 1}})
        self.assertEqual(p.runs["pentapod-egg"], F(2, 5))
        self.assertGreater(p.inputs["nutrients"], 12)
        p.check()
