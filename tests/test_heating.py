import unittest
from types import SimpleNamespace

from fbg.board import Board, encode
from fbg.config import Job
from fbg.placement.beacons import Demand, capacities, release_quantum, solve
from fbg.placement.heating import (
    PIPE,
    SOURCE,
    check,
    conflicts,
    install,
    reserve,
    screen,
    source_site,
    verify_record,
)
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
        b.add(SOURCE, 0, 0, temperature=1000, mode="at-least")
        b.belt(1, 1)
        self.assertEqual(check(b.entities, self.watts)["watts"], 10000)
        b.add(PIPE, -1, 1)
        with self.assertRaisesRegex(ValueError, "disconnected"):
            check(b.entities, self.watts)
        b.add(PIPE, -1, 0)
        self.assertEqual(check(b.entities, self.watts)["pipes"], 2)
        b.entities[0]["temperature"] = 0
        with self.assertRaisesRegex(ValueError, "heat interface"):
            check(b.entities, self.watts)

    def test_source_position_follows_a_folded_pipe(self):
        pipe = {(x, y) for x in range(7) for y in (0, 2)} | {(6, 1)}
        site = source_site(pipe)
        self.assertEqual(site, (6, 1))
        b = Board()
        b.add(SOURCE, *site, temperature=1000, mode="at-least")
        for p in pipe - {site}:
            b.add(PIPE, *p)
        self.assertEqual(check(b.entities, self.watts)["longest_path"], 7)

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
        self.assertEqual({p for p in b.occ if p[0] in (0, 8)}, {(0, 0), (8, 0)})
        self.assertLessEqual(b.metrics()["height"], 2)

    def test_evidence_binds_the_planet_load_and_duration(self):
        expected = dict(consumers=7, watts=70000)
        evidence = dict(planet="aquilo", watts=70000, freezable=8, checked_ticks=3600, frozen_ticks=0)
        verify_record("aquilo", expected, evidence, 60)
        for key, value in (
            ("planet", "nauvis"),
            ("watts", 700),
            ("freezable", 6),
            ("checked_ticks", 3599),
            ("frozen_ticks", 1),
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

    def test_conflict_cut_avoids_fixed_tiles(self):
        b = Board()
        for y in range(3):
            b.source(0, y, "iron-plate")
            b.path((1, y), (4, y))
            b.sink(4, y, "iron-plate")
        b.tags["fixed_tiles"] = {(2, 1), (1, 1), (3, 1)}
        cuts = conflicts(b, self.watts)
        self.assertTrue(cuts)
        self.assertEqual(len(reserve(cuts, set())), 1)
        self.assertTrue(all(not c & b.tags["fixed_tiles"] for c in cuts))
        b.tags["fixed_tiles"] = set(b.occ)
        with self.assertRaisesRegex(ValueError, "heater site"):
            conflicts(b, self.watts)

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
        p = SimpleNamespace(targets={"iron-plate": 20, "steel-plate": 240}, rules=catalog())
        cfg = Settings()
        self.assertEqual(release_settings(p, "iron-plate", 10, cfg), {"override_stack_size": 4})
        self.assertEqual(release_settings(p, "iron-plate", 20, cfg), {"override_stack_size": 4})
        self.assertEqual(release_settings(p, "iron-plate", 24, cfg), {"override_stack_size": 12})
        self.assertFalse(release_settings(p, "iron-plate", 45, cfg))
        self.assertFalse(release_settings(p, "steel-plate", 10, cfg))
        self.assertFalse(release_settings(p, "copper-plate", 10, cfg))
        self.assertFalse(release_settings(p, "copper-plate", 8, cfg))
        self.assertEqual(release_settings(p, "copper-plate", 7.5, cfg), {"override_stack_size": 4})
