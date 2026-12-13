import unittest
from fractions import Fraction

from fbg.board import Board
from fbg.config import Job
from fbg.planning.model import PROD, SPEED, Plan, installed_rate
from fbg.planning.optimizer import choose
from fbg.synthesis.switching import compatible


class EquipmentTests(unittest.TestCase):
    def test_mixed_loadout_is_identical_in_plan_and_blueprint(self):
        r = "automation-science-pack"
        for n in range(5):
            p = Plan(productivity_modules={r: n}).solve({r: 120})
            e = Board().machine(0, 0, r, plan=p)
            self.assertEqual(installed_rate(r, 8, e), p.capacity(r, 8))
            slots = {
                slot["stack"]: v["id"]["name"] for v in e["items"] for slot in v["items"]["in_inventory"]
            }
            self.assertEqual([slots[i] for i in range(4)], [PROD] * n + [SPEED] * (4 - n))
            self.assertTrue(all(v["id"]["quality"] == "legendary" for v in e["items"]))

    def test_price_units_do_not_override_primary_material_savings(self):
        for auto in (False, True):
            for price in (1e3, 0.1, 1e-6, 1e-12):
                with self.subTest(auto=auto, price=price):
                    result = choose(
                        {"steel-plate": 20},
                        raw=("molten-iron",),
                        prices={"molten-iron": price},
                        objective="inputs",
                        automatic=auto,
                    )
                    self.assertEqual(result.plan.inputs["molten-iron"], Fraction(4000, 21))
                    self.assertAlmostEqual(result.value / price, 4000 / 21)
                    self.assertAlmostEqual(result.bound / price, 4000 / 21)

    def test_zero_priced_inputs_leave_a_machine_tiebreak(self):
        result = choose(
            {"steel-plate": 20},
            raw=("molten-iron",),
            prices={"molten-iron": 0},
            objective="inputs",
            automatic=True,
        )
        self.assertEqual((result.value, result.bound), (0, 0))
        self.assertEqual(set(result.plan.runs), {"casting-steel"})

    def test_speed_is_economical_without_beacons(self):
        counts = []
        for towers in (0, 1, 2, 3):
            choice = choose(
                {"automation-science-pack": 15},
                raw=("iron-gear-wheel", "copper-plate"),
                objective="machines",
                automatic=True,
                towers=towers,
            )
            counts.append(choice.plan.modules("automation-science-pack"))
            self.assertEqual(choice.plan.summary(towers)["minimum_machines"], sum(choice.counts.values()))
        self.assertEqual(counts, [0, 2, 3, 4])

    def test_input_limit_and_explicit_loadout(self):
        job = Job(
            per_min={"automation-science-pack": 7200},
            planner="auto",
            productivity_modules={"automation-science-pack": 2},
            raw=("iron-gear-wheel", "copper-plate"),
            buildings={"automation-science-pack": "assembling-machine-3"},
        )
        plan, _ = job.plan()
        self.assertEqual(plan.inputs["copper-plate"], 80)
        job.input_limits_s = {"copper-plate": 79}
        with self.assertRaises(ValueError):
            job.plan()
        job.productivity_modules = {}
        plan, _ = job.plan()
        self.assertLessEqual(plan.inputs["copper-plate"], 79)

    def test_automatic_search_changes_equipment_and_keeps_the_request(self):
        job = Job(per_min={"steel-plate": 1200}, planner="auto", objective="cost")
        p, solver = job.plan()
        self.assertGreater(solver["variants"], 1)
        self.assertEqual(p.modules("casting-steel"), 2)
        self.assertFalse(job.buildings)
        self.assertFalse(job.productivity_modules)
        self.assertEqual(p.summary(), job.plan()[0].summary())

    def test_one_physical_machine_has_one_loadout(self):
        p = Plan(productivity_modules={"casting-iron": 1})
        self.assertFalse(compatible(p, ["casting-iron", "casting-iron-gear-wheel"]))
        for r, n in [("inserter", 1), ("iron-gear-wheel", 5), ("casting-iron", -1)]:
            with self.subTest(recipe=r, n=n), self.assertRaises(ValueError):
                Plan(productivity_modules={r: n}).solve({"automation-science-pack": 1})
