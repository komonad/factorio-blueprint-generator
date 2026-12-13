"""Production quotas across whole pickups, shared lanes and joint planning."""

import json
import unittest
from fractions import Fraction as F
from pathlib import Path
from types import SimpleNamespace

from fbg.board import Board, N, S, opposite, tiles
from fbg.config import Job
from fbg.placement.floorplan import fold_sink
from fbg.placement.poles import Grid
from fbg.planning.network import solve
from fbg.planning.recipes import PACKS
from fbg.search import settings
from fbg.solver.metering import _gate_contacts, _preferred_lane, clock, install, probes
from fbg.synthesis.cells import Pin, Port
from fbg.synthesis.eligibility import limitations
from fbg.synthesis.graph import Graph, merge
from fbg.synthesis.providers import assign
from fbg.validation.throughput import meter_failures
from fbg.validation.utilization import supply_mix

EXAMPLE = Path(__file__).resolve().parents[1] / "examples" / "mixed-supply.json"


def pickup(rate, full=False):
    return Port("copper-cable", F(rate), Pin(0, 0), full)


def lower(job):
    p, _ = job.plan()
    return Graph(p, settings(job, 0, p)[0]).lower()


class ProviderTests(unittest.TestCase):
    def test_whole_pickups_avoid_a_join(self):
        ports = [pickup(q) for q in [5, 4, 3, 2]]
        groups = assign(ports, {"a": 6, "b": 8}, lambda *_: self.fail("unnecessary join"))
        self.assertEqual([p.rate for p in groups["a"]], [4, 2])
        self.assertEqual([p.rate for p in groups["b"]], [5, 3])
        for capacities in [{"a": 13}, {"a": 15}, {"a": 14, "b": 0}]:
            with self.assertRaises(ValueError):
                assign(ports, capacities, self.fail)

    def test_two_lanes_then_fractional_join(self):
        splits = []

        def join(port, first):
            splits.append((port.rate, first))
            return pickup(first), pickup(port.rate - first)

        quotas = {"a": 120, "b": F(210, 3), "c": F(10)}
        groups = assign([pickup(200, full=True)], quotas, join)
        self.assertEqual(splits[0], (200, 100))
        self.assertEqual({r: sum(t.rate for t in v) for r, v in groups.items()}, quotas)

    def test_mixed_graph_preserves_each_producer(self):
        g = lower(Job.read(EXAMPLE))
        self.assertFalse(list(limitations(g.p)))
        self.assertEqual(g.p.inputs, {"copper-plate": 20, "molten-copper": 130})
        (shared,) = (c for c in g.cells if c.details.get("mix"))
        self.assertEqual(sorted(t.rate for t in shared.inputs), [10, 110])
        cell = next(c for c in g.cells if c.needs)
        r, rate, machines = cell.needs[0]
        cell.needs[0] = (r, rate + 1, machines)
        with self.assertRaisesRegex(ValueError, "incorrect supply"):
            g.audit()

    def test_capped_imports_share_one_demand_with_the_local_recipe(self):
        example = json.loads(EXAMPLE.with_name("iron-imports.json").read_bytes())
        local = solve(example)["sites"]["fulgora"]
        self.assertFalse(local["layout_limitations"])
        job = Job.from_dict(local["job"])
        graph = lower(job)
        self.assertTrue(graph.p.mixed_solid("iron-plate"))
        self.assertEqual(graph.p.inputs["iron-plate"], 40)
        self.assertEqual(sum(t.rate for t in graph.external if t.item == "iron-plate"), 40)
        self.assertEqual(graph.p.summary()["operations"], local["production"]["operations"])
        self.assertTrue(any(c.details.get("mix") for c in graph.cells))
        sample = dict(
            machines=[dict(recipe="iron-plate", crafts=4800)],
            inputs=[dict(kind="item", a="iron-plate", lanes=[1200, 1200])],
        )
        row = supply_mix(sample, graph.p, 60)["iron-plate"]
        self.assertEqual({k: v["observed_s"] for k, v in row.items()}, {"external": 40, "iron-plate": 80})
        self.assertTrue(all(v["difference_items"] == 0 for v in row.values()))
        job.recipes.pop("iron-plate")
        with self.assertRaisesRegex(ValueError, "feasible"):
            job.plan()

    def test_site_and_network_agree_on_a_capped_raw_material_with_a_local_recipe(self):
        options = dict(
            raw=["iron-plate", "iron-ore"],
            recipes={"iron-plate": "iron-plate"},
            per_min={"iron-chest": 900},
            input_limits_s={"iron-plate": 40},
            input_prices={"iron-plate": 0.01},
        )
        local, _ = Job(surface="fulgora", objective="inputs", planner="auto", **options).plan()
        joint = solve(dict(sites={"fulgora": options}, routes=[], objective="inputs"))
        site = joint["sites"]["fulgora"]
        self.assertFalse(site["layout_limitations"])
        graph = lower(Job.from_dict(site["job"]))
        self.assertEqual(graph.p.inputs, {"iron-plate": 40, "iron-ore": F(160, 3)})
        self.assertEqual(graph.p.inputs, local.inputs)
        self.assertEqual(graph.p.runs, local.runs)

    def test_full_output_also_checks_recipe_shares(self):
        plan, _ = Job.read(EXAMPLE).plan()
        case = dict(
            machines=[
                dict(recipe="casting-copper-cable", crafts=7800),
                dict(recipe="copper-cable", crafts=6598),
            ]
        )
        row = supply_mix(case, plan, 120)["copper-cable"]["copper-cable"]
        self.assertEqual(row["planned_s"], 110)
        self.assertEqual(row["difference_items"], -4)
        case["machines"][0]["crafts"] = 12000
        case["machines"][1]["crafts"] = 2400
        row = supply_mix(case, plan, 120)["copper-cable"]["copper-cable"]
        self.assertEqual(row["observed_s"], 40)

    def test_exact_half_belt_per_recipe(self):
        job = Job.read(EXAMPLE)
        job.input_limits_s["copper-plate"] = "240/11"
        g = lower(Job.from_dict(job.goals()))
        self.assertEqual(g.p.inputs["molten-copper"], 120)
        self.assertFalse(any(c.details.get("mix") for c in g.cells))

    def test_site_replay_keeps_both_routes(self):
        example = json.loads(EXAMPLE.read_bytes())
        site = {k: example[k] for k in ("raw", "input_limits_s", "input_prices", "per_min")}
        site["input_limits_s"]["copper-plate"] = "117/7"
        result = solve(dict(sites={"fulgora": site}, routes=[], objective="inputs"))
        local = result["sites"]["fulgora"]
        self.assertFalse(local["layout_limitations"])
        job = Job.from_dict(local["job"])
        self.assertEqual(job.input_limits_s, {"copper-plate": "117/7", "molten-copper": "2073/14"})
        self.assertEqual(lower(job).p.summary()["operations"], local["production"]["operations"])

    def test_rational_limits_and_goals(self):
        data = json.loads(EXAMPLE.read_bytes())
        for value in (True, "1/0", "nan", -2, "-1/3", None):
            with self.subTest(value=value), self.assertRaisesRegex(ValueError, "input limit"):
                Job.from_dict(data | {"input_limits_s": {"copper-plate": value}})
        job = Job(per_min=dict.fromkeys(PACKS, "4/3"))
        self.assertEqual(Job.from_dict(job.goals()).rates, job.rates)

    def test_bounded_clock(self):
        self.assertEqual(clock(10), (1, 6))
        self.assertEqual(clock(F(393, 14)), (131, 280))
        tiny = F(1, 10**12)
        for rate in (0, tiny, -1, 121):
            with self.assertRaises(ValueError):
                clock(rate)
        precise = F(3, 7) + tiny
        self.assertLess(abs(60 * F(*clock(precise)) / precise - 1), 1e-6)

    def test_lane_priority_at_a_second_side_load(self):
        for turn, y, lane in ((N, 1, 4), (S, 3, 12)):
            with self.subTest(turn=turn):
                b = Board()
                for x in range(3, 8):
                    b.belt(x, 2)
                b.belt(8, 2, turn)
                b.belt(8, y)
                self.assertIsNone(_preferred_lane(b, (3, 2), {}))
                b.belt(8, 2 * y - 2, opposite(turn))
                self.assertEqual(_preferred_lane(b, (3, 2), {}), lane)

    def test_gate_can_move_across_a_tunnel_but_not_another_transfer(self):
        b = Board()
        b.belt(0, 1)
        b.belt(1, 1)
        b.tunnel((2, 1), (7, 1))
        self.assertEqual([p for p, _ in _gate_contacts(b, (7, 1), {})], [(1, 1), (0, 1)])
        self.assertFalse(list(_gate_contacts(b, (7, 1), {(2, 1): [object()]})))
        b.belt(2, 0, S)
        self.assertFalse(list(_gate_contacts(b, (7, 1), {})))

    def test_mixed_sink_has_a_straight_after_the_last_side_load(self):
        cell = merge("iron-gear-wheel", [120, 120], final=True)
        cell.details["settle"] = True
        fold_sink(cell, 12)
        (end,) = cell.board.sinks
        self.assertEqual(end[0] + cell.x, 11)
        self.assertEqual(end[0] - cell.inputs[0].pin.x, 2)

    def test_regulator_uses_powered_tiles_and_a_pulse_belt(self):
        grid = Grid()
        b = Board()
        grid.add(b, (4, 3))
        b.source(0, 0, "copper-cable")
        b.sink(14, 10, "copper-cable")
        cell = merge("copper-cable", [110, 10], side_ports=True)
        cell.details["mix"] = True
        cell.x = cell.y = 7
        b.belt(7, 7)
        b.belt(7, 6, S)
        b.belt(7, 8, N)
        free = grid.vacancies(b)
        install(b, SimpleNamespace(cells=[cell]), grid)
        self.assertEqual(len(b.wires), 4)
        self.assertEqual(b.tags["regulators"][0]["tile"], (7, 8))
        self.assertTrue(b.occ[7, 8]["control_behavior"]["circuit_enabled"])
        self.assertNotIn("control_behavior", b.occ[7, 6])
        gates = list(probes(b.blueprint("test")["blueprint"]))
        self.assertEqual(len(gates), 1)
        self.assertEqual((gates[0]["step"], gates[0]["cost"]), (1, 6))
        spec = dict(regulators=gates, sinks=[dict(name="copper-cable", rate=240)])
        sample = dict(tile=[7, 8], a="copper-cable", lanes=[1196, 0], ticks=7200, windows=1)
        self.assertFalse(meter_failures(spec, {"metered": [sample]}, 120))
        with self.assertRaises(ValueError):
            meter_failures(spec, {}, 120)
        for n in (0, 2900):
            self.assertTrue(meter_failures(spec, {"metered": [sample | dict(lanes=[n, 0])]}, 120))
        for e in b.entities[-2:]:
            self.assertNotIn("quality", e)
            self.assertTrue(set(tiles(e)) <= free)
