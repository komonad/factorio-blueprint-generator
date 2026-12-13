"""Power distribution footprints and ranges measured in the game."""

import json
from dataclasses import dataclass

from fbg.runtime import RESOURCES

POLES = json.loads((RESOURCES / "poles.json").read_text(encoding="utf8"))


@dataclass(frozen=True)
class Grid:
    pole: str = "substation"
    quality: str = "normal"
    aligned: bool = False
    adaptive: bool = False

    def __post_init__(self):
        if self.pole not in POLES or self.quality not in POLES[self.pole]:
            raise ValueError(f"unknown power equipment {self.pole} @ {self.quality}")
        if type(self.aligned) is not bool:
            raise ValueError("power.aligned must be true or false")
        if type(self.adaptive) is not bool:
            raise ValueError("power.adaptive must be true or false")
        if self.adaptive:
            object.__setattr__(self, "aligned", True)
        data = POLES[self.pole][self.quality]
        for key, value in data.items():
            object.__setattr__(self, key, value)
        # For a 2x2 pole the anchor lies between tiles. Odd spans include the center tile.
        object.__setattr__(self, "lo", int(self.supply))
        object.__setattr__(self, "hi", int(2 * self.supply) - self.lo)

    @classmethod
    def parse(cls, options):
        if not isinstance(options, dict) or set(options) - {"pole", "quality", "aligned", "alignment"}:
            raise ValueError("power accepts pole, quality and alignment")
        options = dict(options)
        if "alignment" in options:
            mode = options.pop("alignment")
            if mode not in ("free", "adaptive", "strict") or "aligned" in options:
                raise ValueError("use one power alignment mode: free, adaptive or strict")
            options.update(aligned=mode == "strict", adaptive=mode == "adaptive")
        return cls(**options)

    @classmethod
    def detect(cls, entities):
        kinds = {(e["name"], e.get("quality", "normal")) for e in entities if e["name"] in POLES}
        if len(kinds) > 1:
            raise ValueError("inconsistent power equipment")
        return cls(*next(iter(kinds))) if kinds else cls()

    def pads(self, p):
        x, y = p
        return (p,) if self.size == 1 else ((x - 1, y - 1), (x, y - 1), (x - 1, y), (x, y))

    def add(self, board, p):
        props = {} if self.quality == "normal" else dict(quality=self.quality)
        return board.add(self.pole, *p, **props)

    def covers(self, p, xy):
        return all(r - self.lo <= v < r + self.hi for r, v in zip(p, xy, strict=True))

    def vacancies(self, board, *, extra_rows=0):
        """Free powered tiles between the two interface columns."""
        from math import floor

        left, top, right, bottom = board.bounds()
        free = set()
        for e in board.entities:
            if e["name"] != self.pole:
                continue
            x, y = (floor(e["position"][axis]) for axis in ("x", "y"))
            free.update(
                (u, v)
                for u in range(max(left + 1, x - self.lo), min(right - 1, x + self.hi))
                for v in range(max(top - extra_rows, y - self.lo), min(bottom + extra_rows, y + self.hi))
                if (u, v) not in board.occ and (u, v) not in board.reserved
            )
        return free

    def summary(self):
        return dict(
            pole=self.pole,
            quality=self.quality,
            aligned=self.aligned,
            supply=int(2 * self.supply),
            reach=self.reach,
            size=self.size,
            alignment="adaptive" if self.adaptive else "strict" if self.aligned else "free",
        )


DEFAULT = Grid()
