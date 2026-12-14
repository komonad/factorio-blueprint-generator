"""Read and export numeric production rules from official Factorio prototype dumps."""

from __future__ import annotations

import json
from fractions import Fraction
from functools import cache
from pathlib import Path

from fbg.runtime import GAME_DATA, RESOURCES, WORK, Lab

PACKS = tuple(
    f"{name}-science-pack"
    for name in ("automation", "logistic", "military", "chemical", "production", "utility")
)
RAW = ("stone", "coal", "molten-iron", "molten-copper", "water", "crude-oil")
BASE_RAW = ("stone", "coal", "iron-ore", "copper-ore", "water", "crude-oil")
RESEARCH = ("processing-unit", "low-density-structure", "plastic-bar", "steel-plate")
DATASETS = {"space-age": "rules.json", "base": "base.json"}


@cache
def load_rules(game="space-age"):
    if game not in DATASETS:
        raise ValueError(f"unknown game profile {game!r}")
    return json.loads((RESOURCES / DATASETS[game]).read_bytes(), parse_float=Fraction)


def _recipe(r):
    record = dict(
        time=r.get("energy_required", 0.5),
        prod=r.get("allow_productivity", False),
        limit=r.get("maximum_productivity", 3),
        categories=r.get("categories", ["crafting"]),
    )
    for key in ("parameter", "hidden", "surface_conditions", "main_product"):
        if key in r:
            record[key] = r[key]
    for side, entries in (("inputs", r.get("ingredients", [])), ("outputs", r.get("results", []))):
        quantities = record[side] = {}
        for part in entries:
            name = part["name"]
            if name in quantities:
                raise ValueError(f"duplicate {side} for {r['name']}: {name}")
            quantities[name] = part["amount"]
            for k, value in part.items():
                if k in {"type", "name", "amount", "show_details_in_recipe_tooltip"}:
                    continue
                key = k if side == "outputs" else "input_" + k
                record.setdefault(key, {})[name] = value
    return record


def _energy(value):
    """Parse the power and energy literals in the official prototype dump."""
    import re

    match = re.fullmatch(r"([0-9.]+)([kMGT]?)[WJ]", value)
    if not match:
        raise ValueError(f"unsupported energy literal {value!r}")
    scale = 1000 ** (" kMGT".index(match[2]) if match[2] else 0)
    return int(Fraction(match[1]) * scale)


def _machine(m, fuels):
    source = m["energy_source"]
    attributes = {}
    if source["type"] != "electric":
        choices = [fuel for cat in source["fuel_categories"] for fuel in fuels.get(cat, ())]
        if len(choices) != 1:
            raise ValueError(f"expected a unique fuel for {m['name']}")
        name, energy = choices[0]
        attributes["burner"] = dict(
            item=name,
            joules=energy,
            watts=_energy(m["energy_usage"]),
            effectivity=source.get("effectivity", 1),
        )
    width, height = (round(v * 2 + 0.2) for v in m["collision_box"][1])
    if width != height or (attributes.get("burner") and not m.get("module_slots")):
        attributes["planning_only"] = True
        attributes["footprint"] = [width, height]
    return dict(
        **attributes,
        size=width,
        slots=m.get("module_slots", 0),
        speed=m["crafting_speed"],
        categories=m["crafting_categories"],
        prod=m.get("effect_receiver", {}).get("base_effect", {}).get("productivity", 0),
        surface_conditions=m.get("surface_conditions", []),
        beacons=m.get("effect_receiver", {}).get("uses_beacon_effects", True)
        and "speed" in m.get("allowed_effects", ["speed"]),
        fluid_ports=[
            [box["production_type"], c["direction"], *c["position"]]
            for box in m.get("fluid_boxes", [])
            for c in box["pipe_connections"]
        ],
    )


