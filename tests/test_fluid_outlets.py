import json
import unittest
from pathlib import Path

from fbg.benchmarks.array import evaluate
from fbg.board import Board, encode, is_outlet
from fbg.config import Job
from fbg.placement.poles import Grid
from fbg.planning.area import capacity_bound
from fbg.planning.model import LEVELS
from fbg.reports.audit import check_output, restore
from fbg.routing.interface import check_edge
from fbg.search import settings
from fbg.synthesis.eligibility import limitations
from fbg.synthesis.graph import Graph
from fbg.validation.simulation import spec
from fbg.validation.throughput import check_totals, continuity, failures
from fbg.validation.utilization import physical_flows, reconcile, record_hidden_outputs

EXAMPLES = Path(__file__).resolve().parents[1] / "examples"


class LiquidLayoutTests(unittest.TestCase):
    def test_joint_output_and_site_choice_reach_the_layout_graph(self):
        for key, site, rates in [
            ("lava", "vulcanus", {"molten-iron": 1000, "stone": 40}),
            ("condensation", "vulcanus", {"water": 1000}),
            ("propellants", "space-platform", {"thruster-fuel": 600, "thruster-oxidizer": 600}),
        ]:
            with self.subTest(key=key):
                job = Job.from_dict(json.loads((EXAMPLES / (key + ".json")).read_bytes()))
                plan, _ = job.plan()
                self.assertEqual(plan.surface, site)
                self.assertEqual(plan.outlets(), rates)
                self.assertEqual(plan.outlet_counts(), dict.fromkeys(rates, 1))
                self.assertEqual(capacity_bound(plan, Grid(), False)["minimum_interface"], len(plan.inputs))
                graph = Graph(plan, settings(job, 0, plan)[0]).lower()
                self.assertCountEqual([k for cell in graph.cells for k in cell.board.sinks.values()], rates)

    def test_terminal_pipe_is_an_outlet_on_the_right_boundary(self):
        b = Board()
        b.source(0, 1, "ice")
        b.machine(4, 2, "ice-melting")
        drain = b.fluid(8, 2, "water", outlet=True)
        self.assertTrue(is_outlet(drain))
        doc = b.blueprint("melt")
        self.assertEqual(doc["blueprint"]["icons"][0]["signal"], dict(type="fluid", name="water"))
        text = encode(doc)
        copy = restore(text)
        self.assertEqual(b.sinks, copy.sinks)
        self.assertEqual(check_edge(copy.entities), 0)
        (out,) = spec("melt", text, [("water", 600)])["sinks"]
        self.assertEqual(out["fluid_products"]["ice-melting"]["amount"], 20)
        b.pipe(8, 4, "water")
        with self.assertRaisesRegex(ValueError, "outlet edge"):
            check_edge(b.entities)
        drain["infinity_settings"]["percentage"] = 1
        with self.assertRaisesRegex(ValueError, "invalid"):
            spec("melt", encode(b.blueprint("melt")), [("water", 600)])

    def test_terminal_measurements_require_unique_local_production(self):
        b = Board()
        b.fluid(8, 2, "water", outlet=True)
        with self.assertRaisesRegex(ValueError, "no local producer"):
            spec("water", encode(b.blueprint("water")), [("water", 10)])
        b.machine(4, 2, "ice-melting")
        b.fluid(8, 5, "water", outlet=True)
        with self.assertRaisesRegex(ValueError, "repeated"):
            spec("water", encode(b.blueprint("water")), [("water", 10)] * 2)
        b.fluid(0, 2, "water")
        with self.assertRaisesRegex(ValueError, "external source"):
            spec("water", encode(b.blueprint("water")), [("water", 10)] * 2)

    def test_water_demand_cannot_drain_the_supply_to_another_machine(self):
        job = Job.from_dict(
            dict(
                surface="space-platform",
                raw=["ice", "carbon"],
                per_min={"thruster-fuel": 3600, "water": 600},
            )
        )
        plan, _ = job.plan()
        self.assertIn("water consumed by thruster-fuel", " ".join(limitations(plan)))


