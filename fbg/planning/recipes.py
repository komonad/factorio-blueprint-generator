"""Extract the small deterministic subset of the active Space Age prototypes."""

import json
from pathlib import Path

from fbg.runtime import RESOURCES, WORK, Lab, write_json

DATA = RESOURCES / "rules.json"
PACKS = tuple(
    f"{name}-science-pack"
    for name in ("automation", "logistic", "military", "chemical", "production", "utility")
)
RAW = ("stone", "coal", "molten-iron", "molten-copper", "water", "crude-oil")
RECIPES = PACKS + tuple(
    """
    casting-iron casting-copper casting-steel casting-pipe casting-iron-gear-wheel
    casting-iron-stick casting-copper-cable casting-low-density-structure
    iron-stick copper-cable pipe steel-plate low-density-structure iron-gear-wheel
    stone-brick stone-wall grenade firearm-magazine piercing-rounds-magazine
    electronic-circuit advanced-circuit processing-unit productivity-module
    advanced-oil-processing basic-oil-processing heavy-oil-cracking light-oil-cracking
    lubricant battery plastic-bar sulfur sulfuric-acid inserter transport-belt
    engine-unit electric-engine-unit flying-robot-frame rail electric-furnace
""".split()
)
MACHINES = (
    "assembling-machine-3",
    "foundry",
    "electromagnetic-plant",
    "cryogenic-plant",
    "electric-furnace",
    "chemical-plant",
    "oil-refinery",
)
RESEARCH = ("processing-unit", "low-density-structure", "plastic-bar", "steel-plate")


def extract(path: Path):
    raw = json.loads(path.read_text(encoding="utf-8"))
    rules = {
        "recipes": {},
        "machines": {},
        "levels": {},
        "bonus": {},
        "fluids": {n: raw["fluid"][n]["default_temperature"] for n in RAW if n in raw["fluid"]},
    }
    for n in RECIPES:
        r = raw["recipe"][n]
        for item in r["ingredients"] + r["results"]:
            assert item.get("probability", 1) == 1 and "amount" in item
            assert not item.get("ignored_by_productivity")
        rules["recipes"][n] = dict(
            time=r.get("energy_required", 0.5),
            prod=r.get("allow_productivity", False),
            limit=r.get("maximum_productivity", 3),
            categories=r.get("categories", ["crafting"]),
            inputs={i["name"]: i["amount"] for i in r["ingredients"]},
            outputs={i["name"]: i["amount"] for i in r["results"]},
        )
    for n in MACHINES:
        m = raw["furnace" if n == "electric-furnace" else "assembling-machine"][n]
        rules["machines"][n] = dict(
            size=round(m["collision_box"][1][0] * 2 + 0.2),
            slots=m["module_slots"],
            speed=m["crafting_speed"],
            categories=m["crafting_categories"],
            prod=m.get("effect_receiver", {}).get("base_effect", {}).get("productivity", 0),
            fluid_ports=[
                [box["production_type"], c["direction"], *c["position"]]
                for box in m.get("fluid_boxes", [])
                for c in box["pipe_connections"]
            ],
        )
    for n in RESEARCH:
        for e in raw["technology"][n + "-productivity"]["effects"]:
            if e["type"] == "change-recipe-productivity" and e["recipe"] in RECIPES:
                rules["bonus"][e["recipe"]] = [n, e["change"]]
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
    }
    return rules


def bind_sockets(data):
    # A recipe may map two physical openings to the same fluid storage index.
    tasks = []
    for name, r in data["recipes"].items():
        for key, m in data["machines"].items():
            if not (m["fluid_ports"] and set(r["categories"]) & set(m["categories"])):
                continue
            tasks.append(dict(name=key, recipe=name))
    ctrl = Path(__file__).with_name("sockets.lua").read_text(encoding="utf-8")
    result = Lab("sockets").benchmark(ctrl, tasks, 3)
    for task, groups in zip(tasks, result, strict=True):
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


if __name__ == "__main__":
    import sys

    dump = WORK / "raw/script-output/data-raw-dump.json"
    if not dump.exists() or "--dump" in sys.argv:
        Lab("raw", game="space-age").command("dump", "--dump-data")
    data = extract(dump)
    dest = WORK / "extracted" / "rules.json"
    print(dest, {n: m["size"] for n, m in data["machines"].items()})
    bind_sockets(data)
    write_json(dest, data)
