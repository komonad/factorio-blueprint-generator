"""Tile geometry, native blueprint encoding and a small library of logistics primitives."""

from __future__ import annotations

import base64
import json
import zlib
from collections import Counter

from fbg.placement.poles import POLES, Grid
from fbg.planning.model import FURNACE, MACH, MACHINE, PROD, RULES, SPEED, check_machine, module

N, E, S, W = 0, 4, 8, 12
V = {N: (0, -1), E: (1, 0), S: (0, 1), W: (-1, 0)}
DIR = {d: k for k, d in V.items()}
BELT = "turbo-transport-belt"
UG = "turbo-underground-belt"
STACK, BULK = "stack-inserter", "bulk-inserter"
LOAD, FLUID, POWER = "ee-infinity-loader", "ee-infinity-pipe", "ee-infinity-accumulator-primary-output"
SIZE = (
    {n: m["size"] for n, m in MACH.items()}
    | {n: d["normal"]["size"] for n, d in POLES.items()}
    | {"beacon": 3, "heating-tower": 3, POWER: 2, "storage-tank": 3, "roboport": 4}
)
QUALITY = "legendary"
VERSION = (2 << 48) | (1 << 32) | (25 << 16) | 10


def encode(doc):
    data = json.dumps(doc, separators=(",", ":"), ensure_ascii=False).encode()
    return "0" + base64.b64encode(zlib.compress(data, 9)).decode()


def decode(text):
    text = text.strip()
    if text[0] != "0":
        raise ValueError("unknown exchange version")
    return json.loads(zlib.decompress(base64.b64decode(text[1:], validate=True)))


def belt_tier(name):
    for kind in ("transport-belt", "underground-belt", "splitter"):
        if name == kind:
            return "basic"
        if name.endswith("-" + kind):
            return name.removesuffix("-" + kind)
    return None


def belt_name(tier, kind):
    return kind if tier == "basic" else tier + "-" + kind


def dimensions(name, d):
    if name.endswith("splitter"):
        return (1, 2) if d in (E, W) else (2, 1)
    if name in ("pump", "decider-combinator", "arithmetic-combinator", "selector-combinator"):
        return (2, 1) if d in (E, W) else (1, 2)
    return (SIZE.get(name, 1),) * 2


def is_outlet(e):
    if e["name"] == FLUID:
        return e.get("infinity_settings", {}).get("mode") == "at-most"
    return e["name"] == LOAD and e.get("type") == "input"


def tiles(e):
    w, h = dimensions(e["name"], e.get("direction", N))
    x = e["position"]["x"] - w / 2
    y = e["position"]["y"] - h / 2
    if int(x) != x or int(y) != y:
        raise ValueError(f"not aligned to tile grid {e}")
    for xx in range(int(x), int(x) + w):
        for yy in range(int(y), int(y) + h):
            yield xx, yy


def slots(name, count, inventory, quality=QUALITY, *, offset=0):
    return (
        [
            {
                "id": {"name": name, "quality": quality},
                "items": {
                    "in_inventory": [
                        {"inventory": inventory, "stack": offset + i, "count": 1} for i in range(count)
                    ]
                },
            }
        ]
        if count
        else []
    )


def item_filters(*names):
    return [dict(index=i + 1, name=n, quality="normal", comparator="=") for i, n in enumerate(names) if n]


def move(p, d, n=1):
    dx, dy = V[d]
    return p[0] + n * dx, p[1] + n * dy


def opposite(d):
    return (d + 8) % 16


def direction(a, b):
    dx, dy = b[0] - a[0], b[1] - a[1]
    if bool(dx) == bool(dy):
        raise ValueError(f"expected non-empty orthogonal run {a} -> {b}")
    return DIR[(dx > 0) - (dx < 0), (dy > 0) - (dy < 0)]


def segment(a, b):
    d = direction(a, b)
    p = a
    while p != b:
        yield p, d
        p = move(p, d)


def underground_reach(tier):
    return 10 if tier == "pipe" else RULES["belts"][tier]["reach"]


