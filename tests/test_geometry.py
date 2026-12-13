import unittest
from types import SimpleNamespace

from fbg.board import STACK, Board, E, S, decode, encode, tiles
from fbg.placement.beacons import Demand, capacities, solve
from fbg.placement.floorplan import Floor, append, place
from fbg.placement.grid import grid, install
from fbg.planning.model import Plan, crafts
from fbg.reports.analytics import overlaps, tower_metrics
from fbg.reports.metrics import transport_length
from fbg.routing.interface import bank_positions, check_banks, check_edge
from fbg.routing.junctions import shapes
from fbg.routing.matching import trunk_saving
from fbg.routing.peephole import close_endpoints, shorten_outputs, trim_straight_outputs
from fbg.routing.weave import DORMANT, materialize, schedule
from fbg.synthesis.cells import Cell, Pin, Settings
from fbg.synthesis.graph import Graph, merge
from fbg.validation.simulation import spec


class BoardTests(unittest.TestCase):
    def test_adjacent_underground_exits_do_not_transfer_between_tracks(self):
        from fbg.routing.flow import successors
        from fbg.routing.taps import outlet

        cell = Cell("row")
        cell.inlet("pipe", 12, Pin(0, 0))
        b = cell.board
        b.belt(0, 0, E, "express")
        b.tunnel((1, 0), (6, 0), "express")
        b.arm(6, 1, S)
        self.assertEqual(outlet(cell, cell.inputs[0]), (Pin(6, 0), 90))
        b.tunnel((2, 0), (7, 0), "turbo")
        b.belt(8, 0)
        self.assertIsNone(outlet(cell, cell.inputs[0]))
        for lane in (0, 1):
            self.assertEqual(list(successors(b, (6, 0), lane)), [])
            self.assertEqual(list(successors(b, (2, 0), lane)), [((7, 0), lane)])

    def test_blueprint_and_footprint(self):
        b = Board()
        machine = b.machine(0, 0, "electronic-circuit")
        self.assertEqual(set(tiles(machine)), {(x, y) for x in range(-2, 2) for y in range(-2, 2)})
        with self.assertRaises(ValueError):
            b.belt(1, 0)
        t = encode(b.blueprint("test"))
        self.assertEqual(encode(decode(t)), t)
        self.assertEqual(spec("q", t, [])["width"], 4)
        with self.assertRaises(ValueError):
            decode("1abcdefgh")

    def test_underground_layers_and_span(self):
        b = Board()
        b.tunnel((0, 2), (11, 2))
        b.tunnel((1, 2), (10, 2), "express")
        b.tunnel((5, 0), (5, 4))
        b.tunnel((0, 4), (10, 4), "pipe")
        self.assertEqual(transport_length(b), (27, 11))
        with self.assertRaises(ValueError):
            b.tunnel((2, 2), (9, 2))
        for tier, length in (("turbo", 12), ("express", 10), ("pipe", 11)):
            with self.subTest(tier=tier), self.assertRaises(ValueError):
                Board().tunnel((0, 0), (length, 0), tier)

    def test_two_lane_interleaving(self):
        needs = ((0, 3, 1, 1), (5, 8, 1, 1), (10, 13, 1, 1))
        start = (DORMANT, 0)
        path = schedule(0, 14, needs, start, through=0)
        self.assertIsNotNone(path)
        contacts = materialize(Board(), 0, 1, path, start)
        self.assertFalse(contacts[0] & contacts[1])
        for left, right, n, k in needs:
            window = set(range(left, right + 1))
            self.assertGreaterEqual(len(contacts[0] & window), n)
            self.assertGreaterEqual(len(contacts[1] & window), k)
        self.assertIsNone(schedule(0, 1, ((0, 1, 2, 1),), start))

    def test_isolated_pad_caps_the_output_face(self):
        c = Cell("row")
        c.board.arm(0, 1, S)
        c.board.belt(0, 0)
        c.inlet("iron-plate", 1, Pin(0, 0))
        b = Board()
        append(b, c, 4, 5)
        b.belt(5, 5, S)
        self.assertEqual(close_endpoints(b, SimpleNamespace(cells=[c])), 1)
        self.assertEqual(b.occ[4, 5]["direction"], S)

    def test_hand_cannot_jump_to_new_junction(self):
        c = Cell("row")
        c.board.machine(0, 0, "casting-copper-cable")
        c.board.arm(2, 3, S, STACK)
        c.board.belt(2, 4)
        c.board.tags["hands"] = [(((2, 3),), ((2, 3), (1, 3), (0, 3)))]
        b = Board()
        append(b, c, 10, 10)
        b.belt(10, 14, S)
        self.assertEqual(b.tags.get("hands", []), [])

    def test_straight_bank_uses_the_shortest_clear_outlet_run(self):
        b = Board()
        goals = []
        for y, item in ((2, "copper-plate"), (6, "iron-plate")):
            b.source(0, y, item)
            b.path((1, y), (8, y))
            goal = merge(item, [60], final=True)
            append(b, goal, 8, y)
            goals.append(goal)
        b.arm(5, 1, S)
        graph = SimpleNamespace(cells=goals)
        self.assertEqual(trim_straight_outputs(b, graph), 5)
        self.assertEqual(b.sinks, {(7, 2): "copper-plate", (7, 6): "iron-plate"})
        self.assertEqual([(c.x, c.y) for c in goals], [(6, 2), (6, 6)])
        self.assertEqual(trim_straight_outputs(b, graph), 0)
        self.assertEqual(b.occ[5, 2]["direction"], E)
        self.assertEqual([e["entity_number"] for e in b.entities], list(range(1, len(b.entities) + 1)))
        check_edge(b.entities)

    def test_outlet_trim_keeps_a_straight_after_a_side_load(self):
        cell = merge("iron-plate", [60], final=True)
        b = Board()
        b.path((0, 1), (8, 1))
        b.belt(6, 0, S)
        append(b, cell, 8, 1)
        self.assertEqual(trim_straight_outputs(b, SimpleNamespace(cells=[cell])), 4)
        self.assertIn((8, 1), b.sinks)
        self.assertEqual(b.occ[7, 1]["direction"], E)

    def test_outlet_trim_keeps_controlled_belts_before_the_loader(self):
        cell = merge("iron-plate", [60], final=True)
        b = Board()
        b.path((0, 1), (8, 1))
        append(b, cell, 8, 1)
        b.occ[10, 1]["control_behavior"] = {"circuit_read_hand_contents": True}
        graph = SimpleNamespace(cells=[cell])
        self.assertEqual(shorten_outputs(b, graph), 0)
        self.assertEqual(trim_straight_outputs(b, graph), 0)
        self.assertIn((12, 1), b.sinks)
        self.assertIn("control_behavior", b.occ[10, 1])

    def test_slide_preserves_mouth_and_capacity(self):
        c = merge("iron-plate", [120, 120], True)
        b = Board()
        append(b, c, 5, 5)
        self.assertEqual(shorten_outputs(b, SimpleNamespace(cells=[c])), 2)
        self.assertEqual(b.sinks, {(7, 5): "iron-plate"})
        self.assertEqual(b.occ[6, 5]["direction"], E)
        self.assertEqual(len(b.occ), len(c.board.occ))


