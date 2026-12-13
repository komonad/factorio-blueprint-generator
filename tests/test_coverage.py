import tempfile
import unittest
from hashlib import sha256
from pathlib import Path

from fbg.benchmarks.coverage import Coverage, evaluate, examples, outlets
from fbg.benchmarks.matrix import check_sample
from fbg.board import BULK, STACK, Board, encode
from fbg.config import Job
from fbg.planning.catalog import catalog
from fbg.planning.model import MACH, MACHINE, belt_rate
from fbg.reports.render import marks
from fbg.runtime import write_json
from fbg.search import deliver, settings
from fbg.synthesis.cells import (
    Infeasible,
    Settings,
    cost_cell,
    hand_candidates,
    plan_pickups,
    row_candidates,
    tracks,
)
from fbg.synthesis.graph import Graph
from fbg.validation.simulation import replay, spec
from fbg.validation.throughput import failures, passed


class CoverageTests(unittest.TestCase):
    def test_native_coverage_needs_a_running_game(self):
        with tempfile.TemporaryDirectory() as folder:
            with self.assertRaisesRegex(ValueError, "require the game"):
                evaluate(Path(folder), native=True, offline=True)

    def test_measurements_keep_identical_recipe_names_on_different_sites_separate(self):
        with tempfile.TemporaryDirectory() as folder:
            study = Coverage(Path(folder), "lab", True)
            study.rows["accumulator"] = dict(
                surface="fulgora", status="draft", targets_s={"accumulator": 4}
            )
            case = dict(
                id="accumulator",
                surface="nauvis",
                passed=True,
                errors=[],
                environment={},
                outputs=[dict(name="accumulator", rate=4, minimum=4)],
                blueprint_sha256="test",
            )
            with self.assertRaisesRegex(ValueError, "site"):
                study.record({"cases": [case]})
            self.assertFalse((Path(folder) / "measurements").exists())
            valid = {"cases": [case | {"surface": "fulgora"}]}
            with self.assertRaisesRegex(ValueError, "unexpected"):
                study.record({"cases": [*valid["cases"], case | {"id": "copper-cable"}]})
            with self.assertRaisesRegex(ValueError, "unexpected"):
                study.record({"cases": valid["cases"] * 2})
            self.assertEqual(study.rows["accumulator"]["status"], "draft")
            self.assertFalse((Path(folder) / "measurements").exists())
            study.record(valid)
            self.assertEqual(study.checkpoint(), {"passed": 1})
            with self.assertRaisesRegex(ValueError, "unexpected"):
                study.record(valid)

    def test_joint_samples_require_each_product_once(self):
        job = dict(examples("vulcanus"))["molten-iron-from-lava"]
        self.assertEqual(set(job.rates), {"stone", "molten-iron"})
        ports = [dict(name=k, rate=float(v), minimum=0) for k, v in job.rates.items()]
        self.assertEqual(outlets(dict(outputs=ports), job.rates).keys(), job.rates.keys())
        for subset in (ports[:1], ports[:1] * 2, ports + ports[:1]):
            with self.assertRaisesRegex(ValueError, "incomplete or repeated"):
                outlets(dict(outputs=subset), job.rates)

    def test_each_eligible_single_step_builds_a_balanced_graph(self):
        recipes = set()
        surfaces = set()
        for name, job in examples():
            with self.subTest(recipe=name):
                self.assertNotIn(name, recipes)
                recipes.add(name)
                surfaces.add(job.surface)
                plan, _ = job.plan()
                self.assertEqual(list(plan.runs), [name])
                Graph(plan, settings(job, 0, plan)[0]).lower().audit()
        self.assertGreater(len(recipes), 200)
        self.assertEqual(surfaces, set(catalog().data["surfaces"]))

    def test_surface_scope_includes_shared_and_restricted_recipes(self):
        home = dict(examples("nauvis"))
        foundry = dict(examples("vulcanus"))
        self.assertTrue(home.keys() & foundry.keys())
        self.assertIn("metallurgic-science-pack", foundry)
        self.assertNotIn("metallurgic-science-pack", home)
        self.assertEqual({j.surface for j in foundry.values()}, {"vulcanus"})

    def test_matrix_binds_counters_environment_and_exchange_string(self):
        job = dict(examples("fulgora"))["accumulator"]
        rate = float(job.rates["accumulator"])
        env = dict(kind="planet", name=job.surface)
        rules = catalog(surface=job.surface)
        out = dict(
            name="accumulator",
            target=rate,
            lanes=[6, 10],
            series=[0, 6, 10],
            rate=8,
            minimum=6,
            total=16,
            passed=True,
        )
        board = Board()
        board.sink(2, 1, "accumulator")
        text = encode(board.blueprint("accumulator"))
        checksum = sha256(text.encode()).hexdigest()
        row = dict(
            surface=job.surface,
            environment=env,
            blueprint_sha256=checksum,
            targets_s={"accumulator": rate},
            outlets={"accumulator": dict(mean_s=8, minimum=6)},
        )
        case = dict(
            surface=job.surface,
            environment=env,
            properties=rules.properties,
            blueprint_sha256=checksum,
            machines=[],
            outputs=[out],
            errors=[],
            passed=True,
        )
        report = dict(
            levels=job.levels, strict=False, warmup=1, seconds=2, version={"base": rules.data["version"]}
        )
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            (folder / "blueprint.txt").write_text(text, encoding="utf8")
            self.assertEqual(
                check_sample(job, row, folder, report, case, (1, 2)), {"accumulator": (rate, 8, 6)}
            )
            for change in (
                dict(blueprint_sha256=""),
                dict(environment=dict(kind="lab")),
                dict(outputs=[out | dict(series=[0, 8, 8])]),
                dict(errors=["unpowered"]),
            ):
                with self.subTest(change=change), self.assertRaises(ValueError):
                    check_sample(job, row, folder, report, case | change, (1, 2))

    def test_equal_cost_tracks_prefer_pickup_reserve(self):
        job = dict(examples())["power-switch"]
        p, _ = job.plan()
        cfg = settings(job, 0, p)[0]
        item, rate = next(iter(job.rates.items()))
        options = list(row_candidates(p, item, rate, cfg))
        heavy = next(c for c in options if ("copper-cable", "iron-plate") in c.details["tracks"])
        light = next(c for c in options if ("copper-cable", "electronic-circuit") in c.details["tracks"])
        self.assertEqual(cost_cell(heavy, cfg)[0], cost_cell(light, cfg)[0])
        self.assertGreater(cost_cell(heavy, cfg)[1], 0)
        self.assertEqual(cost_cell(light, cfg)[1], 0)

    def test_filtered_lanes_match_split_belt_reserve(self):
        job = dict(examples())["space-platform-foundation"]
        plan, _ = job.plan()
        cfg = settings(job, 0, plan)[0]
        choices = list(row_candidates(plan, *next(iter(job.rates.items())), cfg))
        mixed = next(c for c in choices if len(c.details["tracks"]) == 1)
        separate = next(c for c in choices if len(c.details["tracks"]) == 2)
        self.assertEqual(cost_cell(mixed, cfg), cost_cell(separate, cfg))
        self.assertLess(mixed.details["pickup_utilization"] * (1 + cfg.reserve), 1)
        self.assertEqual(
            {e["filters"][0]["name"] for e in mixed.board.entities if e.get("use_filters")},
            {"steel-plate", "copper-cable"},
        )

    def test_shared_pickups_are_replaced_only_when_each_lane_has_capacity(self):
        cfg = Settings(hand_use=0.93, reserve=0.06)

        def choose(left, right, available=2):
            return plan_pickups((("iron-plate", left), ("copper-cable", right)), available, cfg)

        hands, peak = choose(25, 75)
        self.assertEqual({h.item: h.kind for h in hands}, {"iron-plate": BULK, "copper-cable": STACK})
        self.assertLess(peak * (1 + cfg.reserve), 1)
        for loads in [(25, 60), (11, 88), (3, 12)]:
            hands, _ = choose(*loads)
            self.assertTrue(all(h.item is None and h.kind == BULK for h in hands))
        hands, _ = choose(70, 70)
        self.assertEqual([h.kind for h in hands], [STACK, STACK])
        with self.assertRaises(Infeasible):
            choose(70, 70, 1)

    def test_three_sided_intake_keeps_each_terminal_unique(self):
        job = dict(examples())["oil-refinery"]
        plan, _ = job.plan()
        graph = Graph(plan, settings(job, 0, plan)[0]).lower()
        units = [c for c in graph.cells if c.kind == "perimeter"]
        self.assertTrue(units)
        for c in units:
            self.assertEqual(len(c.inputs), 5)
            self.assertEqual(len({t.pin.at() for t in c.inputs}), len(c.inputs))
            self.assertEqual(len({t.pin.d for t in c.inputs}), 3)

    def test_stack_limits_apply_to_both_lanes_and_inserter_payloads(self):
        item = "promethium-asteroid-chunk"
        self.assertEqual(belt_rate(item), 60)
        self.assertEqual(belt_rate(item, "express"), 45)
        self.assertEqual(belt_rate("iron-plate"), 240)
        self.assertEqual(catalog("base").belt_rate("iron-plate"), 45)
        self.assertFalse(tracks({item: 61}, (item,)))
        self.assertTrue(tracks({item: 60}, (item,)))
        self.assertGreater(hand_candidates("feed", 20, 8, Settings(), loads=((item, 20),))[-1], 1)
        self.assertEqual(failures([59, 61], 60, item=item), 2)
        self.assertFalse(passed([60, 60], [64, 56], 60, item=item))
        self.assertTrue(passed([60, 60], [60, 60], 60, item=item))
        p, _ = Job(
            surface="space-platform",
            per_min={"promethium-science-pack": 9000},
            raw=(item, "quantum-processor", "biter-egg"),
        ).plan()
        self.assertEqual(p.belt_needs()[item], 3)

    def test_draw_machines_without_dedicated_colors(self):
        board = Board()
        for i, name in enumerate(MACH):
            recipe = next((k for k, v in MACHINE.items() if v == name), None)
            if not recipe:
                recipe = next(
                    k
                    for k, options in catalog().options.items()
                    if k in catalog().recipes and name in options
                )
            board.machine(i * 12, 0, recipe, building=name)
        _, _, entities, _ = marks(encode(board.blueprint("Equipment")))
        self.assertEqual({e[5] for e in entities}, set(MACH))
        self.assertTrue(all(e[7].startswith("#") for e in entities))
        self.assertTrue(all(e[6] == "" for e in entities if e[5] == "electric-furnace"))

    def test_draft_retains_measurement_locations_and_checks_hash(self):
        board = Board()
        board.source(0, 0, "iron-plate")
        board.path((1, 0), (4, 0))
        board.sink(4, 0, "iron-plate")
        board.add("lightning-rod", 2, 1)
        md = spec("draft", encode(board.blueprint("Draft")), [("iron-plate", 20)], surface="fulgora")
        md["meters"] = [dict(item="iron-plate", tile=[1, 0])]
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            deliver(root, md, {})
            write_json(root / "replay.json", {"seconds": 30})
            restored, config = replay(root)
            self.assertEqual(config["seconds"], 30)
            for key in ("surface", "properties", "meters", "text", "sinks"):
                self.assertEqual(restored[key], md[key])
            (root / "blueprint.txt").write_text("other", encoding="utf8")
            with self.assertRaisesRegex(ValueError, "differs"):
                replay(root)