def underground_pairs(entities):
    """Reconstruct every underground run from its two serialized endpoints."""
    ends = {
        next(tiles(e)): e
        for e in entities
        if e["name"] == "pipe-to-ground" or e["name"].endswith("underground-belt")
    }
    paired = set()
    for p, e in ends.items():
        pipe = e["name"] == "pipe-to-ground"
        d = e.get("direction", N)
        # Pipe directions face the surface connection. Belts face downstream.
        if (pipe and d not in (W, N)) or (not pipe and e["type"] != "input"):
            continue
        step = opposite(d) if pipe else d
        tier = "pipe" if pipe else belt_tier(e["name"])
        for n in range(1, underground_reach(tier) + 1):
            q = move(p, step, n)
            other = ends.get(q)
            if not other or other["name"] != e["name"]:
                continue
            if other.get("direction", N) != (step if pipe else d) or (
                not pipe and other["type"] != "output"
            ):
                continue
            if q in paired:
                raise ValueError(f"multiple underground partners for {q}")
            paired.update((p, q))
            yield p, q, tier
            break
        else:
            raise ValueError(f"no underground partner for {p}")
    if len(paired) != len(ends):
        raise ValueError(f"no underground partner for {min(ends.keys() - paired)}")


def footprint(occupied):
    xs, ys = zip(*occupied)
    return min(xs), min(ys), max(xs) + 1, max(ys) + 1


def equipment_grade(name):
    return QUALITY if name in MACH or name == "beacon" or name.endswith("inserter") else "normal"


def check_quality(entities, measured=None, *, grid=None):
    """The construction bill and the revived inventory must agree on quality."""
    total = 0
    grid = grid or Grid.detect(entities)
    expected = Counter()
    for e in entities:
        if e["name"] in POLES and e["name"] != grid.pole:
            raise ValueError("power equipment differs from specification")
        grade = grid.quality if e["name"] == grid.pole else equipment_grade(e["name"])
        if e.get("quality", "normal") != grade:
            raise ValueError(f"{e['name']} at {e['position']} requires {grade} quality")
        expected[grade] += 1
        for r in e.get("items", []):
            if r["id"].get("quality") != QUALITY:
                raise ValueError(f"{r['id']['name']} at {e['position']} requires {QUALITY} quality")
            total += sum(slot.get("count", 1) for slot in r["items"]["in_inventory"])
    if measured is not None:
        if measured.get("equipment") != expected:
            raise ValueError("equipment quality differs from blueprint")
        if dict(measured.get("module_qualities", {})) != ({QUALITY: total} if total else {}):
            raise ValueError("module quality differs from blueprint")
    return total


