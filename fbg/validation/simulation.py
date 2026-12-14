"""Commission exact exchange strings and meter product deliveries in the headless game."""

import hashlib
from pathlib import Path

from fbg.board import FLUID, Board, check_quality, decode, encode, footprint, is_outlet, tiles
from fbg.planning.model import FLUIDS, LEVELS, PROD, REC, RULES, SPEED, belt_rate
from fbg.runtime import Lab, digest, write_json
from fbg.validation.throughput import check_totals, passed

CONTROL = Path(__file__).with_suffix(".lua")


def _outlets(entities, rates, rules):
    ports = [dict(name=k, rate=float(v)) for k, v in rates]
    liquids = {t["name"] for t in ports} & rules.fluids
    if not liquids and not any(e["name"] == FLUID and is_outlet(e) for e in entities):
        return ports
    outlets = sorted((e for e in entities if is_outlet(e)), key=lambda e: e["position"]["y"])
    if any(
        e["name"] == FLUID and not is_outlet(e) and e.get("infinity_settings", {}).get("name") in liquids
        for e in entities
    ):
        raise ValueError("a terminal fluid cannot also have an external source")
    recipes = {e["recipe"] for e in entities if e.get("recipe") in rules.recipes}
    for port, entity in zip(ports, outlets, strict=True):
        item = port["name"]
        if entity["name"] != FLUID and item not in rules.fluids:
            continue
        settings = entity.get("infinity_settings", {})
        if settings.get("name") != item or settings.get("percentage") != 0 or item not in liquids:
            raise ValueError(f"invalid or repeated fluid outlet for {item}")
        liquids.remove(item)
        products = {}
        for name in sorted(recipes):
            rec = rules.recipes[name]
            if item in rec["inputs"]:
                raise ValueError(f"fluid outlet requires a separate balance for {item}")
            if item in rec["outputs"]:
                products[name] = dict(
                    amount=float(rec["outputs"][item]),
                    exempt=float(rec.get("ignored_by_productivity", {}).get(item, 0)),
                    limit=float(rec["limit"]),
                )
        if not products:
            raise ValueError(f"fluid outlet has no local producer for {item}")
        port["fluid_products"] = products
    return ports


def spec(name, text, sinks, *, surface="nauvis"):
    from fbg.planning.catalog import catalog

    env = catalog(surface=surface)
    from fbg.solver.metering import probes as regulators

    blueprint = decode(text)["blueprint"]
    entities = blueprint["entities"]
    occupied = {}
    loadouts = {}
    from fbg.placement.poles import Grid

    grid = Grid.detect(entities)
    mods = check_quality(entities, grid=grid)
    for e in entities:
        if not env.allows(e["name"]):
            raise ValueError(f"{e['name']} cannot be placed on {surface}")
        if e["name"] in env.machines:
            requests = {
                v["id"]["name"]: sum(t.get("count", 1) for t in v["items"]["in_inventory"])
                for v in e.get("items", [])
            }
            key = (e["name"], requests.get(PROD, 0), requests.get(SPEED, 0))
            loadouts[key] = loadouts.get(key, 0) + 1
        for cell in tiles(e):
            if cell in occupied:
                raise ValueError(f"overlap at {cell}")
            occupied[cell] = e

    heating = None
    if surface in env.data["heating"]:
        from fbg.placement.thermal import check

        heating = check(entities, env.data["heat_watts"], blueprint.get("wires", ()))
    lightning = None
    if radius := env.data.get("lightning", {}).get(surface):
        from fbg.placement.lightning import check as check_rods

        lightning = check_rods(entities, radius)
    x, y, u, v = footprint(occupied)
    active = {e["recipe"] for e in entities if e.get("recipe") in env.recipes}
    return dict(
        id=name,
        surface=surface,
        regulators=list(regulators(blueprint)),
        properties=RULES["surfaces"][surface],
        heating=heating,
        lightning=lightning,
        catalyst_limits={
            k: float(rec["limit"])
            for k, rec in env.recipes.items()
            if k in active
            and rec["prod"]
            and (rec.get("input_ignored_by_stats") or rec.get("ignored_by_stats"))
        },
        hidden_products={
            k: env.recipes[k]["ignored_by_stats"]
            for k in sorted(active)
            if env.recipes[k].get("ignored_by_stats")
        },
        bonuses={k: [tech, float(bonus)] for k, (tech, bonus) in RULES["bonus"].items()},
        text=text,
        width=u - x,
        height=v - y,
        left=x,
        top=y,
        entities=len(entities),
        modules=mods,
        loadouts=[[name, prod, speed, n] for (name, prod, speed), n in sorted(loadouts.items())],
        power=grid.summary(),
        min_x=min(e["position"]["x"] for e in entities),
        min_y=min(e["position"]["y"] for e in entities),
        sinks=_outlets(entities, sinks, env),
    )


