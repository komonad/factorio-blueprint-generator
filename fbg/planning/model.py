"""Exact material balance and capacity bounds for deterministic science routes."""

from __future__ import annotations

import json
import math
from collections import defaultdict
from dataclasses import dataclass, field
from fractions import Fraction as F
from functools import cache
from itertools import product

from fbg.planning.recipes import DATA, PACKS, RAW, RESEARCH
from fbg.runtime import ROOT, write_json

RULES = json.loads(DATA.read_text(encoding="utf-8"), parse_float=F)
REC = RULES["recipes"]
MACH = RULES["machines"]
FLUIDS = set(RULES["fluids"]) | {"light-oil", "heavy-oil", "lubricant", "sulfuric-acid", "petroleum-gas"}
BELT_CAPACITY = int(RULES["belts"]["turbo"]["speed"] * 60 * 8 * 4)
AM, FOUNDRY, EM, CRYO, FURNACE, CHEM, OIL = MACH
PROD, SPEED = RULES["modules"]
LEVELS = dict(zip(RESEARCH, (1, 1, 0, 6)))
MAXIMUM = dict(zip(RESEARCH, (13, 15, 10, 15)))
CAST = {next(iter(r["outputs"])): name for name, r in REC.items() if name.startswith("casting-")}
MACHINE = {
    **{name: FOUNDRY for name in CAST.values()},
    "transport-belt": FOUNDRY,
    "stone-brick": FURNACE,
    "steel-plate": FURNACE,
    "advanced-oil-processing": OIL,
    "basic-oil-processing": OIL,
    "heavy-oil-cracking": CHEM,
    "light-oil-cracking": CHEM,
    "lubricant": CHEM,
    **{r: CRYO for r in ("plastic-bar", "sulfur", "sulfuric-acid", "battery")},
    **{
        r: EM
        for r in (
            "electronic-circuit",
            "advanced-circuit",
            "processing-unit",
            "productivity-module",
            "copper-cable",
        )
    },
}
MACHINE.update({key: AM for key in REC if key not in MACHINE})


def module(recipe):
    return PROD if REC[recipe]["prod"] else SPEED


def check_machine(recipe, building):
    if not set(REC[recipe]["categories"]) & set(MACH[building]["categories"]):
        raise ValueError(f"{building} cannot craft {recipe}")


def yield_factor(recipe, levels, building=None):
    building = building or MACHINE[recipe]
    check_machine(recipe, building)
    m = MACH[building]
    key, bonus = RULES["bonus"].get(recipe, ("", 0))
    prod = m["prod"] + bonus * levels.get(key, 0)
    if REC[recipe]["prod"]:
        prod += m["slots"] * RULES["modules"][PROD]["productivity"] * F(5, 2)
    return F(1) + min(REC[recipe]["limit"], prod)


@cache
def crafts(recipe, towers, building=None, speed_slots=None):
    """Continuous craft rate with legendary equipment. Belt and arm capacity are separate."""
    building = building or MACHINE[recipe]
    check_machine(recipe, building)
    m = MACH[building]
    b = RULES["beacon"]
    if towers < 0 or towers > len(b["profile"]):
        raise ValueError(towers)
    if speed_slots is None:
        speed_slots = 0 if REC[recipe]["prod"] else m["slots"]
    if not 0 <= speed_slots <= m["slots"] or (REC[recipe]["prod"] and speed_slots):
        raise ValueError(speed_slots)
    prod_slots = m["slots"] if REC[recipe]["prod"] else 0
    mod_speed = RULES["modules"][SPEED]["speed"] * F(5, 2)
    factor = 1 + prod_slots * RULES["modules"][PROD]["speed"] + speed_slots * mod_speed
    if towers:
        factor += (
            towers * b["slots"] * (b["base"] + 5 * b["per_quality"]) * b["profile"][towers - 1] * mod_speed
        )
    return max(factor, F(1, 5)) * F(5, 2) * m["speed"] / REC[recipe]["time"]