def extract(path: Path, game: str, version: str):
    raw = json.loads(path.read_bytes())
    properties = {k: v["default_value"] for k, v in raw["surface-property"].items()}
    fuels = {}
    for group in raw.values():
        for name, obj in group.items():
            if isinstance(obj, dict) and "fuel_value" in obj:
                for category in obj.get("fuel_categories", ()):
                    fuels.setdefault(category, []).append((name, _energy(obj["fuel_value"])))
    rules = {
        "game": game,
        "version": version,
        "surfaces": {
            k: properties | v.get("surface_properties", {})
            for k, v in (raw["planet"] | raw.get("surface", {})).items()
        },
        "heating": [k for k, p in raw["planet"].items() if p.get("entities_require_heating")],
        "heat_watts": {
            k: _energy(entity["heating_energy"])
            for group in raw.values()
            for k, entity in group.items()
            if isinstance(entity, dict) and entity.get("heating_energy")
        },
        "entity_conditions": {
            k: entity["surface_conditions"]
            for kind in (
                "roboport",
                "lightning-attractor",
                "beacon",
                "inserter",
                "electric-pole",
                "transport-belt",
                "splitter",
                "underground-belt",
                "pipe",
                "pipe-to-ground",
                "pump",
                "storage-tank",
            )
            for k, entity in raw.get(kind, {}).items()
            if entity.get("surface_conditions")
        },
        "fluids": {
            n: f["default_temperature"]
            for n, f in raw["fluid"].items()
            if not f.get("parameter") and n != "fluid-unknown"
        },
        "stack_sizes": {
            k: obj["stack_size"]
            for group in raw.values()
            for k, obj in group.items()
            if isinstance(obj, dict) and "stack_size" in obj and obj["stack_size"] < 16
        },
        "spoil_ticks": {
            n: obj["spoil_ticks"]
            for group in raw.values()
            for n, obj in group.items()
            if isinstance(obj, dict) and obj.get("spoil_ticks")
        },
        "machines": {
            n: _machine(m, fuels)
            for n, m in (raw["assembling-machine"] | raw["furnace"]).items()
            if m["energy_source"]["type"] == "electric"
            or m["energy_source"].get("burner_usage") in ("nutrients", "food")
        },
        "bonus": {
            effect["recipe"]: [key.removesuffix("-productivity"), effect["change"]]
            for key, tech in raw["technology"].items()
            for effect in tech.get("effects", [])
            if effect["type"] == "change-recipe-productivity"
        },
    }
    if game == "space-age":
        tower = raw["reactor"]["heating-tower"]
        heat = tower["heat_buffer"]
        energy = tower["energy_source"]
        accepted = set(energy["fuel_categories"]) & set(
            raw["inserter"]["burner-inserter"]["energy_source"]["fuel_categories"]
        )
        rules["thermal"] = dict(
            freezing=raw["utility-constants"]["default"]["freezing_temperature"],
            maximum=heat["max_temperature"],
            watts=_energy(tower["consumption"]),
            effectivity=energy["effectivity"],
            tower_capacity=_energy(heat["specific_heat"]),
            pipe_capacity=_energy(raw["heat-pipe"]["heat-pipe"]["heat_buffer"]["specific_heat"]),
            ports=[[*c["position"], c["direction"]] for c in heat["connections"]],
            fuels={name: joules for cat in sorted(accepted) for name, joules in fuels[cat]},
        )
        rules["lightning"] = {
            name: raw["lightning-attractor"]["lightning-rod"]["range_elongation"]
            for name, planet in raw["planet"].items()
            if planet.get("lightning_properties", {}).get("lightnings_per_chunk_per_tick")
        }
        rules["rocket"] = {
            "weight": raw["utility-constants"]["default"]["default_rocket_lift_weight"],
            "slots": raw["rocket-silo-rocket"]["rocket-silo-rocket"]["inventory_size"],
        }
    b = raw["beacon"]["beacon"]
    rules["beacon"] = dict(
        base=b["distribution_effectivity"],
        per_quality=b["distribution_effectivity_bonus_per_quality_level"],
        profile=[round(x, 6) for x in b["profile"][:24]],
        slots=b["module_slots"],
    )
    rules["levels"] = {k: r["level"] for k, r in raw["quality"].items() if k != "quality-unknown"}
    rules["modules"] = {k: raw["module"][k]["effect"] for k in ("productivity-module-3", "speed-module-3")}
    rules["belts"] = {
        name or "basic": dict(
            speed=raw["transport-belt"][prefix + "transport-belt"]["speed"],
            reach=raw["underground-belt"][prefix + "underground-belt"]["max_distance"],
        )
        for name in ("turbo", "express", "fast", "")
        for prefix in (name + "-" if name else "",)
        if prefix + "transport-belt" in raw["transport-belt"]
    }
    rules["recipes"] = {name: _recipe(r) for name, r in sorted(raw["recipe"].items())}
    return rules