class LiquidCounterTests(unittest.TestCase):
    def test_reserve_covers_partial_and_zero_deliveries(self):
        rate = continuity([31, 0, 4, 7, 0, 25, 0, 0, 35], 10, "water")
        self.assertEqual(
            rate, dict(minimum_s=0, maximum_s=35, short_seconds=6, longest_zero_s=2, buffer_units=34)
        )
        self.assertEqual(continuity([12.5, 10.5], 10, "water")["buffer_units"], 0)
        with self.assertRaisesRegex(ValueError, "invalid"):
            continuity([0, float("nan")], 10, "water")

    def test_delivery_uses_net_production_after_inventory_change(self):
        output = dict(
            name="water",
            series=[0, 600.25, 599.75],
            rate=600,
            target=600,
            inventory=dict(start=12.5, end=32.5),
            lanes=[],
            produced=1220,
            total=1200,
            passed=True,
        )
        check_output(output, 1, 2, False)
        with self.assertRaisesRegex(ValueError, "criterion"):
            check_output(output, 1, 2, True)
        for change in [
            dict(total=1220),
            dict(produced=1200),
            dict(lanes=[600, 600]),
            dict(inventory={}),
            dict(series=[0, 1201, -1]),
        ]:
            with self.subTest(change=change), self.assertRaises(ValueError):
                check_totals(output | change, 1, 2)
        for v in (float("inf"), float("nan"), True, -1):
            with self.assertRaises(ValueError):
                failures([v], 600, item="water")
        self.assertEqual(failures([600 - 1e-8], 600, True, item="water"), 0)

    def test_replica_array_checks_each_fluid_with_fractional_samples(self):
        specimen = dict(sinks=[dict(name="water", rate=600)], entities=3, modules=0)
        cfg = dict(rows=1, cols=1, check=120, rounds=0, strict=True)
        out = dict(item="water", target=600, samples=[601.25, 599.75])
        plot = dict(x=0, y=0, outputs=[out], errors=[], entities=3, modules=0)
        report = dict(plots=[plot])
        self.assertEqual(evaluate(report, cfg, specimen)["failures"], 1)
        self.assertTrue(evaluate(report, cfg | {"strict": False}, specimen)["passed"])
        out["item"] = specimen["sinks"][0]["name"] = "ice"
        with self.assertRaisesRegex(ValueError, "samples"):
            evaluate(report, cfg, specimen)

    def test_returned_coolant_counts_only_ordinary_crafts(self):
        m = dict(
            recipe="cryogenic-science-pack",
            name="cryogenic-plant",
            beacons=2,
            speed=40,
            crafts=12,
            ordinary_crafts=4,
        )
        out = dict(name="fluoroketone-hot", produced=12, reported=0)
        case = dict(
            machines=[m],
            outputs=[out],
            flows={
                "fluoroketone-hot": dict(produced=0, used=0),
                "fluoroketone-cold": dict(produced=0, used=12),
                "cryogenic-science-pack": dict(produced=12, used=0),
            },
        )
        self.assertFalse(reconcile(case, LEVELS, 60))
        flows = physical_flows(case)
        self.assertEqual(flows["fluoroketone-hot"]["produced"], 12)
        self.assertEqual(flows["fluoroketone-cold"]["used"], 24)
        self.assertEqual(case["flows"]["fluoroketone-hot"]["produced"], 0)
        out["produced"] = 36
        with self.assertRaisesRegex(ValueError, "counters disagree"):
            reconcile(case, LEVELS, 60)
        del m["ordinary_crafts"]
        with self.assertRaisesRegex(ValueError, "ordinary"):
            reconcile(case, LEVELS, 60)
        with self.assertRaisesRegex(ValueError, "ordinary"):
            physical_flows(case)

    def test_packaging_keeps_the_raw_statistics_and_adjustment_separate(self):
        m = dict(
            recipe="empty-sulfuric-acid-barrel", name="assembling-machine-3", beacons=2, speed=40, crafts=20
        )
        out = dict(name="barrel", produced=0)
        case = dict(
            machines=[m],
            outputs=[out],
            flows={
                k: dict(produced=0, used=0) for k in ("sulfuric-acid-barrel", "sulfuric-acid", "barrel")
            },
        )
        record_hidden_outputs(case)
        record_hidden_outputs(case)
        self.assertEqual((out["reported"], out["produced"]), (0, 20))
        self.assertFalse(reconcile(case, LEVELS, 60))
        self.assertEqual(physical_flows(case)["sulfuric-acid-barrel"]["used"], 20)
        self.assertEqual(case["flow_adjustments"]["sulfuric-acid-barrel"], dict(used=20))
        case["flow_adjustments"]["sulfuric-acid-barrel"]["used"] = 0
        with self.assertRaisesRegex(ValueError, "adjustments"):
            reconcile(case, LEVELS, 60)
        record_hidden_outputs(case)
        out["produced"] += 1
        with self.assertRaisesRegex(ValueError, "item counters"):
            reconcile(case, LEVELS, 60)
