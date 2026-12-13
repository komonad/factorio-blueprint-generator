import unittest
from fractions import Fraction as F

from fbg.planning.balance import column, eliminate
from fbg.planning.catalog import catalog, product_amount
from fbg.planning.model import Plan
from fbg.planning.optimizer import choose


class ProductionTests(unittest.TestCase):
    def test_catalyst_is_ignored_per_product(self):
        recipe = catalog().recipes["kovarex-enrichment-process"]
        self.assertEqual(product_amount(recipe, "uranium-235", 2), 42)
        self.assertEqual(product_amount(recipe, "uranium-238", 2), 2)
        for p in (
            Plan(raw=("uranium-238",)).solve({"uranium-235": 1}),
            choose({"uranium-235": 1}, raw=("uranium-238",)).plan,
        ):
            p.check()
            name = "kovarex-enrichment-process"
            self.assertEqual(p.runs[name], F(2, 3))
            self.assertEqual(p.inputs, {"uranium-238": 2})
            self.assertEqual(p.startup(), {name: {"uranium-235": 40}})
            self.assertEqual(
                p.summary()["operations"][name]["net_s"], {"uranium-235": 1, "uranium-238": -2}
            )
            self.assertAlmostEqual(p.materials()["uranium-238"]["internal_supply_s"][name], 4 / 3)

    def test_joint_products_and_priming_inventory(self):
        # Three legendary productivity modules in an oil refinery add 75%.
        target = {"heavy-oil": F(455, 4), "light-oil": 35, "petroleum-gas": F(35, 2)}
        raw = ("coal", "steam")
        for p in (Plan(raw=raw).solve(target), choose(target, raw=raw).plan):
            self.assertEqual(p.runs, {"coal-liquefaction": 1})
            self.assertEqual(p.inputs, {"coal": 10, "steam": 50})
            self.assertEqual(p.startup(), {"coal-liquefaction": {"heavy-oil": 25}})
            self.assertEqual(p.output("coal-liquefaction", "heavy-oil"), F(555, 4))

    def test_exemption_does_not_require_identical_input_name(self):
        p = Plan(surface="aquilo")
        self.assertEqual(p.output("cryogenic-science-pack", "fluoroketone-hot"), 3)
        self.assertGreater(p.output("cryogenic-science-pack", "cryogenic-science-pack"), 1)

    def test_no_free_supply_from_barrel_loops(self):
        for solve in (
            lambda: Plan(raw=("barrel",)).solve({"water": 1}),
            lambda: choose({"water": 1}, raw=("barrel",)),
        ):
            with self.assertRaises(ValueError):
                solve()

    def test_finite_equations_with_feedback(self):
        rates = eliminate([({"x": 2, "y": -1}, 3), ({"y": 2, "x": -1}, 1)], {"x", "y"})
        self.assertEqual(rates, {"x": F(7, 3), "y": F(5, 3)})
        self.assertIsNone(eliminate([({"x": 1, "y": -1}, 0)], {"x", "y"}))
        with self.assertRaises(ValueError):
            eliminate([({"x": 1}, 1), ({"x": 1}, 2)], {"x"})

    def test_profile_inventory_and_surface_conditions(self):
        self.assertEqual(len(catalog("base").data["recipes"]), 217)
        self.assertEqual(len(catalog().data["recipes"]), 662)
        self.assertEqual(catalog("base").belt_capacity, 45)
        self.assertEqual(catalog().belt_capacity, 240)
        self.assertIn("iron-chest", catalog().recipes)
        self.assertIn("random output", catalog().excluded["uranium-processing"])
        self.assertNotIn("metallurgic-science-pack", catalog().recipes)
        self.assertIn("metallurgic-science-pack", catalog(surface="vulcanus").recipes)
        self.assertIn("space-science-pack", catalog(surface="space-platform").recipes)
        self.assertFalse(catalog(surface="space-platform").allows("roboport"))

    def test_all_single_recipe_balances(self):
        for game in ("base", "space-age"):
            for surface in catalog(game).data["surfaces"]:
                p = Plan(game=game, surface=surface)
                for r in p.rules.recipes:
                    with self.subTest(game=game, surface=surface, recipe=r):
                        net = column(p, r)
                        targets = {k: q for k, q in net.items() if q > 0}
                        inputs = {k: -q for k, q in net.items() if q < 0}
                        plan = Plan(
                            game=game,
                            surface=surface,
                            raw=tuple(inputs),
                            alternatives=dict.fromkeys(targets, r),
                        ).solve(targets)
                        self.assertEqual(plan.runs, {r: 1})
                        self.assertEqual(plan.inputs, inputs)
                        plan.check()

    def test_base_rates_have_no_quality_or_space_age_research(self):
        plan = Plan(game="base").solve({"iron-gear-wheel": 1})
        self.assertEqual(plan.factor("iron-gear-wheel"), F(7, 5))
        self.assertIn("iron-ore", plan.inputs)
        self.assertNotIn("casting-iron-gear-wheel", plan.runs)
        self.assertEqual(plan.levels, {})
