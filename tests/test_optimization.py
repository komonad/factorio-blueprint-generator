import unittest
from fractions import Fraction
from types import SimpleNamespace

from fbg.board import STACK, Board, E, S, check_quality, encode
from fbg.config import Job
from fbg.reports.analytics import measured_towers
from fbg.reports.audit import beacon_delta, check_output, restore
from fbg.reports.handload import mode, summary
from fbg.reports.lanes import surface_usage
from fbg.routing.manifold import patterns, place
from fbg.routing.matching import match_pairs, pair_sources, reset
from fbg.routing.redistribute import assignment
from fbg.routing.router import RoutingError
from fbg.solver.allocation import pivot
from fbg.synthesis.cells import Cell, Pin, Port, Settings, hand_candidates
from fbg.synthesis.graph import Graph, split


class MatchingTests(unittest.TestCase):
    def test_equal_rate_partition_can_have_three_rows_or_two_equal_lanes(self):
        p = SimpleNamespace(rules=SimpleNamespace(belt_rate=lambda item: 240))
        for full, count in ((False, 3), (True, 4)):
            with self.subTest(full=full):
                graph = Graph(p, Settings())
                graph._row = lambda item, q: q <= 3
                sink = Port("iron-plate", Fraction(9), Pin(1, 0), full=full)
                inputs = graph._partition(sink)
                self.assertEqual(len(graph.cells), count - 1)
                self.assertEqual([v.rate for v in inputs], [Fraction(9, count)] * count)
                for cell in graph.cells:
                    self.assertEqual(sum(t.rate for t in cell.inputs), cell.outputs[0].rate)

    def test_optimal_disjoint_matching(self):
        pairs = match_pairs(4, [(0, 1, 10), (0, 2, 6), (1, 3, 7)])
        self.assertEqual(set(pairs), {(0, 2), (1, 3)})
        self.assertEqual(match_pairs(7, []), [])

    def test_source_capacity_and_reset(self):
        p = SimpleNamespace(raw=("stone",), inputs={"stone": 270}, providers={})
        g = Graph(p, Settings())
        for i, rate in enumerate((147, 83, 40)):
            c = Cell("row")
            c.inlet("stone", Fraction(rate), Pin(0, 0))
            g.add(c, False)
            c.x, c.y = 80, 10 + i
            g.external.append(c.inputs[0])
        reset(g)
        self.assertEqual(len(pair_sources(g, 210, 12)), 1)
        self.assertEqual(len(g.external), 2)
        self.assertEqual(sum(t.rate for t in g.external), 270)
        self.assertLessEqual(max(t.rate for t in g.external), 210)
        reset(g)
        self.assertEqual(len(g.cells), 3)
        self.assertEqual(len(g.edges), 0)
        self.assertEqual(len(g.external), 3)
        g.audit()

    def test_rates_and_cardinality(self):
        data = ([[0, 2, 3], [4, 1, 0]], [1, 2], [8, 11], [9, 8, 2], {0: [0], 1: [1]})
        sol = assignment(*data, {0: (8, 8), 1: (11, 11)})
        self.assertEqual(sol, [[1], [0, 2]])
        self.assertIsNone(assignment(*data, {0: (0, 6), 1: (11, 11)}))

    def test_pivot_is_local(self):
        node = split("stone", [80, 90])
        node.x, node.y, node.index = 10, 24, 7
        g = SimpleNamespace(cells=[node])
        cuts = set()
        banks = {}
        change = pivot(g, RoutingError("collision", sites=[(10, 25)]), cuts, banks, {"stone": 5})
        self.assertEqual(change["node"], 7)
        self.assertIn((7, 10, 24), cuts)
        self.assertFalse(banks)
        change = pivot(g, RoutingError("collision", sites=[(1, 5)]), cuts, banks, {"stone": 5})
        self.assertEqual(change["bank"], "stone")
        self.assertGreater(banks["stone", 5], 0)


