import unittest
from math import floor

from fbg.board import Board
from fbg.placement.lightning import ROD, center, check, install
from fbg.placement.poles import Grid
from fbg.planning.catalog import catalog
from fbg.validation.simulation import check_environment, native_site
from fbg.validation.simulation import test as simulate


class ProtectionTests(unittest.TestCase):
    def setUp(self):
        self.radius = catalog(surface="fulgora").data["lightning"]["fulgora"]

    def test_sites_respect_power_reservations_and_exchange_columns(self):
        board = Board()
        grid = Grid()
        poles = [(x, 1) for x in (-16, 0, 16)]
        for p in poles:
            grid.add(board, p)
        board.path((-23, 3), (23, 3))
        board.reserved.update((x, 2) for x in range(-22, 23))
        bounds = board.bounds()
        stats = install(board, self.radius)
        self.assertEqual(stats, check(board.entities, self.radius))
        self.assertGreater(stats["rods"], 1)
        self.assertLessEqual(stats["farthest"], self.radius)
        self.assertEqual(bounds, board.bounds())
        for entity in board.entities:
            if entity["name"] != ROD:
                continue
            self.assertEqual(entity.get("quality", "normal"), "normal")
            site = tuple(map(floor, center(entity)))
            self.assertNotIn(site, board.reserved)
            self.assertTrue(any(grid.covers(p, site) for p in poles))
            self.assertTrue(bounds[0] < site[0] < bounds[2] - 1)
            with self.assertRaisesRegex(ValueError, "unprotected"):
                check([e for e in board.entities if e is not entity], self.radius)

    def test_radius_is_euclidean_and_includes_boundary(self):
        board = Board()
        board.add(ROD, 0, 0)
        board.belt(9, 12)
        self.assertEqual(check(board.entities, 15)["farthest"], 15)
        board.belt(9, 13)
        with self.assertRaisesRegex(ValueError, "unprotected"):
            check(board.entities, 15)

    def test_full_body_uses_margin_within_the_power_grid(self):
        b = Board()
        Grid().add(b, (0, 0))
        b.path((-2, 1), (2, 1))
        b.reserved.update((x, y) for x in range(-2, 3) for y in (-1, 0))
        bounds = b.bounds()
        self.assertEqual(install(b, self.radius)["rods"], 1)
        self.assertNotEqual(bounds, b.bounds())

    def test_unpowered_layout_reports_no_available_pad(self):
        b = Board()
        b.path((-2, 0), (2, 0))
        with self.assertRaisesRegex(ValueError, "missing"):
            check(b.entities, self.radius)
        with self.assertRaisesRegex(ValueError, "insufficient"):
            install(b, self.radius)


class NativeSiteTests(unittest.TestCase):
    def test_planet_identity_and_physical_properties_are_checked(self):
        case = dict(surface="fulgora", properties={"pressure": 800}, lightning={"rods": 1})
        self.assertEqual(native_site(case), "fulgora")
        observed = dict(environment=dict(kind="planet", name="fulgora"), properties=case["properties"])
        check_environment(case, observed)
        for wrong in [
            dict(properties={}),
            dict(environment=dict(kind="lab")),
            dict(environment=dict(kind="planet", name="gleba")),
        ]:
            with self.assertRaisesRegex(ValueError, "native surface"):
                check_environment(case, observed | wrong)

    def test_platform_uses_the_requested_environment(self):
        case = dict(surface="space-platform", properties={"gravity": 0})
        self.assertIsNone(native_site(case))
        case["native"] = True
        observed = dict(environment=dict(kind="platform", orbit="nauvis"), properties=case["properties"])
        check_environment(case, observed)
        with self.assertRaisesRegex(ValueError, "native surface"):
            check_environment(case, observed | dict(environment=dict(kind="lab")))

    def test_independent_cases_cannot_share_planet_counters(self):
        case = dict(native=True, surface="gleba")
        with self.assertRaisesRegex(ValueError, "statistics"):
            simulate([case, case])