@dataclass
class Plan:
    levels: dict = field(default_factory=lambda: LEVELS.copy())
    alternatives: dict = field(default_factory=dict)
    buildings: dict = field(default_factory=dict)
    raw: tuple = RAW
    runs: dict = field(default_factory=lambda: defaultdict(F), init=False)
    inputs: dict = field(default_factory=lambda: defaultdict(F), init=False)
    targets: dict = field(default_factory=dict, init=False)

    def building(self, r):
        return self.buildings.get(r, MACHINE[r])

    def output(self, r, item):
        return REC[r]["outputs"][item] * yield_factor(r, self.levels, self.building(r))

    def require(self, item, rate):
        if not rate:
            return
        if item in self.raw or item in ("heavy-oil", "petroleum-gas"):
            self.inputs[item] += rate
            return
        r = self.recipe(item)
        count = rate / self.output(r, item)
        self.runs[r] += count
        for name, n in REC[r]["inputs"].items():
            self.require(name, n * count)

    def recipe(self, item):
        r = self.alternatives.get(item, CAST.get(item, item))
        if r not in REC or item not in REC[r]["outputs"]:
            raise ValueError(f"no route to {item}, add an allowed input or recipe")
        return r

    def oil(self, mode):
        # Joint production ties the three fractions together. All surplus heavy and light oil must crack.
        ref, basic, hc, lc = (
            "advanced-oil-processing",
            "basic-oil-processing",
            "heavy-oil-cracking",
            "light-oil-cracking",
        )
        h, light_oil, g = "heavy-oil", "light-oil", "petroleum-gas"
        need_h = self.inputs.pop(h, F()) if h not in self.raw else F()
        need_g = self.inputs.pop(g, F()) if g not in self.raw else F()
        h_to_l = self.output(hc, light_oil) / REC[hc]["inputs"][h]
        l_to_g = self.output(lc, g) / REC[lc]["inputs"][light_oil]
        min_ref = need_h / self.output(ref, h)
        max_ref = (need_g + need_h * h_to_l * l_to_g) / (
            self.output(ref, g) + (self.output(ref, light_oil) + self.output(ref, h) * h_to_l) * l_to_g
        )
        if max_ref < min_ref:
            raise ValueError("surplus petroleum cannot be consumed")
        a = {"crude": max_ref, "water": min_ref}[mode]
        heavy = max(F(), a * self.output(ref, h) - need_h) / REC[hc]["inputs"][h]
        light = (a * self.output(ref, light_oil) + heavy * self.output(hc, light_oil)) / REC[lc]["inputs"][
            light_oil
        ]
        b = (need_g - a * self.output(ref, g) - light * self.output(lc, g)) / self.output(basic, g)
        for r, count in zip((ref, basic, hc, lc), (a, b, heavy, light)):
            if count:
                self.runs[r] += count
                for name, n in REC[r]["inputs"].items():
                    if name in self.raw:
                        self.inputs[name] += count * n

    def solve(self, target=None, oil="crude"):
        self.inputs.clear()
        self.runs.clear()
        self.targets = {
            item: F(str(rate))
            for item, rate in (dict.fromkeys(PACKS, 240) if target is None else target).items()
        }
        if any(q < 0 for q in self.targets.values()):
            raise ValueError("negative demand")
        for item, rate in self.targets.items():
            self.require(item, rate)
        self.oil(oil)
        if set(self.inputs) - set(self.raw):
            raise ValueError(f"missing boundary inputs {set(self.inputs) - set(self.raw)}")
        self.check()
        return self

    def check(self):
        balance = defaultdict(F, self.inputs)
        for r, count in self.runs.items():
            if count < 0:
                raise ValueError(f"negative crafts for {r}")
            for name, n in REC[r]["inputs"].items():
                balance[name] -= count * n
            for name in REC[r]["outputs"]:
                balance[name] += count * self.output(r, name)
        for name, n in self.targets.items():
            balance[name] -= n
        residue = {k: v for k, v in balance.items() if v}
        if residue:
            raise ValueError(residue)

    def belt_needs(self):
        """Lower bound for homogeneous banks carrying four-high stacks."""
        return {k: math.ceil(q / BELT_CAPACITY) for k, q in self.inputs.items() if k not in FLUIDS and q}

    def materials(self):
        needs = self.belt_needs()
        out = {}
        for item, quantity in self.inputs.items():
            breakdown = {
                k: n * REC[k]["inputs"][item] for k, n in self.runs.items() if item in REC[k]["inputs"]
            }
            if sum(breakdown.values()) != quantity:
                raise ValueError(f"unbalanced input {item}")
            row = dict(
                rate_s=float(quantity),
                exact=str(quantity),
                consumers_s={k: float(v) for k, v in breakdown.items()},
            )
            if item in needs:
                n = needs[item]
                row.update(
                    belt_capacity=BELT_CAPACITY,
                    minimum_belts=n,
                    utilization=float(quantity / (n * BELT_CAPACITY)),
                    free_s=float(n * BELT_CAPACITY - quantity),
                )
            out[item] = row
        return out

    def summary(self, towers=8):
        operations = {}
        for r, rate in sorted(self.runs.items()):
            capacity = crafts(r, towers, self.building(r))
            operations[r] = dict(
                building=self.building(r),
                crafts_s=float(rate),
                factor=float(yield_factor(r, self.levels, self.building(r))),
                minimum_machines=math.ceil(rate / capacity),
                nominal_crafts_s=float(capacity),
                inputs={k: float(v * rate) for k, v in REC[r]["inputs"].items()},
                outputs={k: float(self.output(r, k) * rate) for k in REC[r]["outputs"]},
            )
        return dict(
            levels=self.levels,
            towers=towers,
            alternatives=self.alternatives,
            inputs={n: float(q) for n, q in self.inputs.items()},
            materials=self.materials(),
            minimum_machines=sum(op["minimum_machines"] for op in operations.values()),
            operations=operations,
        )


def pareto(rows, dimensions):
    seen = set()
    frontier = []
    for row in sorted(rows, key=dimensions):
        x = dimensions(row)
        if x in seen:
            continue
        seen.add(x)
        if any(all(a <= b for a, b in zip(y, x)) for y, _ in frontier):
            continue
        frontier.append((x, row))
    return [row for _, row in frontier]


def scenarios(levels):
    """Enumerate route choices with fixed equipment, oil at either feasible endpoint."""
    choices = ("iron-stick", "copper-cable", "pipe", "steel-plate", "low-density-structure")
    rows = []
    for bits in product([False, True], repeat=len(choices)):
        for oil in ("crude", "water"):
            alt = {item: item for item, chosen in zip(choices, bits) if chosen}
            p = Plan(levels, alt).solve(oil=oil)
            s = p.summary()
            rows.append(dict(routes=list(alt), oil=oil, inputs=s["inputs"], machines=s["minimum_machines"]))
    return pareto(rows, lambda x: (x["machines"], *(x["inputs"][n] for n in RAW)))


if __name__ == "__main__":
    for name, levels in [("zero", dict.fromkeys(RESEARCH, 0)), ("standard", LEVELS), ("cap", MAXIMUM)]:
        p = Plan(levels).solve()
        s = p.summary()
        s["frontier"] = scenarios(levels)
        write_json(ROOT / f"results/model-{name}.json", s)
        print(name, s["minimum_machines"], len(s["frontier"]), s["inputs"])
