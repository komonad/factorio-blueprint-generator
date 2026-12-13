import unittest
from fractions import Fraction
from pathlib import Path
from tempfile import TemporaryDirectory

from fbg.config import Job
from fbg.planning.model import MAXIMUM, Plan, crafts, pareto, yield_factor
from fbg.planning.recipes import PACKS
from fbg.reports.metrics import input_index, price, select
from fbg.runtime import write_json
from fbg.search import settings


class BalanceTests(unittest.TestCase):
    def test_exact_flows_and_reset(self):
        plan = Plan().solve()
        self.assertEqual(set(plan.targets), set(PACKS))
        self.assertEqual(plan.inputs["stone"], Fraction(5800, 3))
        self.assertTrue(all(isinstance(v, Fraction) for v in plan.runs.values()))
        plan.solve({"iron-gear-wheel": 200})
        self.assertEqual(dict(plan.inputs), {"molten-iron": 800})
        self.assertEqual(dict(plan.runs), {"casting-iron-gear-wheel": 80})
        plan.check()
        plan.inputs["coal"] += Fraction(1, 10**12)
        with self.assertRaises(ValueError):
            plan.check()

    def test_rates_and_research(self):
        job = Job(per_min={"electronic-circuit": "12000"})
        p, _ = job.plan()
        self.assertEqual(p.targets["electronic-circuit"], 200)
        self.assertEqual(p.inputs["molten-iron"], Fraction(3200, 11))
        self.assertEqual(p.inputs["molten-copper"], Fraction(2400, 11))
        self.assertLess(crafts("electronic-circuit", 5), crafts("electronic-circuit", 6))
        self.assertLessEqual(yield_factor("processing-unit", MAXIMUM), 4)

    def test_milp_and_limits(self):
        p, proof = Job(planner="milp", objective="inputs").plan()
        p.check()
        self.assertAlmostEqual(proof["value"], proof["bound"], places=5)
        self.assertLess(input_index(p.inputs), input_index(Plan().solve().inputs))
        with self.assertRaises(ValueError):
            Job(input_limits_s={"stone": 1933}).plan()
        with self.assertRaises(ValueError):
            Job(input_limits_s={"stone": 1933}, planner="milp").plan()

    def test_oil_endpoints(self):
        a, b = (Plan().solve(oil=k) for k in ("crude", "water"))
        for plan in (a, b):
            self.assertFalse({"heavy-oil", "light-oil", "petroleum-gas"} & plan.inputs.keys())
            plan.check()
        self.assertLess(a.inputs["crude-oil"], b.inputs["crude-oil"])
        self.assertLess(b.inputs["water"], a.inputs["water"])

    def test_bad_configurations(self):
        for spec in (
            dict(per_min={}),
            dict(per_min={"stone": 1}),
            dict(per_min={"heavy-oil": 1}),
            dict(per_min={"unknown": 1}),
            dict(max_arms=0),
            dict(warmup=3, stall=(2, 3)),
            dict(levels={"steel-plate": 100}),
            dict(input_prices={"stone": -1}),
            dict(floor={"gappp": 3}),
            dict(attempts=0),
        ):
            with self.subTest(spec=spec), self.assertRaises(ValueError):
                Job(**spec).plan()

    def test_serialized_options(self):
        with TemporaryDirectory() as root:
            path = Path(root) / "plan.json"
            write_json(
                path,
                dict(
                    per_min={"iron-gear-wheel": 60},
                    design={"fan_tails": [-1, 1]},
                    floor={"seed": 21},
                    stall=[10, 20],
                ),
            )
            job = Job.read(path)
            self.assertEqual(job.stall, (10, 20))
            cfg, f, _ = settings(job, 2)
            self.assertEqual(cfg.fan_tails, (-1, 1))
            self.assertEqual(f.seed, 23)
            self.assertIsInstance(hash(cfg), int)


class RankingTests(unittest.TestCase):
    def test_pareto_and_ties(self):
        values = [(1, 4), (2, 2), (3, 4), (3, 1), (2, 2)]
        self.assertEqual(pareto(values, lambda v: v), [(1, 4), (2, 2), (3, 1)])

    def test_area_window_is_anchored(self):
        def row(area, width, arms):
            return dict(
                metrics=dict(
                    area=area,
                    interface_width=width,
                    arms=arms,
                    cost_index=300,
                    underground_pairs=6,
                    parallel_columns=0,
                    beacons=2,
                    across_rows=1,
                )
            )

        options = [row(100, 10, 10), row(104, 8, 9), row(108, 6, 8)]
        self.assertIs(select(options, "area", 0.05), options[1])
        self.assertIs(select(options, "area", 0), options[0])
        self.assertIs(select(options, "arms", 0.05), options[2])
        self.assertEqual(price("beacon@legendary", {"beacon": 10}), 150)
        self.assertEqual(price("beacon@legendary", {"beacon@legendary": 10}), 10)
