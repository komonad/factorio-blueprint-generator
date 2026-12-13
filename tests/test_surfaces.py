import io
import json
import unittest
from contextlib import redirect_stdout
from dataclasses import replace
from math import floor
from pathlib import Path

from fbg.board import Board
from fbg.cli import main
from fbg.config import Job
from fbg.placement.lightning import ROD, center, check, install
from fbg.placement.poles import Grid
from fbg.planning.catalog import catalog
from fbg.validation.simulation import check_environment, native_site, set_environment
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

    def test_orbit_is_verified_separately_from_platform_recipe_properties(self):
        platform = dict(surface="space-platform", properties={"gravity": 0})
        planet = dict(surface="aquilo")
        for invalid in ("space-platform", "unknown"):
            with self.assertRaisesRegex(ValueError, "planet"):
                set_environment([platform], orbit=invalid)
        with self.assertRaisesRegex(ValueError, "space-platform"):
            set_environment([planet], orbit="aquilo")
        set_environment([planet, platform], orbit="aquilo")
        self.assertEqual(native_site(planet), "aquilo")
        self.assertNotIn("orbit", planet)
        observed = dict(
            environment=dict(kind="platform", orbit="aquilo"), properties=platform["properties"]
        )
        check_environment(platform, observed)
        observed["environment"]["orbit"] = "nauvis"
        with self.assertRaisesRegex(ValueError, "native surface"):
            check_environment(platform, observed)

    def test_clearance_record_distinguishes_isolated_orbits(self):
        case = dict(surface="space-platform", properties={}, native=True)
        env = dict(kind="platform", orbit="nauvis", clearance={"removed": 3})
        observed = dict(environment=env, properties={})
        with self.assertRaisesRegex(ValueError, "clearance"):
            check_environment(case, observed)
        set_environment([case], clear_asteroids=True)
        check_environment(case, observed)
        for wrong in (None, {"removed": -1}, {}):
            with self.assertRaisesRegex(ValueError, "clearance"):
                check_environment(case, observed | dict(environment=env | {"clearance": wrong}))

    def test_independent_cases_cannot_share_planet_counters(self):
        case = dict(native=True, surface="gleba")
        with self.assertRaisesRegex(ValueError, "statistics"):
            simulate([case, case])


class SiteChoiceTests(unittest.TestCase):
    examples = Path(__file__).resolve().parents[1] / "examples"

    def test_sites_include_the_entire_plan_and_preserve_the_request(self):
        for name in ("vulcanus", "fulgora", "gleba", "aquilo", "platform"):
            with self.subTest(name=name):
                task = Job.read(self.examples / f"{name}.json")
                job = replace(task, surface="auto")
                plan, details = job.plan()
                options = details["surface_options"]
                self.assertEqual(set(options), set(catalog().data["surfaces"]))
                self.assertEqual(
                    {s for s, value in options.items() if "error" not in value}, {task.surface}
                )
                self.assertEqual(plan.surface, task.surface)
                self.assertEqual(plan.inputs, task.plan()[0].inputs)
                self.assertFalse(options[task.surface]["layout_limitations"])
                self.assertEqual(job.goals()["surface"], "auto")

    def test_intermediate_recipe_determines_location(self):
        job = Job(
            per_min={"water": 600},
            surface="auto",
            recipes={"steam": "acid-neutralisation", "water": "steam-condensation"},
            raw=("calcite", "sulfuric-acid"),
        )
        plan, details = job.plan()
        self.assertEqual(plan.surface, "vulcanus")
        self.assertIn("acid-neutralisation", details["surface_options"]["nauvis"]["error"])
        self.assertFalse(details["surface_options"]["vulcanus"]["layout_limitations"])

    def test_products_require_a_common_site(self):
        a = Job.read(self.examples / "fulgora.json")
        b = Job.read(self.examples / "vulcanus.json")
        job = Job(surface="auto", per_min=a.per_min | b.per_min, raw=a.raw + b.raw)
        with self.assertRaisesRegex(ValueError, "no single surface"):
            job.plan()

    def test_planning_only_locations_remain_queryable(self):
        for name, site in (("base", "nauvis"), ("asteroids", "space-platform")):
            with self.subTest(name=name):
                job = replace(Job.read(self.examples / f"{name}.json"), surface="auto")
                plan, details = job.plan()
                options = details["surface_options"]
                self.assertEqual(plan.surface, site)
                self.assertEqual(set(options), set(catalog(job.game).data["surfaces"]))
                self.assertTrue(options[site]["layout_limitations"])

    def test_equal_costs_keep_catalog_order_and_expose_layout_constraints(self):
        job = Job.read(self.examples / "steel.json")
        for planner in ("auto", "milp", "fixed"):
            with self.subTest(planner=planner):
                task = replace(
                    job, planner=planner, surface="auto", constraints={"construction": "connected"}
                )
                plan, details = task.plan()
                options = details["surface_options"]
                self.assertEqual(plan.surface, "nauvis")
                self.assertAlmostEqual(options["nauvis"]["value"], options["fulgora"]["value"])
                self.assertTrue(options["space-platform"]["layout_limitations"])
                if planner != "fixed":
                    self.assertAlmostEqual(details["value"], options[plan.surface]["value"])

    def test_recipe_query_lists_compatible_machines_by_site(self):
        output = io.StringIO()
        with redirect_stdout(output):
            main(["recipes", "--surface", "auto", "--produces", "metallurgic-science-pack", "--json"])
        row = json.loads(output.getvalue())["recipes"]["metallurgic-science-pack"]
        self.assertEqual(row["sites"], {"vulcanus": ["foundry"]})
        self.assertFalse(row["excluded"])
