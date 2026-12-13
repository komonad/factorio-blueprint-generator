"""Validated, serializable constraints for search and replay."""

from __future__ import annotations

import json
from dataclasses import dataclass, field, fields
from fractions import Fraction as F
from math import isfinite
from pathlib import Path

from fbg.placement.floorplan import Floor
from fbg.planning.model import FLUIDS, LEVELS, MAXIMUM, Plan
from fbg.planning.optimizer import choose
from fbg.planning.recipes import PACKS, RAW
from fbg.solver.allocation import Allocation
from fbg.synthesis.cells import Settings

OBJECTIVES = ("balanced", "area", "arms", "cost", "inputs", "underground", "wiring", "machines", "entities")


@dataclass
class Job:
    per_min: dict = field(default_factory=lambda: dict.fromkeys(PACKS, 14400))
    raw: tuple = RAW
    levels: dict = field(default_factory=lambda: LEVELS.copy())
    recipes: dict = field(default_factory=dict)
    buildings: dict = field(default_factory=dict)
    power: dict = field(default_factory=dict)
    constraints: dict = field(default_factory=dict)
    optimize: list = field(default_factory=list)
    input_prices: dict = field(default_factory=dict)
    build_prices: dict = field(default_factory=dict)
    input_limits_s: dict = field(default_factory=dict)
    objective: str = "balanced"
    planner: str = "fixed"
    oil: str = "crude"
    discharge: str = "adaptive"
    design: dict = field(default_factory=dict)
    floor: dict = field(default_factory=dict)
    allocation: dict = field(default_factory=dict)
    area_slack: float = 0.05
    max_interface: int | None = None
    max_depth: int | None = None
    max_arms: int | None = None
    max_entities: int | None = None
    max_cost: float | None = None
    attempts: int = 12
    keep: int = 1
    warmup: int = 340
    copies: int = 1
    sample: int = 48
    seconds: int = 105
    stall: tuple = ()
    strict: bool = False
    activity: bool = True
    arm_activity: bool = True
    surface_activity: bool = True
    seed: int = 104
    job: str = "verify"

    @property
    def rates(self):
        return {k: F(str(n)) / 60 for k, n in self.per_min.items()}

    def check(self):
        if not self.per_min or any(q <= 0 or k in FLUIDS or k in self.raw for k, q in self.rates.items()):
            raise ValueError("each requested output must be a positive, internally produced item")
        if self.objective not in OBJECTIVES or self.oil not in ("crude", "water"):
            raise ValueError("unknown objective or oil route")
        if self.discharge not in ("adaptive", "straight"):
            raise ValueError("discharge must be adaptive or straight")
        if self.planner not in ("fixed", "milp"):
            raise ValueError("planner must be fixed or milp")
        from fbg.objectives import priorities, validate
        from fbg.placement.poles import Grid

        Grid.parse(self.power)
        validate(self.constraints)
        ranking = dict(priorities(self.optimize))
        self.levels = LEVELS | self.levels
        for k, n in self.levels.items():
            if k not in MAXIMUM or type(n) is not int or not 0 <= n <= MAXIMUM[k]:
                raise ValueError(f"invalid research {k}={n}")
        for k in ("attempts", "keep", "warmup", "sample", "seconds", "copies"):
            if type(getattr(self, k)) is not int or getattr(self, k) < 1:
                raise ValueError(f"{k} must be a positive integer")
        if "tick_us" in ranking and self.copies < 2:
            raise ValueError("tick_us optimization requires measurements with copies >= 2")
        for key in ("max_interface", "max_depth", "max_arms", "max_entities", "max_cost"):
            value = getattr(self, key)
            if value is not None and (not isfinite(value) or value <= 0):
                raise ValueError(f"{key} must be positive and finite")
        if not 0 <= self.area_slack <= 1:
            raise ValueError("invalid interface selection")
        inlets = self.floor.get("inlets", {})
        if (
            not isinstance(inlets, dict)
            or set(inlets) - (set(self.raw) - set(FLUIDS))
            or any(type(n) is not int or n < 1 for n in inlets.values())
        ):
            raise ValueError("inlets require positive integer limits on external items")
        if self.seed < 0 or set(self.input_limits_s) - set(self.raw):
            raise ValueError("invalid seed or external limits")
        for values in (self.input_prices, self.build_prices, self.input_limits_s):
            if any(not isfinite(v) or v < 0 for v in values.values()):
                raise ValueError("nonnegative, finite prices and limits required")
        if self.stall and (len(self.stall) != 2 or not 0 < self.stall[0] < self.stall[1] < self.warmup):
            raise ValueError("stall must be within warmup")
        for obj, opts in [(Settings, self.design), (Floor, self.floor), (Allocation, self.allocation)]:
            unknown = set(opts) - {f.name for f in fields(obj)}
            if unknown:
                raise ValueError(f"unknown {obj.__name__} fields {sorted(unknown)}")
        return self

    def plan(self):
        self.check()
        if self.planner == "milp":
            result = choose(
                self.rates,
                levels=self.levels,
                raw=self.raw,
                prices=self.input_prices,
                forced=self.recipes,
                buildings=self.buildings,
                oil=self.oil,
                limits=self.input_limits_s,
                objective=self.objective
                if self.objective not in ("underground", "wiring", "entities")
                else "area",
            )
            p = result.plan
            proof = dict(engine=result.engine, value=result.value, bound=result.bound, counts=result.counts)
        else:
            p = Plan(self.levels, self.recipes, self.buildings, tuple(self.raw)).solve(self.rates, self.oil)
            proof = dict(engine="fractions")
        minimum = p.belt_needs()
        for k, n in self.floor.get("inlets", {}).items():
            if n < minimum.get(k, 0):
                raise ValueError(f"{k} requires at least {minimum[k]} full belts")
        if self.constraints.get("max_input_belts", float("inf")) < sum(minimum.values()):
            raise ValueError(f"at least {sum(minimum.values())} full input belts required")
        for k, bound in self.input_limits_s.items():
            if p.inputs.get(k, 0) > F(str(bound)):
                raise ValueError(f"{k} exceeds operating input limit {bound}/s")
        return p, proof

    def goals(self):
        """Serialize the production problem separately from a frozen placement."""
        from dataclasses import asdict

        self.check()
        defaults = Job()
        requested = asdict(self)
        fields_ = {
            k: v
            for k, v in requested.items()
            if k not in ("design", "floor", "allocation", "job", "seed", "per_min")
            and v != getattr(defaults, k)
        }
        if set(self.per_min) == set(PACKS) and len(set(self.per_min.values())) == 1:
            target = {"spm": next(iter(self.per_min.values()))}
        else:
            target = {"per_min": self.per_min}
        return target | fields_

    @classmethod
    def read(cls, path):
        fields_ = json.loads(Path(path).read_text(encoding="utf-8-sig"))
        if not isinstance(fields_, dict):
            raise ValueError("design constraints must be a JSON object")
        if "spm" in fields_:
            n = fields_.pop("spm")
            if "per_min" in fields_ or type(n) not in (int, float) or not isfinite(n) or n <= 0:
                raise ValueError("spm is a positive common target and excludes per_min")
            fields_["per_min"] = dict.fromkeys(PACKS, n)
        fields_.pop("hand_fraction", None)
        fields_.get("allocation", {}).pop("economy", None)
        for k in ("stall", "raw"):
            if k in fields_:
                fields_[k] = tuple(fields_[k])
        known = {f.name for f in fields(cls)}
        if not isinstance(fields_, dict) or set(fields_) - known:
            raise ValueError(f"unknown job fields in {path}")
        return cls(**fields_).check()
