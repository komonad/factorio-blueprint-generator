"""Derive a deterministic planning model for a game profile and surface."""

from __future__ import annotations

from fractions import Fraction as F
from functools import cache

from fbg.planning.recipes import load_rules

PROD = "productivity-module-3"
SPEED = "speed-module-3"


def _permitted(conditions, properties):
    if properties is None:
        return True
    for limit in conditions:
        value = properties.get(limit["property"])
        if value is None or not limit.get("min", value) <= value <= limit.get("max", value):
            return False
    return True


def product_amount(recipe, item, factor):
    """Apply productivity only to the eligible part of this product."""
    gross = recipe["outputs"][item]
    exempt = recipe.get("ignored_by_productivity", {}).get(item, 0)
    if not 0 <= exempt <= gross:
        raise ValueError(f"invalid productivity exemption for {item}")
    return exempt + (gross - exempt) * factor


class Catalog:
    def __init__(self, game, surface):
        data = self.data = load_rules(game)
        self.game = game
        self.surface = surface
        if surface is not None and surface not in data["surfaces"]:
            raise ValueError(f"unknown surface {surface!r} for {game}")
        props = self.properties = data["surfaces"].get(surface)
        self.fluids = frozenset(data["fluids"])
        self.machines = {
            name: machine
            for name, machine in data["machines"].items()
            if _permitted(machine["surface_conditions"], props)
        }
        self.quality = data["levels"].get("legendary", 0)
        self.multiplier = 1 + F(3, 10) * self.quality
        self.max_stack = 4 if game == "space-age" else 1
        self.fastest_belt = max(data["belts"], key=lambda k: data["belts"][k]["speed"])
        self.belt_capacity = self.belt_rate(None)
        self.recipes = {}
        self.default = {}
        self.options = {}
        self.excluded = {}
        self.materials = set()
        for name, recipe in data["recipes"].items():
            options = self.options[name] = tuple(
                k
                for k, v in self.machines.items()
                if set(recipe["categories"]).intersection(v["categories"])
            )
            if not recipe.get("parameter"):
                self.materials.update(recipe["inputs"])
                self.materials.update(recipe["outputs"])
            reasons = []
            if recipe.get("parameter") or not recipe["outputs"]:
                reasons.append("placeholder")
            if recipe.get("hidden"):
                reasons.append("hidden")
            if any(
                key in recipe
                for key in (
                    "independent_probability",
                    "shared_probability",
                    "probability",
                    "extra_count_fraction",
                )
            ):
                reasons.append("random output")
            if not _permitted(recipe.get("surface_conditions", ()), props):
                reasons.append(f"surface conditions on {surface}")
            if not options:
                reasons.append("no supported machine")
            if reasons:
                self.excluded[name] = reasons
                continue
            self.recipes[name] = recipe
            self.default[name] = max(options, key=self._priority)

    def belt_rate(self, item, tier=None):
        """Items per second on two lanes with the highest permitted stack height."""
        speed = self.data["belts"][tier or self.fastest_belt]["speed"]
        stack = min(self.max_stack, self.data["stack_sizes"].get(item, self.max_stack))
        return int(speed * 60 * 8 * stack)

    def allows(self, entity):
        return _permitted(self.data["entity_conditions"].get(entity, []), self.properties)

    def _priority(self, name):
        m = self.machines[name]
        return m["prod"], m["slots"], m["speed"], -m["size"]

    def explain(self, name):
        if name in self.excluded:
            return f"{name}: {', '.join(self.excluded[name])}"
        return f"unknown recipe {name!r} in {self.game}"

    def check_machine(self, recipe, building):
        if recipe not in self.recipes:
            raise ValueError(self.explain(recipe))
        if building not in self.options[recipe]:
            raise ValueError(f"{building} cannot craft {recipe} on {self.surface}")

    def productivity_slots(self, recipe, building, selected=None):
        self.check_machine(recipe, building)
        maximum = self.machines[building]["slots"] if self.recipes[recipe]["prod"] else 0
        if selected is None:
            return maximum
        if type(selected) is not int or not 0 <= selected <= maximum:
            raise ValueError(f"{building} running {recipe} permits 0..{maximum} productivity modules")
        return selected

    def factor(self, recipe, levels, building, prod_slots=None):
        self.check_machine(recipe, building)
        m = self.machines[building]
        key, bonus = self.data["bonus"].get(recipe, ("", 0))
        prod = m["prod"] + bonus * levels.get(key, 0)
        count = self.productivity_slots(recipe, building, prod_slots)
        prod += count * self.data["modules"][PROD]["productivity"] * self.multiplier
        return F(1) + min(self.recipes[recipe]["limit"], prod)

    @cache
    def crafts(self, recipe, towers, building, speed_slots=None, *, prod_slots=None):
        """Continuous craft rate before logistics and duty-cycle losses."""
        self.check_machine(recipe, building)
        m = self.machines[building]
        b = self.data["beacon"]
        if towers < 0 or towers > len(b["profile"]):
            raise ValueError(f"unsupported beacon count {towers}")
        prod_slots = self.productivity_slots(recipe, building, prod_slots)
        if speed_slots is None:
            speed_slots = m["slots"] - prod_slots
        if not 0 <= speed_slots <= m["slots"] - prod_slots:
            raise ValueError(f"invalid speed module count {speed_slots}")
        effects = self.data["modules"]
        mod_speed = effects[SPEED]["speed"] * self.multiplier
        factor = 1 + prod_slots * effects[PROD]["speed"] + speed_slots * mod_speed
        if towers and m["beacons"]:
            factor += (
                towers
                * b["slots"]
                * (b["base"] + self.quality * b["per_quality"])
                * b["profile"][towers - 1]
                * mod_speed
            )
        return max(factor, F(1, 5)) * self.multiplier * m["speed"] / self.recipes[recipe]["time"]


@cache
def catalog(game="space-age", surface="nauvis"):
    return Catalog(game, surface)