class Interfaces(unittest.TestCase):
    def test_bank_intervals(self):
        items = [("coal", (9, 2)), ("coal", (7, 6)), ("stone", (10, 11))]
        pipes = {"water": [(15, 4)], "molten-iron": [(30, 0)]}
        pos = bank_positions(items, pipes, 13)
        self.assertGreater(abs(pos["water"] - pos["molten-iron"]), 1)
        self.assertEqual(len({pos["coal"] + 1, *pos.values()}), 5)
        b = Board()
        for item in ("coal", "coal", "stone"):
            b.source(0, pos[item], item)
            pos[item] += 1
        self.assertEqual(check_edge(b.entities), 0)
        b.belt(0, 14)
        with self.assertRaises(ValueError):
            check_edge(b.entities)
        ports = [dict(kind="item", a="coal", b="coal", position=dict(y=i)) for i in (1, 3)]
        with self.assertRaises(ValueError):
            check_banks(ports)

    def test_orthogonal_grid(self):
        b = Board()
        b.belt(9, 5)
        anchors = grid(b, 85, 72, {(10, 6)}, [], regular=True)
        xs, ys = (sorted({p[i] for p in anchors}) for i in (0, 1))
        self.assertEqual(len(xs) * len(ys), len(anchors))
        install(b, anchors)
        for a, _, z, _ in b.wires:
            x, y = b.entities[a - 1]["position"].values()
            u, v = b.entities[z - 1]["position"].values()
            self.assertTrue((x == u) != (y == v))
            self.assertLessEqual(abs(x - u) + abs(y - v), 18)
        self.assertNotIn((10, 6), b.occ)

    def test_side_approach_and_common_path(self):
        self.assertEqual(trunk_saving((0, 0), (40, 0), (0, 2), (40, 2)), 36)
        self.assertLessEqual(trunk_saving((0, 0), (10, 0), (10, 0), (0, 0)), 0)
        for d, inputs, outputs, _, _ in shapes(Cell("join")):
            self.assertEqual((inputs[0][2] - inputs[1][2]) % 16, 8)
            self.assertEqual(outputs[0][2], d)

    def test_roboport_eviction_reroutes_two_belts_for_a_replacement_pole(self):
        from fbg.board import POWER, Board
        from fbg.placement.construction import pads
        from fbg.placement.grid import verify_power
        from fbg.placement.poles import DEFAULT
        from fbg.routing.clearance import _exchange, tracks

        b = Board()
        w, h = 18, 12
        target = (12, 3)
        keep = set(pads(target))
        DEFAULT.add(b, target)
        b.add(POWER, 4, 3)
        for y in (6, 7):
            b.source(0, y, "iron-plate")
            b.sink(w - 1, y, "iron-plate")
        for x in range(1, w - 1):
            for y in range(h):
                pt = (x, y)
                if y not in (6, 7) and pt not in b.occ and pt not in keep:
                    b.add("steel-chest", x, y)
        records = []
        for i, y in enumerate((6, 7)):
            b.path((1, y), (w - 1, y))
            line = " ".join(f"1 {w * y + x} {w * y + x}" for x in range(1, w - 1))
            records.append((i, [0, w * y, 1, w * y + w - 1, 1], line))
        b.tags["_routes"] = w, h, records
        paths = {"nets": [dict(name="iron-plate", rate=90) for _ in records]}
        free, locked = tracks(b)
        t, changes, guards = _exchange(b, paths, DEFAULT, [target], keep, free, locked)
        self.assertEqual(set(changes), {0, 1})
        self.assertEqual(len(guards), 1)
        self.assertEqual(t.occ[target]["name"], "roboport")
        self.assertEqual(b.occ[target]["name"], DEFAULT.pole)
        self.assertTrue(all(t.occ[p]["name"] == DEFAULT.pole for p in DEFAULT.pads(guards[0])))
        self.assertEqual(len(b.jumps), 0)
        self.assertTrue(t.jumps)
        check_edge(t.entities)
        verify_power(t, DEFAULT)

    def test_repeatable_placement(self):
        plan = Plan().solve({"electronic-circuit": 240})
        g = Graph(plan, Settings(shared=True, compact=False, side_ports=True, pair=True)).lower()
        f = Floor(seed=12, gap=5, pivot=True, trunk=3, rematch=True, reverse=True)

        def signature():
            b, w, h, links, fluids = place(g, f)
            g.audit()
            return encode(b.blueprint("p")), w, h, links, dict(fluids)

        self.assertEqual(signature(), signature())


