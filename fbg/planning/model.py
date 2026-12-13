"""Exact material accounting, equipment capacity and startup requirements."""

from __future__ import annotations

import math
from collections import defaultdict
from dataclasses import dataclass, field
from fractions import Fraction as F
from itertools import product

from fbg.planning.catalog import PROD, SPEED, catalog, product_amount
from fbg.planning.recipes import BASE_RAW, PACKS, RAW, RESEARCH
from fbg.runtime import ROOT, write_json

DEFAULT = catalog(surface=None)
RULES = DEFAULT.data
REC = DEFAULT.recipes
MACH = {k: v for k, v in DEFAULT.machines.items() if not v.get("planning_only")}
FLUIDS = DEFAULT.fluids
BELT_CAPACITY = DEFAULT.belt_capacity
belt_rate = DEFAULT.belt_rate
AM = "assembling-machine-3"
FOUNDRY = "foundry"
EM = "electromagnetic-plant"
CRYO = "cryogenic-plant"
FURNACE = "electric-furnace"
CHEM = "chemical-plant"
OIL = "oil-refinery"
LEVELS = dict(zip(RESEARCH, (1, 1, 0, 6)))
MAXIMUM = dict(zip(RESEARCH, (13, 15, 10, 15)))
MACHINE = DEFAULT.default


def module(recipe):
    return PROD if REC[recipe]["prod"] else SPEED


def check_machine(recipe, building):
    DEFAULT.check_machine(recipe, building)


def yield_factor(recipe, levels, building=None, *, prod_slots=None):
    return DEFAULT.factor(recipe, levels, building or MACHINE[recipe], prod_slots)


def crafts(recipe, towers, building=None, speed_slots=None, *, prod_slots=None):
    return DEFAULT.crafts(recipe, towers, building or MACHINE[recipe], speed_slots, prod_slots=prod_slots)


def installed_rate(recipe, towers, entity):
    """Read the actual loadout even after the production group moves."""
    if "items" not in entity:
        return crafts(recipe, towers, entity["name"])
    counts = {
        request["id"]["name"]: sum(slot.get("count", 1) for slot in request["items"]["in_inventory"])
        for request in entity["items"]
    }
    return crafts(recipe, towers, entity["name"], counts.get(SPEED, 0), prod_slots=counts.get(PROD, 0))