def native_site(case):
    return (
        case.get("surface") if case.get("native") or case.get("heating") or case.get("lightning") else None
    )


def set_environment(cases, *, native=False, orbit=None, clear_asteroids=False):
    """Select native test locations independently of the recipe surface constraints."""
    platforms = [c for c in cases if c["surface"] == "space-platform"]
    if orbit is not None or clear_asteroids:
        if orbit is not None and (orbit == "space-platform" or orbit not in RULES["surfaces"]):
            raise ValueError(f"expected a planet for the platform orbit, got {orbit}")
        if not platforms:
            raise ValueError("orbit options require a space-platform layout")
        for case in platforms:
            case["orbit"] = orbit or "nauvis"
            case["clear_asteroids"] = clear_asteroids
        native = True
    if native:
        for case in cases:
            case["native"] = True


def check_environment(case, measured):
    """Bind the evidence to the actual planet or platform, including unassignable hazards."""
    site = native_site(case)
    if not site:
        return
    observed = measured.get("environment")
    if not observed and case.get("heating") and not case.get("native"):
        # Archived cold-planet runs identify the surface in their freeze observations.
        if (measured.get("heating") or {}).get("planet") == site:
            return
    if site == "space-platform":
        clearance = (observed or {}).get("clearance")
        if case.get("clear_asteroids"):
            removed = clearance.get("removed") if isinstance(clearance, dict) else None
            if type(removed) is not int or removed < 0:
                raise ValueError("missing asteroid clearance record")
        elif clearance is not None:
            raise ValueError("unexpected asteroid clearance on a native platform")
    expected = (
        dict(kind="platform", orbit=case.get("orbit", "nauvis"))
        if site == "space-platform"
        else dict(kind="planet", name=site)
    )
    if (
        not observed
        or any(observed.get(k) != v for k, v in expected.items())
        or measured.get("properties") != case["properties"]
    ):
        raise ValueError(f"missing native surface measurement for {site}")


def probes(case):
    """Recover optional instrumentation without assertions about the number of fluids or buffers."""
    return {
        key: case[src]
        for key, src in (
            ("pipes", "pipe_assignments"),
            ("guards", "buffer_assignments"),
            ("meters", "lanes"),
        )
        if case.get(src)
    }


def replay(folder, name="recheck"):
    """Bind meter positions to the exact blueprint that supplied them."""
    import json

    from fbg.routing.interface import check_edge

    folder = Path(folder)
    text = (folder / "blueprint.txt").read_text(encoding="utf-8").strip()
    measured = folder / "validation.json"
    if measured.exists():
        prev = json.loads(measured.read_bytes())
        (case,) = prev["cases"]
        sinks = [(v["name"], v["target"]) for v in case["outputs"]]
        meters = probes(case)
    else:
        prev = json.loads((folder / "replay.json").read_bytes())
        case = json.loads((folder / "probes.json").read_bytes())
        sinks = [(v["name"], v["rate"]) for v in case["sinks"]]
        meters = {key: case[key] for key in ("pipes", "guards", "meters") if case.get(key)}
    if hashlib.sha256(text.encode()).hexdigest() != case["blueprint_sha256"]:
        raise ValueError("exchange string differs from verification data")
    check_edge(decode(text)["blueprint"]["entities"])
    data = spec(name, text, sinks, surface=case.get("surface", "nauvis"))
    data.update(clean_edges=True, **meters)
    return data, prev