class TowerTests(unittest.TestCase):
    def test_contact_axes_and_offset_rows(self):
        geom = tower_metrics({0: [(-3, 0), (3, 0)], 1: [(0, -3), (0, 3)], 2: []})
        self.assertEqual(geom["across_rows"], 1)
        self.assertEqual(geom["across_columns"], 1)
        self.assertEqual(geom["tower_usage"], {0: 1, 2: 2})
        self.assertTrue(list(overlaps([(0, 0), (3, 0), (6, 0), (1, 4), (4, 4), (7, 4)])))

    def test_no_candidate_tower_has_a_continuous_bound(self):
        r = "automation-science-pack"
        group = Demand(r, float(crafts(r, 1)), [Board().machine(0, 0, r)])
        chosen, proof = solve([group], {})
        self.assertEqual(chosen, [])
        self.assertTrue(proof["optimal"])
        self.assertGreater(proof["value"], 0)
        self.assertEqual(proof["value"], proof["lower_bound"])

    def test_one_beacon_serves_two_machines(self):
        recipe = "automation-science-pack"
        b = Board()
        need = float(crafts(recipe, 1))
        groups = [Demand(recipe, need, [b.machine(0, y, recipe)]) for y in (0, 10)]
        cover = {(0, 5): [(0, 0), (1, 0)], (0, -5): [(0, 0)], (0, 15): [(1, 0)]}
        chosen, _ = solve(groups, cover)
        self.assertEqual(chosen, [(0, 5)])
        self.assertTrue(all(d["ratio"] >= 1 for d in capacities(groups, cover, chosen)))

    def test_shared_supply_and_independent_drain_have_matching_headroom(self):
        r = "automation-science-pack"
        b = Board()
        units = [b.machine(0, y, r) for y in (0, 10, 20)]
        demand = float(crafts(r, 6))
        supplier = Demand(r, demand, units[:1], fixed=(6,))
        drain = Demand(r, 2 * demand, units[1:], fixed=(6, 6), upstream=(0,))
        # A neighboring load forces the first tower, which also speeds up the supplier.
        neighbor = Demand(r, float(crafts(r, 7)), [b.machine(10, 0, r)], fixed=(6,))
        groups = [supplier, drain, neighbor]
        shared = (5, 0)
        dedicated = (0, 15)
        cover = {shared: [(0, 0), (2, 0)], dedicated: [(1, 0), (1, 1)]}
        self.assertTrue(capacities(groups, cover, [shared])[1]["backpressure"])
        chosen, _ = solve(groups, cover)
        self.assertEqual(set(chosen), {shared, dedicated})
        self.assertFalse(capacities(groups, cover, chosen)[1]["backpressure"])
        # A blocked outlet remains an observable risk when the board has no spare pad.
        del cover[dedicated]
        chosen, _ = solve(groups, cover)
        self.assertEqual(chosen, [shared])
        drain.upstream = ()
        cover[dedicated] = [(1, 0), (1, 1)]
        chosen, _ = solve(groups, cover)
        self.assertEqual(chosen, [shared])

    def test_direct_service_is_local(self):
        r = "automation-science-pack"
        machines = [Board().machine(0, 0, r) for _ in range(4)]
        group = Demand(r, 1, machines, fixed=(1, 7, 7, 1), coupled=((0, (1,), 1), (2, (3,), 1)))
        result = capacities([group], {}, [])[0]
        self.assertAlmostEqual(result["capacity"], float(crafts(r, 1) * 2))