@dataclass
class Plan:
    levels: dict | None = None
    alternatives: dict = field(default_factory=dict)
    buildings: dict = field(default_factory=dict)
    raw: tuple | None = None
    game: str = "space-age"
    surface: str = "nauvis"
    productivity_modules: dict = field(default_factory=dict)
    expected: bool = False
    byproducts: bool = False
    nominal_towers: int = 8
    surplus: dict = field(default_factory=dict, init=False)
    runs: dict = field(default_factory=lambda: defaultdict(F), init=False)
    inputs: dict = field(default_factory=lambda: defaultdict(F), init=False)
    targets: dict = field(default_factory=dict, init=False)
    providers: dict = field(default_factory=dict, init=False)
    engine: str = field(default="fractions", init=False)

    def __post_init__(self):
        if self.raw is None:
            self.raw = BASE_RAW if self.game == "base" else RAW
        if self.levels is None:
            self.levels = {} if self.game == "base" else LEVELS.copy()

    @property
    def rules(self):
        return catalog(self.game, self.surface, self.expected)

    def building(self, r):
        return self.buildings.get(r, self.rules.default[r])

    def modules(self, r):
        return self.rules.productivity_slots(r, self.building(r), self.productivity_modules.get(r))

    def factor(self, r):
        return self.rules.factor(r, self.levels, self.building(r), self.modules(r))

    def capacity(self, r, towers):
        return self.rules.crafts(r, towers, self.building(r), prod_slots=self.modules(r))

    def ingredients(self, r):
        return self.rules.ingredients(r, self.nominal_towers, self.building(r), self.modules(r))

    def output(self, r, item):
        return product_amount(self.rules.recipes[r], item, self.factor(r))

    def raw_terminals(self):
        """External materials without a competing local recipe end the demand trace."""
        return set(self.raw) - self.alternatives.keys()

    def single_source(self, item):
        """Whether a cell can embed the entire local supply without splitting recipe quotas."""
        return item not in self.raw and len(self.providers.get(item, ())) < 2

    def mixed_solid(self, item):
        return (
            item not in self.rules.fluids and len(self.providers.get(item, ())) + (item in self.inputs) > 1
        )

    def recipe(self, item):
        routes = self.providers.get(item)
        if routes:
            if len(routes) != 1:
                raise ValueError(f"multiple providers for {item}: {', '.join(routes)}")
            return routes[0]
        if item in self.alternatives:
            return self.alternatives[item]
        for name, rec in self.rules.recipes.items():
            if item in rec["outputs"] and name.startswith("casting-"):
                return name
        if item in self.rules.recipes and item in self.rules.recipes[item]["outputs"]:
            return item
        raise ValueError(f"no selected recipe for {item}")

    def reset(self, targets):
        self.runs.clear()
        self.inputs.clear()
        self.surplus.clear()
        self.providers.clear()
        self.engine = "fractions"
        self.targets = {k: F(str(q)) for k, q in targets.items()}
        if not self.targets or any(q <= 0 for q in self.targets.values()):
            raise ValueError("expected positive demands")
        if set(self.targets) & set(self.raw):
            raise ValueError("outputs require local production")

    def install(self, runs, inputs):
        """Keep downstream-first enumeration stable for the geometry search."""
        from fbg.planning.balance import column

        for r in runs:
            for k, amount in column(self, r).items():
                if amount > 0:
                    self.providers.setdefault(k, []).append(r)
        joint = {
            k
            for r in runs
            if len(self.rules.recipes[r]["outputs"]) > 1
            for k in self.rules.recipes[r]["outputs"]
        }
        pending = list(reversed(self.targets))
        seen = set()
        while pending:
            item = pending.pop()
            if item in seen:
                continue
            seen.add(item)
            if item in inputs:
                self.inputs[item] = inputs[item]
            for name in self.providers.get(item, ()):
                if item in joint:
                    continue
                self.runs[name] = runs[name]
                pending.extend(reversed(self.ingredients(name)))
        # Append joint production before operations that further convert its fractions.
        for name in sorted(runs, key=lambda r: (len(self.rules.recipes[r]["outputs"]) == 1, r)):
            self.runs[name] = runs[name]
        self.inputs.update(inputs)

    def solve(self, target=None, oil="crude"):
        from fbg.planning.balance import fixed_balance

        self.reset(dict.fromkeys(PACKS, 240) if target is None else target)
        fixed_balance(self, oil)
        return self

    def check(self):
        balance = defaultdict(F, self.inputs)
        if self.inputs.keys() - set(self.raw) or any(q < 0 for q in self.inputs.values()):
            raise ValueError("invalid external inputs")
        for r, count in self.runs.items():
            if count < 0:
                raise ValueError(f"negative crafts for {r}")
            rec = self.rules.recipes[r]
            for name, n in self.ingredients(r).items():
                balance[name] -= count * n
            for name in rec["outputs"]:
                balance[name] += count * self.output(r, name)
        for name, n in self.targets.items():
            balance[name] -= n
        for name, n in self.surplus.items():
            if not self.byproducts or n <= 0:
                raise ValueError("invalid surplus")
            balance[name] -= n
        residue = {k: v for k, v in balance.items() if v}
        if residue:
            raise ValueError(residue)

    def available(self, supplies):
        """First-craft reachability uses gross ingredients, including catalysts and burner fuel."""
        pending = set(self.runs)
        have = set(supplies)
        while ready := {r for r in pending if self.ingredients(r).keys() <= have}:
            for r in ready:
                have.update(self.rules.recipes[r]["outputs"])
            pending -= ready
        return have

    def startup(self, supplies=None):
        """Missing inputs for one execution of each blocked recipe may share a seed."""
        have = self.available(self.inputs if supplies is None else supplies)
        return {
            r: {k: float(q) if q % 1 else int(q) for k, q in self.ingredients(r).items() if k not in have}
            for r in self.runs
            if not self.ingredients(r).keys() <= have
        }

    def outlets(self):
        """Every net co-product must leave the factory to sustain the planned rates."""
        if not self.surplus:
            return self.targets
        result = self.targets.copy()
        for item, amount in self.surplus.items():
            result[item] = result.get(item, 0) + amount
        return result

    def outlet_counts(self):
        """One drain per terminal fluid network and one loader per belt of solids."""
        return {
            k: 1 if k in self.rules.fluids else math.ceil(q / self.rules.belt_rate(k))
            for k, q in self.outlets().items()
        }

    def belt_needs(self):
        return {
            k: math.ceil(q / self.rules.belt_rate(k))
            for k, q in self.inputs.items()
            if k not in self.rules.fluids and q
        }

    def materials(self):
        needs = self.belt_needs()
        out = {}
        for item, quantity in self.inputs.items():
            consumers = {
                k: n * self.ingredients(k)[item]
                for k, n in self.runs.items()
                if item in self.ingredients(k)
            }
            producers = {
                k: n * self.output(k, item)
                for k, n in self.runs.items()
                if item in self.rules.recipes[k]["outputs"]
            }
            if sum(consumers.values()) - sum(producers.values()) != quantity:
                raise ValueError(f"unbalanced input {item}")
            row = dict(
                rate_s=float(quantity),
                exact=str(quantity),
                consumers_s={k: float(v) for k, v in consumers.items()},
            )
            if producers:
                row["internal_supply_s"] = {k: float(v) for k, v in producers.items()}
            if item in needs:
                n = needs[item]
                capacity = self.rules.belt_rate(item)
                row.update(
                    belt_capacity=capacity,
                    minimum_belts=n,
                    utilization=float(quantity / (n * capacity)),
                    free_s=float(n * capacity - quantity),
                )
            out[item] = row
        return out

    def summary(self, towers=None):
        from fbg.planning.balance import column

        if towers is None:
            towers = self.nominal_towers
        operations = {}
        for r, rate in sorted(self.runs.items()):
            recipe = self.rules.recipes[r]
            capacity = self.capacity(r, towers)
            operations[r] = dict(
                building=self.building(r),
                productivity_modules=self.modules(r),
                speed_modules=self.rules.machines[self.building(r)]["slots"] - self.modules(r),
                crafts_s=float(rate),
                factor=float(self.factor(r)),
                minimum_machines=math.ceil(rate / capacity),
                nominal_crafts_s=float(capacity),
                inputs={k: float(v * rate) for k, v in self.ingredients(r).items()},
                outputs={k: float(self.output(r, k) * rate) for k in recipe["outputs"]},
                net_s={k: float(v * rate) for k, v in column(self, r).items()},
            )
            if fuel := self.rules.fuel(r, self.nominal_towers, self.building(r), self.modules(r)):
                item, amount = fuel
                operations[r]["fuel"] = dict(
                    item=item,
                    rate_s=float(rate * amount),
                    per_craft=float(amount),
                    towers=self.nominal_towers,
                )
            if "shared_probability" in recipe or "independent_probability" in recipe:
                operations[r]["expected_output"] = True
            if "ignored_by_productivity" in recipe:
                operations[r]["excluded_per_craft"] = recipe["ignored_by_productivity"]
        return dict(
            game=self.game,
            version=self.rules.data["version"],
            surface=self.surface,
            levels=self.levels,
            towers=towers,
            alternatives=self.alternatives,
            targets={k: float(v) for k, v in self.targets.items()},
            inputs={n: float(q) for n, q in self.inputs.items()},
            materials=self.materials(),
            startup_blocked=self.startup(),
            surplus_s={k: float(v) for k, v in self.surplus.items()},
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
