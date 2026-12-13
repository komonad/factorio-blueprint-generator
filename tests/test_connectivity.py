import unittest

from fbg.board import Board, E, N, underground_pairs
from fbg.reports.render import inlet_groups, spaced
from fbg.routing.pipes import assignments, meters


class ConnectivityTests(unittest.TestCase):
    def test_adjacent_banks_share_a_label_only_with_matching_neighbors(self):
        ports = [dict(position={"y": y}, kind="item", a="coal", b="coal") for y in (5.5, 2.5, 1.5)]
        ports.append(dict(position={"y": 4.5}, kind="fluid", filter={"name": "water"}))
        self.assertEqual(inlet_groups(ports), [(1.5, 2.5, "煤 × 2"), (4.5, 4.5, "水"), (5.5, 5.5, "煤")])
        self.assertEqual(spaced([5, 8, 11, 20, 98], 10, 90, 14), [10, 24, 38, 52, 90])

    def test_underground_reach_and_tier_are_preserved_in_exchange_strings(self):
        for tier, limit in [("basic", 5), ("fast", 7), ("express", 9), ("turbo", 11), ("pipe", 10)]:
            with self.subTest(tier=tier):
                b = Board()
                b.tunnel((-4, 0), (limit - 4, 0), tier)
                self.assertEqual(
                    list(underground_pairs(reversed(b.entities))), [((-4, 0), (limit - 4, 0), tier)]
                )
                b.entities[1]["position"]["x"] += 1
                with self.assertRaisesRegex(ValueError, "partner"):
                    list(underground_pairs(b.entities))

    def test_pipe_crossings_only_connect_at_the_open_face(self):
        b = Board()
        b.fluid(0, 1, "water")
        b.tunnel((1, 1), (6, 1), "pipe")
        b.pipe(7, 1, "water")
        b.pipe(1, 0, "crude-oil")
        b.tunnel((4, -2), (4, 4), "pipe")
        b.pipe(4, 5, "light-oil")
        mapped = assignments(b.entities, b.net)
        self.assertEqual(mapped[1, 1], "water")
        self.assertEqual(mapped[6, 1], "water")
        self.assertEqual(mapped[4, -2], "light-oil")
        self.assertEqual(mapped[1, 0], "crude-oil")
        self.assertEqual(len(meters(b.entities, [[*p, k] for p, k in b.net.items()])), len(b.entities))
        with self.assertRaisesRegex(ValueError, "fluid contact"):
            assignments(b.entities, b.net | {(7, 1): "crude-oil"})

    def test_valve_contacts_follow_the_flow_axis(self):
        b = Board()
        b.pipe(0, 0, "water")
        b.add("overflow-valve", 1, 0, E)
        b.pipe(2, 0, "water")
        b.pipe(1, 1, "crude-oil")
        self.assertEqual(assignments(b.entities, b.net)[1, 0], "water")
        b.occ[1, 0]["direction"] = N
        self.assertEqual(assignments(b.entities, b.net)[1, 0], "crude-oil")
