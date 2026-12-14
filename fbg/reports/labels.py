"""Names and annotations shared by static and interactive factory maps."""

import json

from fbg.planning.recipes import PACKS
from fbg.runtime import RESOURCES

SURFACES = {
    "nauvis": "新地星",
    "vulcanus": "祝融星",
    "gleba": "句芒星",
    "fulgora": "雷神星",
    "aquilo": "玄冥星",
    "space-platform": "太空平台",
}

LABELS = json.loads((RESOURCES / "labels.json").read_bytes())

SHORT = dict(zip(PACKS, ("R", "G", "M", "B", "P", "Y"))) | {
    "recipe-switch": "A/B",
    "casting-iron": "Fe",
    "casting-copper": "Cu",
    "casting-steel": "St",
    "casting-copper-cable": "CuW",
    "casting-iron-gear-wheel": "Gr",
    "casting-pipe": "Pi",
    "casting-low-density-structure": "LD",
    "casting-iron-stick": "Rod",
    "electronic-circuit": "EC",
    "advanced-circuit": "AC",
    "processing-unit": "PU",
    "plastic-bar": "Pl",
    "electric-furnace": "Ef",
    "productivity-module": "Pr",
    "stone-brick": "Br",
    "rail": "Ra",
    "battery": "Ba",
    "sulfur": "S",
    "sulfuric-acid": "Ac",
    "engine-unit": "En",
    "electric-engine-unit": "EE",
    "flying-robot-frame": "Fr",
    "inserter": "In",
    "thruster-fuel": "燃料",
    "thruster-oxidizer": "氧化",
    "transport-belt": "Tb",
    "grenade": "Gr",
    "stone-wall": "W",
    "piercing-rounds-magazine": "Pm",
    "firearm-magazine": "Fm",
}


def caption(recipe, *, compact):
    """Use initials in dense cells and preserve complete names at larger scales."""
    if not compact:
        return LABELS.get(recipe, recipe)
    if recipe in SHORT:
        return SHORT[recipe]
    if recipe in LABELS:
        return LABELS[recipe][:2]
    words = recipe.split("-")
    return ("".join(part[:1] for part in words)[:3] if len(words) > 1 else recipe[:2]).upper()
