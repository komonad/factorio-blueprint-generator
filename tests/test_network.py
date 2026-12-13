import io
import json
import tempfile
import unittest
from contextlib import redirect_stdout
from copy import deepcopy
from pathlib import Path
from unittest.mock import patch

from fbg.cli import main
from fbg.config import Job
from fbg.planning.network import payload, solve
from fbg.validation.transfers import (
    account_transfers,
    assess,
    check_inventory,
    contracts,
    receiving_flows,
    sample_duration,
)

EXAMPLES = Path(__file__).resolve().parents[1] / "examples"


def example(key):
    return json.loads((EXAMPLES / (key + ".json")).read_bytes())


class NetworkTests(unittest.TestCase):
    def test_transfer_cost_and_exact_local_replay(self):
        report = solve(example("network"))
        self.assertEqual(payload("tungsten-plate"), 250)
        self.assertEqual(payload("superconductor"), 1000)
        self.assertEqual(report["launches_per_min"], 6)
        self.assertEqual(
            report["sites"]["aquilo"]["imports_s"], {"tungsten-plate": 20, "superconductor": 20}
        )
        self.assertEqual(sample_duration(report, 105), 200)
        routes, issues = contracts(report)
        self.assertFalse(issues)
        self.assertEqual(
            {r["item"]: r["delay"] for r in routes}, {"tungsten-plate": 600, "superconductor": 1200}
        )
        for k, s in report["sites"].items():
            p, _ = Job.from_dict(s["job"]).plan()
            self.assertEqual(p.surface, k)
            self.assertEqual(p.summary()["operations"], s["production"]["operations"])
            self.assertFalse(s["layout_limitations"])

    def test_barrel_shipments_include_empty_containers_and_hidden_counters(self):
        plan = solve(example("fluid-cargo"))
        routes, issues = contracts(plan)
        self.assertFalse(issues)
        (route,) = routes
        item = "sulfuric-acid-barrel"
        self.assertEqual((route["item"], route["batch"], route["delay"]), (item, 100, 900))
        self.assertEqual(plan["launches_per_min"], 6)
        self.assertEqual(plan["sites"]["fulgora"]["production"]["surplus_s"], {"barrel": 10})
        for site in plan["sites"].values():
            self.assertFalse(site["layout_limitations"])
        src, dest = "vulcanus/" + item, "fulgora/" + item

        def snapshot(count):
            return dict(
                sources={src: dict(withdrawn=count, waiting=0, produced=0)},
                destinations={dest: dict(inserted=count, waiting=0, stored=0, used=0, produced=0)},
                shipments=[
                    dict(
                        origin="vulcanus",
                        destination="fulgora",
                        item=item,
                        batch=100,
                        flight_limit=3,
                        departures=count // 100,
                        arrivals=count // 100,
                        dispatched=count,
                        arrived=count,
                        in_transit=0,
                        first_departure=120,
                        first_arrival=1020,
                    )
                ],
            )

        cases = [
            dict(id=name, errors=[], machines=[dict(recipe=recipe, lifetime=1400, crafts=1000)])
            for name, recipe in [("vulcanus", item), ("fulgora", "empty-" + item)]
        ]
        cases[1].update(
            outputs=[
                dict(
                    name=name,
                    target=q,
                    passed=True,
                    total=100 * q,
                    produced=100 * q,
                    rate=q,
                    series=[0] + [0, 2 * q] * 50,
                )
                for name, q in [("sulfuric-acid", 500), ("barrel", 10)]
            ],
            flows={name: dict(produced=0, used=0) for name in (item, "sulfuric-acid", "barrel")},
        )
        report = dict(
            cases=cases,
            cargo=dict(initial=snapshot(400), final=snapshot(1400)),
            warmup=1,
            seconds=100,
            contracts=routes,
        )
        with self.assertRaisesRegex(ValueError, "cargo exceeds"):
            check_inventory(report["cargo"]["initial"])
        account_transfers(report)
        account_transfers(report)
        self.assertEqual(report["cargo"]["initial"]["sources"][src]["produced"], 400)
        dest_port = report["cargo"]["final"]["destinations"][dest]
        self.assertEqual((dest_port["reported_used"], dest_port["used"]), (0, 1400))
        result = assess(plan, report)
        self.assertEqual(result["status"], "verified")
        self.assertEqual(
            {r["item"]: r["produced"] for r in result["outputs"]}, {"barrel": 1000, "sulfuric-acid": 50000}
        )
        for output in result["outputs"]:
            self.assertEqual(output["longest_zero_s"], 1)
            self.assertEqual(output["short_seconds"], 50)
            self.assertEqual(output["buffer_units"], output["target_s"])
        with self.assertRaisesRegex(ValueError, "terminal samples"):
            assess(plan, report | {"warmup": 2})
        cases[1]["outputs"][-1]["passed"] = False
        self.assertEqual(assess(plan, report)["status"], "failed")
        cases[1]["outputs"].pop()
        with self.assertRaisesRegex(ValueError, "outlet target"):
            assess(plan, report)

    def test_automatic_freight_matches_the_known_payload_optimum(self):
        data = example("network")
        any_cargo = solve(data)
        self.assertFalse(any_cargo["startup_blocked"])
        self.assertTrue(all(row["eligible_items"] > 200 for row in any_cargo["routes"]))
        for route in data["routes"]:
            route["items"] = ["tungsten-plate" if route["from"] == "vulcanus" else "superconductor"]
        constrained = solve(data)
        self.assertEqual(any_cargo["shipments"], constrained["shipments"])
        self.assertEqual(any_cargo["sites"], constrained["sites"])
        self.assertTrue(all(row["eligible_items"] == 1 for row in constrained["routes"]))

    def test_automatic_routes_exclude_overweight_and_expired_candidates(self):
        data = example("network")
        for route in data["routes"]:
            route.update(items="auto", travel_s=3600)
        slow = solve(data)
        fast = solve(example("network"))
        self.assertEqual(slow["launches_per_min"], fast["launches_per_min"])
        self.assertLess(slow["routes"][0]["eligible_items"], fast["routes"][0]["eligible_items"])
        data["routes"][0]["items"] = ["rocket-silo"]
        with self.assertRaisesRegex(ValueError, "payload"):
            solve(data)

    def test_first_shipments_cannot_prime_each_other(self):
        data = example("network")
        data["routes"].append({"from": "aquilo", "to": "fulgora", "items": ["barrel"]})
        plan = solve(data)
        self.assertLess(plan["launches_per_min"], 6)
        self.assertTrue(all(not s["production"]["startup_blocked"] for s in plan["sites"].values()))
        blocked = plan["startup_blocked"]
        self.assertEqual(blocked["fulgora"]["light-oil-barrel"], {"barrel": 1})
        self.assertEqual(blocked["aquilo"]["empty-light-oil-barrel"], {"light-oil-barrel": 1})
        self.assertTrue(any("startup inventory" in s for s in contracts(plan)[1]))

    def test_unit_conversion_preserves_shipping_and_input_limits(self):
        data = example("limited-route")
        data["sites"]["fulgora"]["input_prices"] = {"iron-ore": 1}
        baseline = solve(data)
        for site in data["sites"].values():
            for item, cost in site.get("input_prices", {}).items():
                site["input_prices"][item] = cost * 1e-10
        scaled = solve(data)
        self.assertEqual(baseline["shipments"], scaled["shipments"])
        self.assertAlmostEqual(baseline["value"], scaled["value"] * 1e10)

    def test_binding_launch_cap_changes_origin(self):
        data = example("limited-route")
        for limit, first, second in [(1, 480, 0), (0.24, 240, 240), (0, 0, 480)]:
            with self.subTest(limit=limit):
                data["routes"][0]["launches_per_min"] = limit
                report = solve(data)
                flows = {r["origin"]: r["per_min"] for r in report["shipments"]}
                self.assertEqual(flows.get("vulcanus", 0), first)
                self.assertEqual(flows.get("fulgora", 0), second)
        data["routes"][1]["launches_per_min"] = 0.47
        with self.assertRaisesRegex(ValueError, "feasible"):
            solve(data)

    def test_alternative_cargo_uses_mass_and_processing_yield(self):
        data = {
            "sites": {
                "vulcanus": {"raw": ["tungsten-ore", "molten-iron"]},
                "aquilo": {
                    "per_min": {"fusion-generator": 12},
                    "raw": ["superconductor", "molten-iron", "quantum-processor"],
                },
            },
            "routes": [{"from": "vulcanus", "to": "aquilo", "items": ["tungsten-ore", "tungsten-plate"]}],
        }
        s = solve(data)
        self.assertEqual(len(s["shipments"]), 1)
        self.assertEqual(s["shipments"][0]["item"], "tungsten-plate")
        self.assertEqual(s["launches_per_min"], 4.8)
        data["routes"][0]["items"] = ["tungsten-ore"]
        ore = solve(data)
        self.assertEqual(ore["launches_per_min"], 19.2)
        self.assertIn("tungsten-plate", ore["sites"]["aquilo"]["production"]["operations"])
        self.assertTrue(contracts(ore)[1])

    def test_joint_return_and_boundary_fuel(self):
        data = {
            "sites": {
                "aquilo": {
                    "per_min": {"cryogenic-science-pack": 1200},
                    "raw": ["ice", "lithium-plate", "fluoroketone-cold"],
                },
                "gleba": {"per_min": {"carbon-fiber": 240}, "raw": ["yumako-mash", "carbon", "nutrients"]},
            }
        }
        s = solve(data)
        self.assertEqual(s["sites"]["aquilo"]["purchased_s"]["fluoroketone-cold"], 20)
        self.assertGreater(s["sites"]["gleba"]["purchased_s"]["nutrients"], 0)
        self.assertIsNotNone(s["sites"]["gleba"]["job"])

    def test_route_checks_reject_spoiled_inputs_and_fluids(self):
        data = example("network")
        for change in (
            {"items": ["iron-plate", "iron-plate"]},
            {"items": ["water"]},
            {"items": []},
            {"items": "unknown"},
            {"to": "unknown"},
            {"from": "aquilo"},
            {"launches_per_min": -1},
            {"items": ["agricultural-science-pack"], "travel_s": 3600},
            {"items": ["agricultural-science-pack"], "travel_s": 3599.999},
        ):
            config = deepcopy(data)
            config["routes"][0].update(change)
            with self.subTest(change=change), self.assertRaises(ValueError):
                solve(config)
        data["routes"].pop()
        with self.assertRaisesRegex(ValueError, "route"):
            solve(data)

    def test_freshness_accounts_for_time_in_flight_and_inventories(self):
        plan = solve(example("bioflux"))
        requests, issues = contracts(plan)
        self.assertFalse(issues)
        (spec,) = requests
        self.assertEqual(spec["lifetime"], 7200 * 60)
        self.assertEqual(spec["delay"], 40 * 60)
        self.assertAlmostEqual(plan["shipments"][0]["max_remaining_freshness"], 1 - 40 / 7200)

        def inventory(loads, rejected):
            q = 1000 * loads
            r = dict(
                origin="gleba",
                destination="nauvis",
                item="bioflux",
                batch=1000,
                flight_limit=2,
                arrivals=loads,
                departures=loads + rejected,
                dispatched=q + 1000 * rejected,
                arrived=q,
                rejected=1000 * rejected,
                in_transit=0,
                first_departure=600,
                first_arrival=3000,
                minimum_remaining=400000,
            )
            return dict(
                sources={
                    "gleba/bioflux": dict(
                        withdrawn=r["dispatched"], waiting=0, produced=r["dispatched"], expired=0
                    )
                },
                destinations={"nauvis/bioflux": dict(waiting=0, inserted=q, used=q, stored=0, expired=0)},
                shipments=[r],
            )

        report = dict(
            contracts=requests,
            seconds=100,
            cases=[
                dict(id="gleba", errors=[]),
                dict(
                    id="nauvis",
                    errors=[],
                    outputs=[dict(name="sulfur", target=50, passed=True, total=5000, rate=50)],
                    flows={"sulfur": dict(produced=5000, used=0)},
                ),
            ],
            cargo=dict(initial=inventory(1, 0), final=inventory(2, 0)),
        )
        result = assess(plan, report)
        self.assertEqual(result["status"], "verified")
        self.assertAlmostEqual(result["deliveries"][0]["minimum_arrival_freshness"], 400000 / 432000)
        report["cargo"]["final"] = inventory(2, 1)
        self.assertEqual(assess(plan, report)["status"], "failed")
        report["cargo"]["final"]["shipments"][0]["minimum_remaining"] = spec["lifetime"]
        with self.assertRaisesRegex(ValueError, "freshness"):
            assess(plan, report)
        expired = inventory(1, 0)
        expired["destinations"]["nauvis/bioflux"]["expired"] = 4
        with self.assertRaisesRegex(ValueError, "mismatch"):
            check_inventory(expired)

    def test_orbital_drop_has_no_rocket_charge(self):
        s = solve(
            {
                "sites": {
                    "space-platform": {"raw": ["iron-plate"]},
                    "nauvis": {"per_min": {"iron-chest": 60}},
                },
                "routes": [{"from": "space-platform", "to": "nauvis", "items": ["iron-plate"]}],
            }
        )
        self.assertEqual(s["launches_per_min"], 0)
        self.assertEqual(s["shipments"][0]["per_min"], 480)
        self.assertIsNone(s["shipments"][0]["per_launch"])
        self.assertIsNone(s["sites"]["space-platform"]["job"])

    def test_receiving_counts_separate_local_production_from_unloaded_cargo(self):
        plan = solve(example("iron-imports"))
        self.assertFalse(contracts(plan)[1])
        key = "fulgora/iron-plate"
        report = dict(
            cases=[dict(id="fulgora", flows={"iron-plate": dict(produced=20000, used=29996)})],
            cargo=dict(
                initial=dict(destinations={key: dict(produced=8000, used=11500, inserted=4000)}),
                final=dict(destinations={key: dict(produced=28000, used=41496, inserted=14000)}),
            ),
        )
        (row,) = receiving_flows(plan, report)
        self.assertEqual((row["local_target_s"], row["import_target_s"]), (80, 40))
        self.assertEqual((row["produced"], row["used"], row["inventory_change"]), (20000, 29996, 4))
        report["cargo"]["final"]["destinations"][key]["produced"] += 1
        with self.assertRaisesRegex(ValueError, "production counters"):
            receiving_flows(plan, report)

    def test_inventory_detects_untracked_creation(self):
        report = dict(
            sources={"vulcanus/iron-plate": dict(withdrawn=2001, waiting=1, produced=2002)},
            destinations={"nauvis/iron-plate": dict(waiting=1, inserted=999, used=980, stored=18)},
            shipments=[
                dict(
                    origin="vulcanus",
                    destination="nauvis",
                    item="iron-plate",
                    batch=1000,
                    flight_limit=2,
                    departures=2,
                    dispatched=2000,
                    arrivals=1,
                    arrived=1000,
                    in_transit=1000,
                )
            ],
        )
        check_inventory(report)
        for group, port, key in (
            ("sources", "vulcanus/iron-plate", "withdrawn"),
            ("destinations", "nauvis/iron-plate", "inserted"),
            ("shipments", 0, "in_transit"),
        ):
            data = deepcopy(report)
            data[group][port][key] += 1
            with self.assertRaisesRegex(ValueError, "cargo"):
                check_inventory(data)

    def test_terminal_stock_cannot_mask_a_missing_delivery(self):
        plan = solve(example("network"))
        requests, issues = contracts(plan)
        self.assertFalse(issues)

        def snapshot(duration):
            sources, destinations, shipments = {}, {}, []
            for contract in requests:
                a, b, k, n = (contract[key] for key in ("origin", "destination", "item", "batch"))
                q = duration * 20
                sources[a + "/" + k] = dict(withdrawn=q, waiting=0, produced=q)
                destinations[b + "/" + k] = dict(inserted=q, waiting=0, stored=0, used=q)
                shipments.append(
                    dict(
                        origin=a,
                        destination=b,
                        item=k,
                        batch=n,
                        departures=q // n,
                        arrivals=q // n,
                        dispatched=q,
                        arrived=q,
                        in_transit=0,
                        flight_limit=2,
                        first_departure=600,
                        first_arrival=600 + contract["delay"],
                    )
                )
            return dict(sources=sources, destinations=destinations, shipments=shipments)

        cases = [dict(id=k, errors=[]) for k in plan["sites"]]
        next(c for c in cases if c["id"] == "aquilo").update(
            outputs=[dict(name="fusion-generator", target=0.2, passed=True, total=40, rate=0.2)],
            flows={"fusion-generator": dict(produced=39, used=0)},
        )
        report = dict(
            seconds=200,
            cargo=dict(initial=snapshot(100), final=snapshot(300)),
            cases=cases,
            contracts=requests,
        )
        result = assess(plan, report)
        self.assertEqual(result["status"], "verified")
        self.assertEqual(result["outputs"][0]["produced"], 39)
        self.assertEqual([d["minimum_loads"] for d in result["deliveries"]], [4, 16])
        report["cargo"]["final"] = snapshot(250)
        self.assertEqual(assess(plan, report)["status"], "failed")
        report["cargo"]["final"]["shipments"][0]["first_arrival"] -= 1
        with self.assertRaisesRegex(ValueError, "delay"):
            assess(plan, report)
        report["cargo"]["final"] = snapshot(300)
        report["cases"].pop()
        with self.assertRaisesRegex(ValueError, "all local"):
            assess(plan, report)

    def test_recheck_uses_existing_network_windows_unless_overridden(self):
        with tempfile.TemporaryDirectory() as td, redirect_stdout(io.StringIO()):
            path = Path(td, "network.json")
            plan = solve(example("network"))
            plan["linked"] = dict(warmup=120, seconds=200)
            path.write_text(json.dumps(plan), encoding="utf8")
            with patch("fbg.validation.transfers.verify", return_value={"status": "verified"}) as run:
                self.assertEqual(main(["verify", td]), 0)
                self.assertEqual(run.call_args.kwargs["warmup"], 120)
                self.assertEqual(run.call_args.kwargs["seconds"], 200)
                self.assertIsNone(run.call_args.kwargs["out"])
                self.assertFalse(run.call_args.kwargs["native"])
                self.assertEqual(main(["verify", td, "--native"]), 0)
                self.assertTrue(run.call_args.kwargs["native"])
                run.return_value = {"status": "failed"}
                self.assertEqual(main(["verify", td, "--seconds", "600"]), 1)
                self.assertEqual(run.call_args.kwargs["seconds"], 600)
                self.assertEqual(run.call_args.kwargs["warmup"], 120)
                with self.assertRaisesRegex(ValueError, "replica"):
                    main(["verify", td, "--copies", "2"])

    def test_cli_persists_sharable_jobs_without_game(self):
        with tempfile.TemporaryDirectory() as td, redirect_stdout(io.StringIO()):
            folder = Path(td)
            cmd = ["network", str(EXAMPLES / "network.json"), "-o", str(folder)]
            self.assertEqual(main(cmd), 0)
            self.assertEqual(len(list((folder / "jobs").glob("*.json"))), 3)
            self.assertTrue((folder / "network.json").exists())
            with self.assertRaisesRegex(ValueError, "empty"):
                main(cmd)
            args = ["plan", "--target", "iron-plate=60", "--raw", "iron-ore", "--game", "base"]
            self.assertEqual(main(args), 0)

    def test_cli_targets_replace_the_file_before_validation(self):
        with tempfile.TemporaryDirectory() as td, redirect_stdout(io.StringIO()) as out:
            file = Path(td) / "plan.json"
            file.write_text('{"spm":60,"raw":["iron-plate"]}', encoding="utf8")
            self.assertEqual(main(["plan", str(file), "--target", "iron-chest=60"]), 0)
            self.assertEqual(json.loads(out.getvalue())["summary"]["inputs"], {"iron-plate": 8})
            with self.assertRaisesRegex(ValueError, "duplicate"):
                main(["plan", "--target", "iron-plate=60", "--target", "iron-plate=30"])
