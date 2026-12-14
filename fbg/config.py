"""Validated, serializable constraints for search and replay."""

from __future__ import annotations

import json
from dataclasses import dataclass, field, fields
from fractions import Fraction as F
from math import ceil, isfinite
from pathlib import Path

from fbg.placement.floorplan import Floor
from fbg.planning.catalog import catalog
from fbg.planning.model import LEVELS, Plan
from fbg.planning.optimizer import choose
from fbg.planning.recipes import BASE_RAW, PACKS, RAW
from fbg.solver.allocation import Allocation
from fbg.synthesis.cells import Settings

DEFAULT_WARMUP = 340
OBJECTIVES = (
    "balanced",
    "area",
    "occupancy",
    "arms",
    "cost",
    "inputs",
    "underground",
    "wiring",
    "machines",
    "entities",
)


@dataclass
class Job:
    per_min: dict = field(default_factory=lambda: dict.fromkeys(PACKS, 14400))
    game: str = "space-age"
    surface: str = "nauvis"
    expected: bool = False
    byproducts: bool = False
    raw: tuple | None = None
    levels: dict = field(default_factory=dict)
    recipes: dict = field(default_factory=dict)
    buildings: dict = field(default_factory=dict)
    productivity_modules: dict = field(default_factory=dict)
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
    warmup: int | str = "auto"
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

    def __post_init__(self):
        if self.raw is None:
            self.raw = BASE_RAW if self.game == "base" else RAW

    def warmup_for(self, entities=()):
        """Leave time for the farthest heat buffer to thaw and for the belts to fill."""
        if self.warmup != "auto":
            return self.warmup
        from fbg.placement.heating import startup_seconds

        watts = catalog(game=self.game).data.get("heat_watts", {})
        thaw = startup_seconds(entities, watts)
        return max(DEFAULT_WARMUP, ceil(thaw * 1.2) + 30)

    @property
    def rates(self):
        try:
            return {k: F(str(n)) / 60 for k, n in self.per_min.items()}
        except (ValueError, ZeroDivisionError) as exc:
            raise ValueError("per_min requires finite numbers or fractions") from exc

    def check(self, *, allow_empty=False):
        if not isinstance(self.game, str) or not isinstance(self.surface, str):
            raise ValueError("game and surface must be names")
        for key in ("expected", "byproducts"):
            if type(getattr(self, key)) is not bool:
                raise ValueError(f"{key} must be a boolean")
        rules = catalog(self.game, None if self.surface == "auto" else self.surface, self.expected)
        for key in (
            "per_min",
            "levels",
            "recipes",
            "buildings",
            "productivity_modules",
            "design",
            "floor",
            "allocation",
            "input_limits_s",
            "input_prices",
            "build_prices",
            "power",
            "constraints",
        ):
            obj = getattr(self, key)
            if not isinstance(obj, dict) or any(not isinstance(k, str) or not k for k in obj):
                raise ValueError(f"{key} must be an object with nonempty keys")
        if not isinstance(self.raw, (list, tuple)) or any(not isinstance(k, str) for k in self.raw):
            raise ValueError("raw must be a list of material names")
        if len(set(self.raw)) != len(self.raw):
            raise ValueError("duplicate external material")
        if unknown := set(self.raw) - rules.materials:
            raise ValueError(f"unknown external materials in {self.game}: {', '.join(sorted(unknown))}")
        for key in ("recipes", "buildings"):
            if any(not isinstance(v, str) or not v for v in getattr(self, key).values()):
                raise ValueError(f"{key} must map names to names")
        if (not allow_empty and not self.per_min) or any(
            q <= 0 or k in self.raw for k, q in self.rates.items()
        ):
            raise ValueError("each requested output must be a positive, internally produced material")
        if self.objective not in OBJECTIVES or self.oil not in ("crude", "water"):
            raise ValueError("unknown objective or oil route")
        if self.discharge not in ("adaptive", "straight"):
            raise ValueError("discharge must be adaptive or straight")
        if self.planner not in ("fixed", "milp", "auto"):
            raise ValueError("planner must be fixed, auto or milp")
        from fbg.objectives import priorities, validate
        from fbg.placement.poles import Grid

        Grid.parse(self.power)
        validate(self.constraints)
        ranking = dict(priorities(self.optimize))
        if self.game == "space-age":
            self.levels = LEVELS | self.levels
        bonuses = {k: value for k, value in rules.data["bonus"].values()}
        for k, n in self.levels.items():
            if k not in bonuses or type(n) is not int or n < 0 or n * bonuses[k] > 3:
                raise ValueError(f"invalid research {k}={n}")
        for k in ("attempts", "keep", "warmup", "sample", "seconds", "copies"):
            if k == "warmup" and self.warmup == "auto":
                continue
            if type(getattr(self, k)) is not int or getattr(self, k) < 1:
                raise ValueError(f"{k} must be a positive integer")
        for k in ("strict", "activity", "arm_activity", "surface_activity"):
            if type(getattr(self, k)) is not bool:
                raise ValueError(f"{k} must be a boolean")
        if not isinstance(self.job, str) or not self.job.replace("-", "").replace("_", "").isalnum():
            raise ValueError("job must be a nonempty lab name")
        if "tick_us" in ranking and self.copies < 2:
            raise ValueError("tick_us optimization requires measurements with copies >= 2")
        for key in ("max_interface", "max_depth", "max_arms", "max_entities", "max_cost"):
            value = getattr(self, key)
            if value is not None and (
                type(value) not in (float, int)
                or not isfinite(value)
                or value <= 0
                or (key != "max_cost" and type(value) is not int)
            ):
                raise ValueError(f"{key} must be positive and finite")
        if type(self.area_slack) not in (float, int) or not 0 <= self.area_slack <= 1:
            raise ValueError("invalid interface selection")
        inlets = self.floor.get("inlets", {})
        if (
            not isinstance(inlets, dict)
            or set(inlets) - (set(self.raw) - rules.fluids)
            or any(type(n) is not int or n < 1 for n in inlets.values())
        ):
            raise ValueError("inlets require positive integer limits on external items")
        if type(self.seed) is not int or self.seed < 0 or set(self.input_limits_s) - set(self.raw):
            raise ValueError("invalid seed or external limits")
        try:
            limits = [F(str(v)) for v in self.input_limits_s.values()]
        except (ValueError, ZeroDivisionError) as exc:
            raise ValueError("invalid external input limit") from exc
        if any(q < 0 for q in limits):
            raise ValueError("negative external input limit")
        for values in (self.input_prices, self.build_prices):
            if any(type(v) not in (int, float) or not isfinite(v) or v < 0 for v in values.values()):
                raise ValueError("nonnegative, finite prices required")
        if not isinstance(self.stall, (list, tuple)) or any(type(n) is not int for n in self.stall):
            raise ValueError("stall must be an array of seconds")
        if self.stall and (
            len(self.stall) != 2 or not 0 < self.stall[0] < self.stall[1] < self.warmup_for()
        ):
            raise ValueError("stall must be within warmup")
        for obj, opts in [(Settings, self.design), (Floor, self.floor), (Allocation, self.allocation)]:
            unknown = set(opts) - {f.name for f in fields(obj)}
            if unknown:
                raise ValueError(f"unknown {obj.__name__} fields {sorted(unknown)}")
        return self

    @property
    def planning_objective(self):
        return (
            "area"
            if self.objective in ("underground", "wiring", "entities", "occupancy")
            else self.objective
        )

    def plan(self):
        self.check()
        if self.surface == "auto":
            from fbg.planning.surfaces import select_surface

            return select_surface(self)
        if self.planner in ("milp", "auto"):
            result = choose(
                self.rates,
                levels=self.levels,
                game=self.game,
                automatic=self.planner == "auto",
                surface=self.surface,
                expected=self.expected,
                byproducts=self.byproducts,
                raw=self.raw,
                prices=self.input_prices,
                build_prices=self.build_prices,
                forced=self.recipes,
                buildings=self.buildings,
                productivity_modules=self.productivity_modules,
                oil=self.oil,
                limits=self.input_limits_s,
                objective=self.planning_objective,
            )
            p = result.plan
            proof = dict(
                engine=result.engine,
                value=result.value,
                bound=result.bound,
                counts=result.counts,
                variants=result.variants,
            )
        else:
            p = Plan(
                self.levels,
                self.recipes,
                self.buildings,
                tuple(self.raw),
                self.game,
                self.surface,
                self.productivity_modules,
                expected=self.expected,
                byproducts=self.byproducts,
            ).solve(self.rates, self.oil)
            proof = dict(engine=p.engine)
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
        defaults.levels = LEVELS
        requested = asdict(self)
        fields_ = {
            k: v
            for k, v in requested.items()
            if k not in ("design", "floor", "allocation", "job", "seed", "per_min")
            and v != getattr(defaults, k)
        }
        if (
            set(self.per_min) == set(PACKS)
            and len(set(self.per_min.values())) == 1
            and type(next(iter(self.per_min.values()))) in (int, float)
        ):
            target = {"spm": next(iter(self.per_min.values()))}
        else:
            target = {"per_min": self.per_min}
        return target | fields_

    @classmethod
    def read(cls, path):
        return cls.from_dict(json.loads(Path(path).read_text(encoding="utf-8-sig")))

    @classmethod
    def from_dict(cls, data):
        from copy import deepcopy

        fields_ = deepcopy(data)
        if not isinstance(fields_, dict):
            raise ValueError("design constraints must be a JSON object")
        if "spm" in fields_:
            n = fields_.pop("spm")
            if "per_min" in fields_ or type(n) not in (int, float) or not isfinite(n) or n <= 0:
                raise ValueError("spm is a positive common target and excludes per_min")
            fields_["per_min"] = dict.fromkeys(PACKS, n)
        fields_.pop("hand_fraction", None)
        if isinstance(fields_.get("allocation"), dict):
            fields_["allocation"].pop("economy", None)
        for k in ("stall", "raw"):
            if k in fields_:
                if not isinstance(fields_[k], (list, tuple)):
                    raise ValueError(f"{k} must be an array")
                fields_[k] = tuple(fields_[k])
        known = {f.name for f in fields(cls)}
        if extra := set(fields_) - known:
            raise ValueError(f"unknown job fields: {sorted(extra)}")
        return cls(**fields_).check()
