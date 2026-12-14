import unittest

from fbg.board import Board, encode
from fbg.config import Job
from fbg.placement.beacons import Demand, capacities, release_quantum, solve
from fbg.placement.heating import install, screen, startup_seconds
from fbg.placement.thermal import PIPE, SOURCE, check, place_source, setpoint, verify_record
from fbg.planning.catalog import catalog
from fbg.search import settings
from fbg.solver.discharge import prepare
from fbg.synthesis.cells import Settings, release_settings
from fbg.synthesis.eligibility import require_layout
from fbg.synthesis.graph import Graph
from fbg.validation.simulation import spec


class HeatingTests(unittest.TestCase):
    def setUp(self):
        self.watts = catalog(surface="aquilo").data["heat_watts"]

    def test_diagonal_consumption_and_orthogonal_connections(self):
        b = Board()
        place_source(b, (3, 2), 2, "solid-fuel", setpoint(10_000, 3))
        b.belt(5, 4)
        b.add(PIPE, 6, 3)
        with self.assertRaisesRegex(ValueError, "disconnected"):
            check(b.entities, self.watts, b.wires)
        b.add(PIPE, 5, 2)
        with self.assertRaisesRegex(ValueError, "disconnected"):
            check(b.entities, self.watts, b.wires)
        b.add(PIPE, 5, 3)
        result = check(b.entities, self.watts, b.wires)
        self.assertEqual(result["watts"], 10_000)
        self.assertEqual(result["longest_path"], 3)
        self.assertEqual(result["fuel_per_s"], 10_000 / 30_000_000)
        self.assertGreater(startup_seconds(b.entities, self.watts), 0)

    def test_auto_warmup_accounts_for_long_pipes_and_explicit_duration(self):
        b = Board()
        place_source(b, (3, 0), 0, "solid-fuel", 400)
        for x in range(5, 205):
            b.add(PIPE, x, 0)
        job = Job(surface="aquilo")
        self.assertGreater(job.warmup_for(b.entities), job.warmup_for())
        self.assertEqual(Job(warmup=67).warmup_for(b.entities), 67)

    def test_missing_feed_or_unregulated_tower_is_invalid(self):
        b = Board()
        place_source(b, (3, 2), 2, "solid-fuel", setpoint(10_000, 0))
        b.belt(5, 4)
        self.assertEqual(check(b.entities, self.watts, b.wires)["sources"], 1)
        with self.assertRaisesRegex(ValueError, "feedback"):
            check(b.entities, self.watts)
        b.occ[1, 2]["control_behavior"]["circuit_condition"]["constant"] = 995
        with self.assertRaisesRegex(ValueError, "feedback"):
            check(b.entities, self.watts, b.wires)
        with self.assertRaisesRegex(ValueError, "no heat network"):
            check([e for e in b.entities if e["name"] != SOURCE], self.watts, b.wires)
        b.add("heat-interface", 3, 5)
        with self.assertRaisesRegex(ValueError, "debug heat interface"):
            check(b.entities, self.watts, b.wires)

    def test_pooling_requires_aligned_tower_ports(self):
        b = Board()
        place_source(b, (3, 0), 0, "solid-fuel", setpoint(0, 0))
        place_source(b, (3, 3), 3, "solid-fuel", setpoint(0, 0))
        self.assertEqual(check(b.entities, self.watts, b.wires)["capacity_watts"], 80_000_000)
        place_source(b, (3, 7), 7, "solid-fuel", setpoint(0, 0))
        with self.assertRaisesRegex(ValueError, "share a heat network"):
            check(b.entities, self.watts, b.wires)

    def test_coverage_respects_interface_columns_and_serialization(self):
        b = Board()
        b.source(0, 0, "iron-plate")
        b.path((1, 0), (8, 0))
        b.sink(8, 0, "iron-plate")

        def probe():
            return spec("cold", encode(b.blueprint("Plate")), [("iron-plate", 30)], surface="aquilo")

        with self.assertRaisesRegex(ValueError, "no heat network"):
            probe()
        summary = install(b, self.watts)
        self.assertEqual(summary, probe()["heating"])
        self.assertEqual(summary["sources"], 1)
        self.assertEqual(summary["consumers"], 7)
        self.assertEqual(summary["watts"], 70000)
        self.assertEqual({p for p in b.occ if p[0] == 8}, {(8, 0)})
        self.assertEqual(sum(x == 0 for x, _ in b.occ), 2)
        self.assertLessEqual(b.metrics()["height"], 5)

    def test_evidence_binds_the_planet_load_and_duration(self):
        expected = dict(
            consumers=7, watts=70_000, sources=1, freezing_c=30, fuel_per_s=0.039, heat_joules=30_000_000
        )
        evidence = expected | dict(
            planet="aquilo",
            freezable=8,
            checked_ticks=3600,
            frozen_ticks=0,
            fueled_sources=1,
            ready_tick=500,
            minimum_c=45,
            maximum_c=91,
            startup_fuel=50,
            fuel_used=1,
            feeder_fuel=0.25,
            initial_c=15,
            prototype_watts=70_000,
            net_watts=70_000,
            stored_delta_j=25_800_000,
            fuel_per_s=0.03900000000000001,
        )
        verify_record("aquilo", expected, evidence, 60)
        for key, value in (
            ("planet", "nauvis"),
            ("watts", 700),
            ("freezable", 6),
            ("checked_ticks", 3599),
            ("frozen_ticks", 1),
            ("minimum_c", 29),
            ("initial_c", 50),
            ("fueled_sources", 0),
            ("ready_tick", 0),
            ("prototype_watts", 70_300),
            ("startup_fuel", 0),
            ("fuel_used", float("nan")),
            ("fuel_per_s", 0.04),
            ("net_watts", 0),
            ("stored_delta_j", 0),
        ):
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, "heating evidence"):
                verify_record("aquilo", expected, evidence | {key: value}, 60)

    def test_mandatory_belt_approaches_need_heat_before_routing(self):
        b = Board()
        forced = {(x, y) for x in range(2, 5) for y in range(3)}
        with self.assertRaisesRegex(ValueError, "heater site"):
            screen(b, self.watts, forced, 7)
        # A free diagonal contact is sufficient even when all four sides carry belts.
        screen(b, self.watts, forced - {(2, 0)}, 7)
        b.belt(2, 0)
        with self.assertRaisesRegex(ValueError, "heater site"):
            screen(b, self.watts, forced - {(2, 0)}, 7)

    def test_returning_fluid_row_has_one_cooling_stage(self):
        job = Job(
            per_min={"cryogenic-science-pack": 1200},
            surface="aquilo",
            raw=("lithium-plate", "ice", "fluoroketone-cold"),
        )
        p, _ = job.plan()
        require_layout(p)
        graph = prepare(Graph(p, settings(job, 0, p)[0]).lower())
        rows = [c.details["recipe"] for c in graph.cells if "recipe" in c.details]
        self.assertCountEqual(rows, ["fluoroketone-cooling", "cryogenic-science-pack"])
        self.assertEqual(p.inputs["fluoroketone-cold"], 20)
        self.assertEqual(p.runs["fluoroketone-cooling"], 2)

    def test_independent_arms_cannot_pool_partial_stacks(self):
        job = Job(
            per_min={"cryogenic-science-pack": 1200},
            surface="aquilo",
            raw=("lithium-plate", "ice", "fluoroketone-cold"),
            strict=True,
        )
        p, _ = job.plan()
        g = Graph(p, settings(job, 0, p)[0], strict=job.strict).lower()
        cell = next(c for c in g.cells if c.kind == "row")
        recipe, q, units = cell.needs[0]
        quantum = release_quantum(g, cell, recipe)
        self.assertAlmostEqual(quantum, 4 / 3)
        group = Demand(recipe, float(q), units, fixed=(4, 4), packet=quantum)
        sites = {(i * 3, 0): [(0, i % 2)] for i in range(9)}
        (balanced,) = capacities([group], sites, [(0, 0), (3, 0), (6, 0)], 0.05)
        self.assertGreater(balanced["slack"], 0)
        self.assertEqual((balanced["whole_packets"], balanced["required_packets"]), (4, 5))
        selected, _ = solve([group], sites, 0.05)
        (result,) = capacities([group], sites, selected, 0.05)
        self.assertEqual(result["whole_packets"], 5)
        self.assertEqual(len(selected), 3)
        self.assertGreater(result["slack"], 0)
        g.strict = False
        self.assertEqual(release_quantum(g, cell, recipe), 0)

    def test_small_outlet_releases_whole_stacks_without_limiting_full_belts(self):
        p, _ = Job(per_min={"iron-plate": 1200, "steel-plate": 14400}).plan()
        cfg = Settings()
        self.assertEqual(release_settings(p, "iron-plate", 10, cfg), {"override_stack_size": 4})
        self.assertEqual(release_settings(p, "iron-plate", 20, cfg), {"override_stack_size": 4})
        self.assertEqual(release_settings(p, "iron-plate", 24, cfg), {"override_stack_size": 12})
        self.assertFalse(release_settings(p, "iron-plate", 45, cfg))
        self.assertFalse(release_settings(p, "steel-plate", 10, cfg))
        self.assertFalse(release_settings(p, "copper-plate", 10, cfg))
        self.assertFalse(release_settings(p, "copper-plate", 8, cfg))
        self.assertEqual(release_settings(p, "copper-plate", 7.5, cfg), {"override_stack_size": 4})
