import unittest

from fbg.board import Board, S, underground_pairs
from fbg.placement.heating import (
    Bank,
    _banks,
    _tree,
    heat_clearance,
    install,
    startup_seconds,
)
from fbg.placement.thermal import PIPE, SOURCE, check, neighbors
from fbg.planning.catalog import catalog
from fbg.routing import heat_crossings
from fbg.routing.surface import empty_spans
from fbg.synthesis.cells import _heated_contacts


class HeatRoutingTests(unittest.TestCase):
    def setUp(self):
        self.watts = catalog(surface="aquilo").data["heat_watts"]

    def test_parallel_pickups_keep_a_contact_gap_when_possible(self):
        contacts = _heated_contacts([[2, 1, 0], [3, 4]], [1, 1])
        self.assertGreater(abs(contacts[0][0] - contacts[1][0]), 1)
        self.assertEqual(_heated_contacts([[2], [3]], [1, 1]), ((2,), (3,)))

    def test_junction_cost_detects_an_enclosed_contact(self):
        b = Board()
        gap = (4, 1)
        for x in range(2, 7):
            for y in range(1, 6):
                if (x, y) != gap and (x in (2, 6) or y in (1, 5)):
                    b.add("steel-chest", x, y)
        price = heat_clearance(b, {(4, 3)}, 9, 7, self.watts)
        self.assertEqual(price({(6, 0)}, set(), False), 0)
        self.assertGreater(price({gap}, set(), False), 0)

    def test_material_router_must_displace_isolated_movable_belt(self):
        bank = Bank((((3, 4), 4),), "solid-fuel")
        isolated = (9, 9)
        zone = {(5, 4), (6, 4), isolated}
        adjacent = {p: tuple(neighbors(p)) for p in zone}
        contacts = [({(6, 4)}, set()), ({isolated}, {isolated})]
        cover = {(6, 4): {0}, isolated: {1}}
        tree, blocked = _tree(zone, bank, {}, adjacent, contacts, cover)
        self.assertEqual(blocked, {isolated})
        self.assertEqual(tree, {(5, 4), (6, 4)})
        contacts[1] = ({isolated}, set())
        self.assertIsNone(_tree(zone, bank, {}, adjacent, contacts, cover))

    def test_conflicting_tunnel_mouths_preserve_the_pickup(self):
        b = Board()
        b.path((1, 1), (8, 1))
        b.arm(4, 2, S)
        left, right = (3, 1), (5, 1)
        options = heat_crossings.options(b)
        self.assertIs(options[left], options[right])
        self.assertNotIn((4, 1), options)
        blocked = heat_crossings.conflicts(options, {left, right}, {left})
        self.assertEqual(blocked, {left})
        heat_crossings.apply(b, options, {right})
        b.add(PIPE, *right)
        self.assertIn((4, 1), b.occ)
        self.assertEqual(len(list(underground_pairs(b.entities))), 1)
        self.assertFalse(list(empty_spans(b)))

    def test_mixed_run_offers_only_cuts_compatible_with_crossing_pickups(self):
        b = Board()
        b.path((1, 2), (5, 2))
        b.tunnel((5, 2), (10, 2))
        b.belt(8, 2, S)
        b.arm(8, 3, S)
        b.path((1, 0), (10, 0))
        options = heat_crossings.options(b)
        self.assertIn((3, 0), options)
        for p, run in options.items():
            self.assertIsNotNone(run.plan({p}))

    def test_existing_fuel_bank_can_only_grow_at_its_ends(self):
        b = Board()
        b.source(0, 5, "solid-fuel")
        b.sink(9, 5, "iron-plate")
        rows = {row for bank in _banks(b, 1, "solid-fuel", {}) for _, row in bank.towers}
        self.assertEqual(rows, {4, 6})

    def test_bank_can_straddle_a_belt_without_separating_fuel_inputs(self):
        b = Board()
        b.source(0, 0, "iron-plate")
        b.path((3, 0), (3, 12))
        b.sink(9, 0, "iron-plate")
        options = heat_crossings.options(b)
        bank = next(x for x in _banks(b, 2, "solid-fuel", options) if x.towers[0][0] == (3, 4))
        self.assertEqual([row for _, row in bank.towers], [5, 6])
        self.assertEqual(len(bank.occupied & b.occ.keys()), 6)
        heat_crossings.apply(b, options, bank.occupied)
        for center, _ in bank.towers:
            b.add(SOURCE, *center)
        self.assertEqual(len(list(underground_pairs(b.entities))), 1)
        self.assertFalse(list(empty_spans(b)))

    def test_second_source_depends_on_heat_storage_as_well_as_power(self):
        for length, sources in ((12, 1), (152, 2)):
            with self.subTest(length=length):
                b = Board()
                b.source(0, 0, "iron-plate")
                b.path((1, 0), (length, 0))
                b.sink(length, 0, "iron-plate")
                summary = install(b, self.watts)
                self.assertEqual(summary["sources"], sources)
                self.assertLess(summary["watts"], 40_000_000)
                self.assertEqual(check(b.entities, self.watts, b.wires), summary)
                self.assertGreater(startup_seconds(b.entities, self.watts), 0)
                self.assertFalse(list(empty_spans(b)))


if __name__ == "__main__":
    unittest.main()