def setup(name, board: Board, rate=240):
    return spec(
        name,
        encode(board.blueprint(name)),
        [(board.sinks[t], rate) for t in sorted(board.sinks, key=lambda p: p[1])],
    )


def pipe_probes(case):
    if not case.get("pipes"):
        return case
    from fbg.routing.pipes import meters

    entities = decode(case["text"])["blueprint"]["entities"]
    return case | {"pipes": meters(entities, case["pipes"])}


def test(cases, warmup=60, seconds=30, job="lab", levels=None, fresh=False, quiet=False, **options):
    cases = [pipe_probes(c) for c in cases]
    strict = options.pop("strict", False)
    if "stall" in options and not 0 < options["stall"][0] < options["stall"][1] < warmup:
        raise ValueError("stall must end before sampling")
    if min(warmup, seconds) < 1:
        raise ValueError("positive windows required")
    planets = [site for case in cases if (site := native_site(case)) and site != "space-platform"]
    if len(planets) != len(set(planets)):
        raise ValueError("each native planet needs its own set of production statistics")
    lab = Lab(job)
    materials = sorted({item for rec in REC.values() for k in ("inputs", "outputs") for item in rec[k]})
    cfg = dict(
        cases=cases,
        warmup=warmup,
        seconds=seconds,
        levels=LEVELS if levels is None else levels,
        materials=materials,
        **options,
    )
    if options.get("shipments"):
        from shutil import copyfile

        copyfile(CONTROL.with_name("transfers.lua"), lab.mod / "transfers.lua")
    report = lab.benchmark(
        CONTROL.read_text(encoding="utf-8"), cfg, 60 * (warmup + seconds) + 2, fresh=fresh
    )
    if options.get("shipments"):
        report["transfers_sha256"] = digest(lab.mod / "transfers.lua")
    report["dependencies"] = lab.mods
    report["control_sha256"] = digest(CONTROL)
    report["activity"] = bool(options.get("activity"))
    report["arm_activity"] = bool(options.get("arm_activity"))
    report["surface_activity"] = bool(options.get("surface_activity"))
    report["strict"] = strict
    report["stall"] = options.get("stall", ())
    for case, r in zip(cases, report["cases"], strict=True):
        if case["id"] != r["id"]:
            raise ValueError("measured case differs from the planned recipe or layout")
        if r.get("surface") != case.get("surface", "nauvis") or r.get("properties") != case.get(
            "properties", {}
        ):
            raise ValueError("surface properties differ from the planned environment")
        check_environment(case, r)
        if case.get("lightning"):
            r["lightning"] = case["lightning"]
        r["errors"] = list(r["errors"])
        if case.get("heating"):
            from fbg.placement.thermal import verify_record

            try:
                verify_record(case["surface"], case["heating"], r.get("heating"), seconds)
            except ValueError as err:
                r["errors"].append(str(err))
        r["inputs"] = list(r["inputs"])
        try:
            check_quality(decode(case["text"])["blueprint"]["entities"], r)
        except ValueError as err:
            r["errors"].append(str(err))
        if report["arm_activity"]:
            r["hands"] = list(r["hands"])
            if len(r["hands"]) != r["arms"]:
                raise ValueError("missing arm profiles")
            for hand in r["hands"]:
                if sum(hand["items"].values()) != hand["moved"]:
                    raise ValueError("inconsistent hand counter")
                hand["rate"] = hand["moved"] / seconds
                hand["holding_fraction"] = hand["occupied_ticks"] / (seconds * 60)
        if report["surface_activity"]:
            from fbg.reports.lanes import surface_usage

            r["surface_lanes"] = sorted(r["surface_lanes"], key=lambda t: (t[1], t[0]))
            r["surface_usage"] = surface_usage(r)
        if "lanes" in r:
            from fbg.reports.lanes import summarize

            r["lanes"] = list(r["lanes"])
            r["lane_usage"] = summarize(r)
            for meter in r["lanes"]:
                allowed = set(meter["item"].split("|"))
                seen = set().union(*meter.get("materials", []))
                if not seen <= allowed:
                    r["errors"].append(f"unexpected material at {meter['tile']}: {sorted(seen - allowed)}")
        if case.get("regulators"):
            from fbg.validation.throughput import meter_failures

            for failure in meter_failures(case, r, seconds):
                r["errors"].append(f"supply regulator missed quota: {failure}")
        r["buffer_checks"] = list(r.get("buffer_checks", []))
        if case.get("guards"):
            r["buffer_assignments"] = case["guards"]
            if len(r["buffer_checks"]) != len(case["guards"]):
                raise ValueError("missing buffer checks")
        if case.get("pipes"):
            r["pipe_assignments"] = case["pipes"]
        if "loadouts" in case:
            from collections import Counter

            used = Counter(
                (m["name"], m["productivity_modules"], m["speed_modules"]) for m in r["machines"]
            )
            if used != {(k, p, s): n for k, p, s, n in case["loadouts"]}:
                r["errors"].append("installed machine modules differ from blueprint")
        for m in r["machines"]:
            m["towers"] = list(m["towers"])
            if report["activity"]:
                if sum(m["states"].values()) != 60 * seconds:
                    raise ValueError("missing machine state samples")
                m["busy_fraction"] = m["states"].get("working", 0) / (seconds * 60)
        r["blueprint_sha256"] = hashlib.sha256(case["text"].encode("utf-8")).hexdigest()
        for out in r["outputs"]:
            if out["name"] in FLUIDS:
                out["lanes"] = list(out["lanes"])
                out["lane_short"] = list(out["lane_short"])
            data = check_totals(out, warmup, seconds)
            exact = strict or (out["name"] not in FLUIDS and out["target"] >= belt_rate(out["name"]))
            out["criterion"] = "per-second" if exact else "mean"
            out["passed"] = passed(data, out["lanes"], out["target"], strict, item=out["name"])
            out["minimum"], out["maximum"] = min(data), max(data)
            tolerance = 1e-6 if out["name"] in FLUIDS else 0
            out["full_after_s"] = max(
                (i + 1 for i, v in enumerate(out["series"]) if v + tolerance < out["target"]), default=0
            )
        from fbg.validation.utilization import fuel_usage, reconcile, record_hidden_outputs

        record_hidden_outputs(r)
        r["counter_residual"] = reconcile(r, report["levels"], seconds)
        r["fuel_s"] = fuel_usage(r, seconds)
        if r["counter_residual"]:
            r["errors"].append(f"production counters disagree: {r['counter_residual']}")
        for check in r["buffer_checks"]:
            if check["shortage_ticks"]:
                r["errors"].append(
                    f"downstream shortage at {check['consumer']} for {check['shortage_ticks']} ticks"
                )
        r["passed"] = not r["errors"] and all(out["passed"] for out in r["outputs"])
        if not quiet:
            print(
                r["id"],
                "PASS" if r["passed"] else "FAIL",
                f"{case['width']}x{case['height']}",
                f"{r['revived']} entities",
                f"{r['arms']} arms",
                f"{r['direct']} direct",
                f"{len(r['errors'])} errors",
                str(r["errors"][:4]) if r["errors"] else "",
            )
        for out in r["outputs"]:
            data = out["series"][warmup:]
            if not quiet:
                print(
                    f"  {out['name']}   mean {out['rate']:.3f} min {min(data):.6g} max {max(data):.6g}  "
                    f"short {out['misses']}/{seconds}  produced {out['produced'] / seconds:.2f}/s"
                )
    write_json(lab.root / "report.json", report)
    return report