def save_rules(path, data):
    """Keep each recipe on one line so prototype changes have local diffs."""
    path.parent.mkdir(parents=True, exist_ok=True)
    tables = [k for k in ("cargo", "recipes") if k in data]
    content = json.dumps({k: v for k, v in data.items() if k not in tables}, indent=2).removesuffix("\n}")
    for field in tables:
        rows = [f"    {json.dumps(k)}: {json.dumps(v)}" for k, v in data[field].items()]
        content += ',\n  "' + field + '": {\n' + ",\n".join(rows) + "\n  }"
    path.write_text(content + "\n}\n", encoding="utf-8", newline="\n")


def bind_sockets(data):
    # A recipe may map two physical openings to the same fluid storage index.
    from fbg.planning.catalog import _permitted

    tasks = []
    for name, r in data["recipes"].items():
        if not (r["inputs"].keys() | r["outputs"].keys()) & data["fluids"].keys():
            continue
        for key, m in data["machines"].items():
            if not (m["fluid_ports"] and set(r["categories"]) & set(m["categories"])):
                continue
            for properties in data["surfaces"].values():
                if _permitted(r.get("surface_conditions", ()), properties) and _permitted(
                    m["surface_conditions"], properties
                ):
                    tasks.append(dict(name=key, recipe=name, properties=properties))
                    break
    ctrl = Path(__file__).with_name("sockets.lua").read_text(encoding="utf-8")
    result = Lab("sockets").benchmark(ctrl, tasks, 3)
    materials = {k for rec in data["recipes"].values() for side in ("inputs", "outputs") for k in rec[side]}
    data["cargo"] = {k: row for k, row in sorted(result["cargo"].items()) if k in materials}
    for task, groups in zip(tasks, result["sockets"], strict=True):
        if not groups:
            continue
        machine = task["name"]
        r = data["recipes"][task["recipe"]]
        sockets = data["machines"][machine]["fluid_ports"]
        mappings = {}
        for flag in ("input", "output"):
            pins = [t[2:] for t in sockets if t[0] == flag]
            ids = []
            shared = []
            for pts in groups:
                choices = [pins.index([x, y]) for x, y, dx, dy in pts if [x, y] in pins]
                if choices:
                    ids.append(min(choices))
                    shared.append(sorted(choices))
            if any(len(v) > 1 for v in shared):
                r.setdefault("shared_sockets", {}).setdefault(machine, {})[flag] = shared
            if ids != list(range(len(ids))):
                mappings[flag] = ids
        if mappings:
            r.setdefault("socket_indices", {})[machine] = mappings


def export(directory, *, refresh=False):
    version = json.loads((GAME_DATA / "base/info.json").read_bytes())["version"]
    for game, filename in DATASETS.items():
        job = "prototypes-" + game
        path = WORK / job / "script-output/data-raw-dump.json"
        if refresh or not path.exists():
            Lab(job, game=game).command("dump", "--dump-data")
        data = extract(path, game, version)
        if game == "space-age":
            bind_sockets(data)
        save_rules(directory / filename, data)
        print(game, version, len(data["recipes"]), directory / filename)


if __name__ == "__main__":
    import argparse

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=WORK / "extracted")
    parser.add_argument("--dump", action="store_true", help="refresh both official prototype dumps")
    args = parser.parse_args()
    export(args.out, refresh=args.dump)
