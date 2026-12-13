import json
import unittest
from collections import Counter
from pathlib import Path
from tempfile import TemporaryDirectory

from fbg.benchmarks.array import evaluate, schedule
from fbg.benchmarks.continuous import read_chunks, verify_window, window
from fbg.benchmarks.repeat import bounds, orders, pairs
from fbg.board import Board, E
from fbg.objectives import choose
from fbg.placement.beacons import solve
from fbg.routing.router import Link, RoutingError, approaches
from fbg.synthesis.cells import Pin


class TimingTests(unittest.TestCase):
    def test_balanced_positions_and_predecessors(self):
        for size in (3, 4, 12):
            labels = [str(i) for i in range(size)]
            count = size * (1 + size % 2)
            rows = orders(labels, count, 211)
            self.assertEqual(orders(labels, count, 211), rows)
            for pos in range(size):
                self.assertEqual(set(Counter(r[pos] for r in rows).values()), {count // size})
            edges = Counter((a, b) for row in rows for a, b in zip(row, row[1:]))
            self.assertEqual(len(edges), size * (size - 1))
            self.assertEqual(set(edges.values()), {count // size})

    def test_one_run_is_not_a_rank(self):
        rows = [
            dict(name="a", metrics=dict(tick_us=4, area=103)),
            dict(name="b", metrics=dict(tick_us=5, area=100)),
        ]
        self.assertIsNone(bounds([2]))
        for evidence in [None, pairs({"a": [4], "b": [5], "alias": [4]}, {"alias": "a"})]:
            selected, _ = choose(rows, ["tick_us", "area"], evidence=evidence)
            self.assertEqual(selected["name"], "b")

    def test_control_width_and_tolerance(self):
        terms = dict(a=[100] * 24, b=[103] * 24, c=[111] * 24, copy=[104] * 24)
        data = pairs(terms, {"copy": "a"})
        self.assertAlmostEqual(data["noise_pct"], 4)
        self.assertEqual(data["comparisons"]["b"]["a"]["verdict"], "inconclusive")
        self.assertEqual(data["comparisons"]["a"]["c"]["verdict"], "faster")
        rows = [dict(name=n, metrics=dict(area=area)) for n, area in zip("abc", (12, 11, 10))]
        result, trace = choose(rows, ["tick_us", "area"], evidence=data)
        self.assertEqual(result["name"], "b")
        self.assertEqual(trace[0]["remaining"], ["a", "b"])
        tolerant, _ = choose(rows, [{"tick_us": 0.12}, "area"], evidence=data)
        self.assertEqual(tolerant["name"], "c")

    def test_paired_drift_and_missing_control(self):
        base = list(range(100, 124))
        data = dict(a=base, b=[v * 1.1 for v in base])
        self.assertEqual(pairs(data, {})["comparisons"]["a"]["b"]["verdict"], "inconclusive")
        self.assertAlmostEqual(pairs(data, {})["comparisons"]["b"]["a"]["delta_pct"], 10)
        with self.assertRaises(ValueError):
            pairs(dict(a=base, b=base[1:]), {})

    def test_consecutive_schedule_separates_probes(self):
        cfg = dict(timed=900, check=300, rounds=8, consecutive_s=166)
        a, ticks, starts = schedule(cfg, 665)
        self.assertEqual(a["check"], 166 * 60)
        self.assertEqual(a["rounds"], 0)
        self.assertEqual(starts[0], (665 + 166 + 1) * 60)
        self.assertGreater(ticks, starts[-1] + cfg["timed"])
        for first in starts:
            self.assertGreater(first - 665 * 60, a["check"])
            self.assertLess(first + cfg["timed"], a["check"] + a["timed"])


class OutletTests(unittest.TestCase):
    def test_partial_and_recovered_seconds(self):
        streams = {(1, 1): (((3, 4), "a", 240), [236, 244, 240, 240])}
        total = window(streams, 10, 10, 14)
        self.assertEqual(total["failures"], 2)
        self.assertEqual(total["defects"][0]["deviations"], [[11, 236], [12, 244]])
        self.assertEqual(total["items"]["a"]["mean"], 240)
        cfg = dict(cols=1, rows=1)
        verify_window(total, cfg, [("a", 240)], 10, 4)
        self.assertTrue(window(streams, 10, 12, 14)["passed"])
        with self.assertRaises(ValueError):
            window(streams, 10, 11, 16)
        total.update(defects=[], failures=0, passed=True)
        total["items"]["a"]["failures"] = 0
        with self.assertRaises(ValueError):
            verify_window(total, cfg, [("a", 240)], 10, 4)

    def test_fluid_streams_keep_fractions_and_orbit_across_chunks(self):
        spec = dict(
            entities=4,
            modules=1,
            sinks=[dict(name="water", rate=240)],
            surface="space-platform",
            native=True,
            orbit="gleba",
            properties={"gravity": 0},
        )
        cfg = dict(rows=1, cols=1, strict=True)
        outlet = dict(item="water", target=240, samples=[240 - 1e-8, 271.5])
        env = dict(kind="platform", orbit="gleba")
        plot = dict(
            x=0,
            y=0,
            entities=4,
            modules=1,
            properties=spec["properties"],
            environment=env,
            outputs=[outlet],
            errors=[],
        )
        with TemporaryDirectory() as temp:
            path = Path(temp) / "samples"

            def read():
                path.write_text(json.dumps(dict(second=32, plots=[plot], version={"base": "1"})) + "\n")
                return read_chunks(path, spec, cfg, 30, 32)

            data, end, _ = read()
            q = window(data, 30, 30, end, strict=True)
            self.assertTrue(q["passed"])
            self.assertEqual(q["items"]["water"]["maximum"], 271.5)
            verify_window(q, cfg, [("water", 240)], 30, 2)
            env["orbit"] = "nauvis"
            with self.assertRaisesRegex(ValueError, "native surface"):
                read()
            env["orbit"] = "gleba"
            outlet["samples"] = [240, float("nan")]
            with self.assertRaisesRegex(ValueError, "invalid outlet"):
                read()

    def test_outlet_samples_cannot_be_reused(self):
        spec = dict(entities=5, modules=1, sinks=[dict(name="a", rate=240)])
        cfg = dict(cols=1, rows=1, check=60, rounds=1, consecutive_s=4)
        outlet = dict(item="a", target=240, samples=[240, 240, 236, 240])
        row = dict(x=100, y=100, entities=5, modules=1, errors=[], outputs=[outlet])
        report = dict(plots=[row], elapsed=240)
        self.assertEqual(evaluate(report, cfg, spec)["failures"], 1)
        report["elapsed"] = 180
        with self.assertRaises(ValueError):
            evaluate(report, cfg, spec)
        outlet["samples"] = [240, 240]
        with TemporaryDirectory() as temp:
            path = Path(temp) / "series"

            def save(x):
                path.write_text(
                    json.dumps(dict(second=30, plots=[row]))
                    + "\n"
                    + json.dumps(dict(second=32, plots=[dict(row, x=x)], version={"base": "1"}))
                    + "\n"
                )

            save(100)
            data, end, _ = read_chunks(path, spec, cfg, 28, 32)
            self.assertTrue(window(data, 28, 28, end)["passed"])
            save(101)
            with self.assertRaises(ValueError):
                read_chunks(path, spec, cfg, 28, 32)


class ApproachTests(unittest.TestCase):
    def test_inlet_can_turn(self):
        board = Board()
        board.belt(1, 3, E)
        board.belt(6, 3, E)
        links = [Link(Pin(1, 3, E), Pin(6, 3, E), "stone", 12)]
        fixed, doors = approaches(board, links, 9, 8, turns=True)
        self.assertEqual(fixed, {(2, 3)})
        self.assertEqual(set(doors[0]), {(5, 3), (6, 2), (6, 4)})
        for p in [(5, 3), (6, 4)]:
            board.pipe(*p)
        fixed, doors = approaches(board, links, 9, 8, turns=True)
        self.assertIn((6, 2), fixed)
        self.assertFalse(doors)
        board.pipe(6, 2)
        with self.assertRaises(RoutingError):
            approaches(board, links, 9, 8, turns=True)

    def test_joint_selection_keeps_one_predecessor(self):
        pads = {(3, 4): [], (6, 4): []}
        anchors, _ = solve([], pads, costs=dict.fromkeys(pads, -2), approaches=[((4, 4), (5, 4))])
        self.assertEqual(len(anchors), 1)
