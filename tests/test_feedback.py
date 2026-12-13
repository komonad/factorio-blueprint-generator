import unittest
from types import SimpleNamespace

from fbg.benchmarks.array import evaluate, failures
from fbg.board import Board, E, S
from fbg.config import Job
from fbg.placement.poles import Grid
from fbg.planning.model import FURNACE, LEVELS, crafts
from fbg.routing.manifold import Network, compact, networks, place
from fbg.solver.balance import apply, reprioritize, trim
from fbg.solver.diagnose import plots, trace
from fbg.solver.feedback import path
from fbg.synthesis.cells import Cell, Pin
from fbg.validation.replicas import settings, verify


class FeedbackTests(unittest.TestCase):
    def test_inlet_headroom_includes_the_run_between_splitters(self):
        rates = (70, 70, 110, 150, 150, 80)
        plan = networks(rates, 3)[0]
        self.assertEqual(sum(rates) / 3, 210)
        self.assertEqual(max(map(abs, plan.transfers)), 140)
        self.assertEqual(plan.peak(rates), 230)
        order, plans = compact(rates, 3, 0.05)
        self.assertEqual(sorted(order), list(range(len(rates))))
        reordered = [rates[i] for i in order]
        self.assertLessEqual(plans[0].peak(reordered), 240 * 0.95)

    @staticmethod
    def furnace():
        c = Cell("row", index=0)
        unit = c.board.machine(5, 5, "stone-brick")
        c.needs = [("stone-brick", 1, [unit])]
        c.outlet("stone-brick", 1.5, Pin(5, 8))
        sink = Cell("goal", index=1)
        sink.inlet("stone-brick", 1.5, Pin(0, 0))
        c.outputs[0].owner = 0
        sink.inputs[0].owner = 1
        g = SimpleNamespace(
            cells=[c, sink],
            edges=[(c.outputs[0], sink.inputs[0])],
            p=SimpleNamespace(raw={"stone"}, levels=LEVELS),
        )
        case = dict(
            outputs=[dict(name="stone-brick", target=1.5, rate=1, passed=False)],
            machines=[
                dict(
                    position=unit["position"],
                    name=FURNACE,
                    recipe="stone-brick",
                    crafts=60,
                    states={"no_ingredients": 180},
                )
            ],
        )
        return g, case

    def test_empty_furnace_and_bonus_production(self):
        g, case = self.furnace()
        (r,) = trace(g, case, 60)["shortages"]
        self.assertEqual((r["item"], r["worst_wait_ticks"], r["required_s"]), ("stone", 180, 2))
        self.assertAlmostEqual(r["consumed_s"], 4 / 3)
        case["machines"][0]["crafts"] = 90
        self.assertFalse(trace(g, case, 60)["shortages"])

    def test_array_uses_elapsed_ticks_and_measured_positions(self):
        g, case = self.furnace()
        (m,) = case["machines"]
        p = dict(
            machines=[dict(position=m["position"], states=m["states"], crafts=60)],
            outputs=[dict(item="stone-brick", target=1.5, samples=[1] * 5)],
        )
        info, _ = next(plots(g, dict(elapsed=3600, plots=[p]), case))
        (r,) = info["diagnosis"]["shortages"]
        self.assertEqual((info["sampled_s"], info["elapsed_s"]), (5, 60))
        self.assertEqual(r["machines"], [(5, 5)])
        self.assertAlmostEqual(r["consumed_s"], 4 / 3)

    def test_priority_follows_starving_pickup(self):
        b = Board()
        g, _ = self.furnace()
        b.source(0, 4, "stone")
        b.add("turbo-splitter", 1, 4, E)
        b.add("turbo-splitter", 2, 3, E)
        b.belt(3, 2)
        b.belt(4, 2)
        b.belt(5, 2)
        b.arm(5, 3, S)
        b.machine(5, 5, "stone-brick")
        reason = dict(item="stone", path=[dict(recipe="stone-brick", cell=0)], machines=[(5, 5)])
        changes = path(b, g, reason)
        self.assertEqual(len(changes), 2)
        trial = apply(b, dict(priorities=changes))
        for p in [(1, 4), (2, 3)]:
            self.assertNotIn("output_priority", b.occ[p])
            self.assertEqual(trial.occ[p]["output_priority"], "left")

    def test_bank_heavy_branch(self):
        b = Board()
        plan = Network(0, 3, (3, 2, 1), (30, 110, 150))
        place(b, "stone", 2, [200, 150, 210, 150], 3, options=[plan])
        edits = reprioritize(b, "stone", share=True)
        self.assertEqual([v["output_priority"] for v in edits], ["left", "right", None])

    def test_peak_clipping_keeps_every_consumer_feasible(self):
        c = Cell("row", index=0)
        b = c.board
        m = b.machine(5, 5, "stone-brick")
        b.beacon(5, 10)
        b.beacon(5, 0)
        c.needs = [("stone-brick", float(crafts("stone-brick", 1)), [m])]
        g = SimpleNamespace(cells=[c], cfg=SimpleNamespace())
        edits = trim(b, g, "stone-brick", Grid())
        self.assertEqual(len(edits), 1)
        t = apply(b, dict(beacons=edits))
        self.assertEqual(sum(e["name"] == "beacon" for e in t.entities), 1)
        for y in (0, 10):
            b.machine(10, y, "stone-brick")
        self.assertEqual(trim(b, g, "stone-brick", Grid()), [])