class AuditTests(unittest.TestCase):
    def test_tunnels_and_inventory(self):
        b = Board()
        b.tunnel((0, 0), (11, 0))
        b.tunnel((5, 3), (5, -6), "express")
        b.tunnel((7, 4), (7, -6), "pipe")
        restored = restore(encode(b.blueprint("crossing")))
        self.assertEqual(b.metrics(), restored.metrics())
        self.assertEqual(set(b.jumps), set(restored.jumps))
        b.entities.pop()
        with self.assertRaises(ValueError):
            restore(encode(b.blueprint("unpaired")))

    def test_tower_delta(self):
        def tower(m, t, c):
            return dict(
                beacons=t, machines=m, contacts=c, towers_per_machine=c / m, coverage_per_beacon=c / t
            )

        ref = tower(12, 20, 90)
        for target in (tower(9, 16, 62), tower(11, 20, 80), tower(21, 30, 90)):
            effects = beacon_delta(ref, target)
            self.assertAlmostEqual(sum(effects.values()), target["beacons"] - ref["beacons"])
        self.assertIsNone(beacon_delta(ref, dict(beacons=0, contacts=0)))
        summary = measured_towers([dict(position=dict(x=1, y=3), towers=[[1, 7]])], 2)
        self.assertEqual(summary["coverage"], 0.5)
        self.assertEqual(summary["tower_usage"][0], 1)

    def test_full_lane_consistency(self):
        data = dict(series=[0, 240, 240], total=480, lanes=[240, 240], rate=240, target=240, passed=True)
        check_output(data, 1, 2, False)
        with self.assertRaises(ValueError):
            check_output(data | dict(lanes=[239, 241]), 1, 2, False)
        with self.assertRaises(ValueError):
            check_output(data | dict(series=[0, 239, 241]), 1, 2, False)

    def test_surface_counters(self):
        case = dict(
            counts={"turbo-transport-belt": 2, "express-transport-belt": 1, "turbo-underground-belt": 4},
            snapshots=6,
            surface_lanes=[[0.5, 0.5, 4, 6, 12, 24], [1.5, 0.5, 1, 0, 2, 0], [2.5, 0.5, 0, 0, 0, 0]],
        )
        usage = surface_usage(case)
        self.assertEqual((usage["idle"], usage["one_lane"], usage["both_lanes"]), (1, 1, 1))
        self.assertAlmostEqual(usage["occupied_fraction"], 11 / 36)
        case["surface_lanes"].pop()
        with self.assertRaises(ValueError):
            surface_usage(case)


class QualityTests(unittest.TestCase):
    def test_quality_inventory(self):
        b = Board()
        t = b.beacon(0, 0)
        b.belt(3, 0, E)
        b.source(4, 1, "coal")
        self.assertEqual(check_quality(b.entities), 2)
        self.assertEqual(b.occ[3, 0].get("quality", "normal"), "normal")
        bad = Board().add("decider-combinator", 7, 1, quality="legendary")
        with self.assertRaises(ValueError):
            check_quality([bad])
        report = dict(equipment={"legendary": 1, "normal": 2}, module_qualities={"legendary": 2})
        check_quality(b.entities, report)
        with self.assertRaises(ValueError):
            check_quality(b.entities, report | dict(equipment={"legendary": 2, "normal": 1}))
        with self.assertRaises(ValueError):
            check_quality(b.entities, report | dict(module_qualities={"epic": 2}))
        t["items"][0]["id"]["quality"] = "epic"
        with self.assertRaises(ValueError):
            check_quality(b.entities)
        t["items"][0]["id"]["quality"] = "legendary"
        del t["quality"]
        with self.assertRaises(ValueError):
            check_quality(b.entities)

    def test_low_load(self):
        for obj in ("cost", "arms", "balanced"):
            for usage in ("feed", "extract", "direct"):
                kind, quality, count = hand_candidates(usage, 1, 2, Settings(objective=obj))
                self.assertEqual((quality, count), ("legendary", 1))
        b = Board()
        ent = b.arm(1, 2, S, STACK)
        hand = dict(
            name=STACK,
            quality="legendary",
            position=ent["position"],
            items={"iron-plate": 60},
            source_name="turbo-transport-belt",
            destination_name="assembling-machine-3",
            moved=60,
            rate=1,
        )
        self.assertEqual(mode(hand), "feed")
        self.assertEqual(summary([hand])["below_five"], 1)


class ManifoldTests(unittest.TestCase):
    def test_input_limits(self):
        for key, k in (("coal", 0), ("stone", 2.5), ("water", 1), ("coal", True)):
            with self.assertRaises(ValueError):
                Job(floor={"inlets": {key: k}}).check()
        with self.assertRaisesRegex(ValueError, "at least 3"):
            list(patterns([120, 240, 120, Fraction(1, 10)], 2))

    def test_flow_conservation(self):
        needs = [150, 179, 150, 150, 79]
        available = list(patterns(needs, 3))
        self.assertTrue(available)
        for network in available:
            current = [
                236 if network.first <= i < network.first + network.count else 0 for i in range(len(needs))
            ]
            used = set()
            for x, i in sorted((x, i) for i, x in enumerate(network.columns) if x):
                self.assertFalse({(x, i), (x, i + 1)} & used)
                used.update({(x, i), (x, i + 1)})
                current[i] -= network.transfers[i]
                current[i + 1] += network.transfers[i]
                self.assertTrue(all(0 <= v <= 240 for v in current))
            self.assertEqual(current, needs)
        b = Board()
        outlets = place(b, "coal", 8, needs, 3)
        self.assertEqual([p.y for p in outlets], list(range(8, 13)))
        self.assertEqual(sum(1 for x, y in b.occ if x == 0), 3)
        check_quality(b.entities)