class Board:
    """Integer anchors are floor(center). Bounds use exclusive right and bottom edges."""

    def __init__(self):
        self.entities = []
        self.occ = {}
        self.wires = []
        self.net = {}
        self.sinks = {}
        self.reserved = set()
        self.jumps = {}
        self.tags = {}

    def add(self, name, x, y, d=N, **attrs):
        if not isinstance(x, int) or not isinstance(y, int) or d not in V:
            raise ValueError((name, x, y, d))
        w, h = dimensions(name, d)
        pos = dict(x=x + (w % 2) * 0.5, y=y + (h % 2) * 0.5)
        if equipment_grade(name) == QUALITY:
            attrs.setdefault("quality", QUALITY)
        e = dict(entity_number=len(self.entities) + 1, name=name, position=pos, **attrs)
        if d:
            e["direction"] = d
        for pt in tiles(e):
            if pt in self.occ:
                o = self.occ[pt]
                raise ValueError(
                    f"{pt}: {name} at {(x, y)} overlaps {o['name']} {o.get('recipe', '')} at {o['position']}"
                )
        self.entities.append(e)
        for pt in tiles(e):
            self.occ[pt] = e
        return e

    def remove(self, entities, *, production=False, support=False):
        ids = {e["entity_number"] for e in entities}
        if any(a in ids or b in ids for a, _, b, _ in self.wires):
            raise ValueError("cannot remove wired entity")
        for e in entities:
            worker = e["name"] in MACH or e["name"].endswith("inserter")
            if (
                e["name"] not in ("beacon", BELT)
                and not (production and worker)
                and not (support and (e["name"] in POLES or e["name"] == "roboport"))
            ):
                raise ValueError("cannot remove net terminal")
        for e in entities:
            for p in tiles(e):
                del self.occ[p]
        self.entities = [e for e in self.entities if e["entity_number"] not in ids]
        number = {}
        for i, e in enumerate(self.entities, 1):
            number[e["entity_number"]] = i
            e["entity_number"] = i
        self.wires = [[number[a], i, number[b], j] for a, i, b, j in self.wires]

    def wire(self, a, b, first=1, second=None):
        self.wires.append([a["entity_number"], first, b["entity_number"], second or first])

    def machine(self, x, y, recipe, d=N, building=None, count=None, *, plan=None, **attrs):
        name = building or MACHINE[recipe]
        check_machine(recipe, name)
        n = MACH[name]["slots"] if count is None else count
        if name != FURNACE:
            attrs.update(recipe=recipe, recipe_quality="normal")
        if plan is None:
            items = slots(module(recipe), n, 4)
        else:
            if name != plan.building(recipe):
                raise ValueError(f"{recipe} expects {plan.building(recipe)}, got {name}")
            prod = plan.modules(recipe)
            items = slots(PROD, prod, 4) + slots(SPEED, n - prod, 4, offset=prod)
        return self.add(name, x, y, d, quality=QUALITY, items=items, **attrs)

    def beacon(self, x, y):
        return self.add("beacon", x, y, quality=QUALITY, items=slots(SPEED, 2, 1))

    def arm(self, x, y, travel, kind=BULK, *filters, quality=QUALITY, **settings):
        if filters:
            settings["filters"] = item_filters(*filters)
            settings["use_filters"] = True
        return self.add(kind, x, y, opposite(travel), quality=quality, **settings)

    def belt(self, x, y, d=E, tier="turbo"):
        return self.add(belt_name(tier, "transport-belt"), x, y, d)

    def path(self, *pts, tier="turbo"):
        """Route from the first tile up to, and excluding, the last tile."""
        for a, b in zip(pts, pts[1:]):
            if a == b:
                continue
            for p, d in segment(a, b):
                self.belt(*p, d, tier)
        return pts[-1]

    def tunnel(self, a, b, tier="turbo"):
        d = direction(a, b)
        length = abs(a[0] - b[0]) + abs(a[1] - b[1])
        reach = underground_reach(tier)
        if not 2 <= length <= reach:
            raise ValueError((tier, a, b, length))
        cells = [(*p, d % 8, tier) for p, _ in segment(a, move(b, d))]
        for key in cells:
            if key in self.jumps:
                raise ValueError(f"underground conflict: {(a, b)} vs {self.jumps[key]}")
        self.jumps.update(dict.fromkeys(cells, (a, b)))
        if tier == "pipe":
            self.add("pipe-to-ground", *a, opposite(d))
            self.add("pipe-to-ground", *b, d)
        else:
            name = belt_name(tier, "underground-belt")
            self.add(name, *a, d, type="input")
            self.add(name, *b, d, type="output")
        return move(b, d)

    def pipe(self, x, y, material=""):
        if (x, y) in self.net and self.net[x, y] == material:
            return self.occ[x, y]
        e = self.add("pipe", x, y)
        self.net[x, y] = material
        return e

    def pipes(self, *pts, material=""):
        for a, b in zip(pts, pts[1:]):
            if a != b:
                for p, _ in segment(a, b):
                    self.pipe(*p, material)
        self.pipe(*pts[-1], material)

    def fluid(self, x, y, material, *, outlet=False):
        self.net[x, y] = material
        if outlet:
            self.sinks[x, y] = material
        return self.add(
            FLUID,
            x,
            y,
            infinity_settings=dict(
                name=material,
                percentage=0 if outlet else 1,
                temperature=RULES["fluids"].get(material, 25),
                mode="at-most" if outlet else "at-least",
            ),
        )

    def source(self, x, y, item, other=None, d=E):
        return self.add(
            LOAD, x, y, d, type="output", filters=item_filters(item, other or item), filter_mode="whitelist"
        )

    def sink(self, x, y, item):
        self.sinks[x, y] = item
        return self.add(LOAD, x, y, E, type="input")

    def bounds(self):
        return footprint(self.occ)

    def metrics(self):
        left, top, right, bottom = self.bounds()
        w, h = right - left, bottom - top
        counts = Counter(e["name"] for e in self.entities)
        bill = Counter()
        for e in self.entities:
            bill[e["name"], e.get("quality", "normal")] += 1
            for req in e.get("items", []):
                item = req["id"]
                bill[item["name"], item.get("quality", "normal")] += sum(
                    slot.get("count", 1) for slot in req["items"]["in_inventory"]
                )
        return dict(
            width=w,
            height=h,
            area=w * h,
            used=len(self.occ),
            entities=len(self.entities),
            arms=sum(n for k, n in counts.items() if k.endswith("inserter")),
            machines=sum(counts[n] for n in MACH),
            counts=dict(sorted(counts.items())),
            bill={f"{n}@{q}": c for (n, q), c in sorted(bill.items())},
        )

    def blueprint(self, label, description=""):
        icons = [
            {
                "index": i + 1,
                "signal": {"type": "fluid" if item in RULES["fluids"] else "item", "name": item},
            }
            for i, item in enumerate(list(dict.fromkeys(self.sinks.values()))[:4])
        ]
        return {
            "blueprint": dict(
                item="blueprint",
                label=label,
                version=VERSION,
                description=description,
                entities=self.entities,
                wires=self.wires,
                icons=icons,
            )
        }