class ReplicaTests(unittest.TestCase):
    def test_window_and_integrity(self):
        s = dict(width=220, height=77, entities=8, modules=2, sinks=[dict(name="iron-plate", rate=240)])
        cfg = settings(2, s)
        rows = [
            dict(
                x=i * cfg["dx"],
                y=0,
                entities=8,
                modules=2,
                errors=[],
                outputs=[dict(item="iron-plate", target=240, samples=[240] * 45)],
            )
            for i in range(2)
        ]
        proof = dict(settings=cfg, plots=rows, blueprint_sha256="A")
        proof["validation"] = evaluate(proof, cfg, s)
        job = Job(copies=2)
        verify(job, proof, s, "A")
        with self.assertRaises(ValueError):
            verify(job, proof, s, "B")
        rows[1]["outputs"][0]["samples"][20] = 236
        self.assertEqual(evaluate(proof, cfg, s)["failures"], 1)
        with self.assertRaises(ValueError):
            verify(job, proof, s, "A")
        self.assertEqual(failures([4, 8], 6), 0)
        self.assertEqual(failures([4, 8], 6, True), 1)
        self.assertEqual(failures([4, 4], 6), 1)

    def test_full_outlet_cannot_mask_an_interrupted_consumer(self):
        guard = dict(consumer=[3.5, 2.5], items=["gear", "steel"])
        s = dict(
            width=30,
            height=10,
            entities=30,
            modules=0,
            sinks=[dict(name="iron-plate", rate=240)],
            guards=[guard],
        )
        cfg = settings(1, s) | {"consecutive_s": 3}
        zero = dict.fromkeys(guard["items"], 0)
        row = dict(
            consumer=guard["consumer"],
            recipe="consumer",
            ticks=180,
            empty_ticks=zero.copy(),
            lack_ticks=zero.copy(),
            shortage_ticks=0,
        )
        plot = dict(
            x=0,
            y=0,
            entities=30,
            modules=0,
            errors=[],
            buffer_checks=[row],
            outputs=[dict(item="iron-plate", target=240, samples=[240] * 3)],
        )
        proof = dict(plots=[plot], elapsed=180)
        self.assertTrue(evaluate(proof, cfg, s)["passed"])
        row.update(shortage_ticks=2, missing={"pipe": 2})
        result = evaluate(proof, cfg, s)
        self.assertFalse(result["passed"])
        self.assertEqual(result["failures"], 0)
        self.assertEqual(result["buffer_defects"][0]["missing"], {"pipe": 2})
        row.update(shortage_ticks=0, missing={})
        row["empty_ticks"]["gear"] = 1
        self.assertFalse(evaluate(proof, cfg, s)["passed"])
        for bad in (
            [],
            [dict(row, ticks=179)],
            [dict(row, consumer=[2.5, 3.5])],
            [dict(row, lack_ticks={})],
            [dict(row, shortage_ticks=-1)],
        ):
            with self.subTest(record=bad), self.assertRaises(ValueError):
                evaluate(dict(proof, plots=[dict(plot, buffer_checks=bad)]), cfg, s)

    def test_replica_spacing(self):
        cfg = settings(32, dict(width=181, height=105))
        self.assertEqual((cfg["cols"], cfg["rows"], cfg["dx"], cfg["dy"]), (4, 8, 384, 224))
        self.assertGreaterEqual(settings(7, dict(width=111, height=150))["dy"], 262)
        with self.assertRaises(ValueError):
            Job(copies=0).check()
