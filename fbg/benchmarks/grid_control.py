"""Counterfactual layout for profiling the geometry of an electrical grid."""

import json
from collections import defaultdict
from copy import deepcopy
from hashlib import sha256
from math import floor
from pathlib import Path

from fbg.board import decode, encode, tiles
from fbg.config import Job
from fbg.placement.alignment import layout
from fbg.placement.grid import verify_power
from fbg.placement.poles import Grid
from fbg.placement.power import electrical
from fbg.reports.audit import restore
from fbg.reports.metrics import body
from fbg.routing.surface import empty_spans
from fbg.runtime import write_json
from fbg.search import observe
from fbg.validation.simulation import spec


def perturb(text, radius=3):
    """Move only substation centers. Keep every copper endpoint and every load."""
    b = restore(text)
    grid = Grid.detect(b.entities)
    verify_power(b, grid)
    left, top, right, bottom = body(b).bounds()
    poles = {e["entity_number"]: e for e in b.entities if e["name"] == grid.pole}
    coords = {k: tuple(floor(e["position"][axis]) for axis in ("x", "y")) for k, e in poles.items()}
    adjacency = defaultdict(list)
    for i, a, j, c in b.wires:
        if a == c == 5:
            adjacency[i].append(j)
            adjacency[j].append(i)
    loads = [tuple(tiles(e)) for e in b.entities if electrical(e)]
    by_tile = defaultdict(set)
    for i, cells in enumerate(loads):
        for pt in cells:
            by_tile[pt].add(i)

    def served(p):
        x, y = p
        return {
            i
            for u in range(x - grid.lo, x + grid.hi)
            for v in range(y - grid.lo, y + grid.hi)
            for i in by_tile.get((u, v), ())
        }

    centers = {k: served(p) for k, p in coords.items()}
    degree = defaultdict(int)
    for covered in centers.values():
        for i in covered:
            degree[i] += 1
    before = layout(b, grid)
    if any(empty_spans(b)):
        raise ValueError("source contains an open underground crossing")
    shifts = []
    for key, e in poles.items():
        x, y = coords[key]
        original = set(grid.pads((x, y)))
        neighbours = [coords[n] for n in adjacency[key]]
        required = {i for i in centers[key] if degree[i] == 1}
        moves = []
        for dx in range(-radius, radius + 1):
            for dy in range(-radius, radius + 1):
                if not (dx or dy):
                    continue
                u, v = x + dx, y + dy
                pads = grid.pads((u, v))
                if any(
                    not (left <= a < right and top <= c < bottom)
                    or ((a, c) in b.occ and (a, c) not in original)
                    for a, c in pads
                ):
                    continue
                if any((u - a) ** 2 + (v - c) ** 2 > grid.reach**2 for a, c in neighbours):
                    continue
                misaligned = sum(u != a and v != c for a, c in neighbours)
                moves.append((-misaligned, abs(dx) + abs(dy), u, v))
        for _, _, u, v in sorted(moves):
            cover = served((u, v))
            if not required <= cover:
                continue
            for p in original:
                del b.occ[p]
            for p in grid.pads((u, v)):
                b.occ[p] = e
            if any(empty_spans(b)):
                for p in grid.pads((u, v)):
                    del b.occ[p]
                for p in original:
                    b.occ[p] = e
                continue
            for i in centers[key] - cover:
                degree[i] -= 1
            for i in cover - centers[key]:
                degree[i] += 1
            centers[key] = cover
            coords[key] = (u, v)
            e["position"]["x"] += u - x
            e["position"]["y"] += v - y
            shifts.append([key, x, y, u, v])
            break
    if not shifts:
        raise ValueError("no movable poles within radius")
    verify_power(b, grid)
    if body(b).bounds() != (left, top, right, bottom):
        raise ValueError("the control changes the factory envelope")
    bp = decode(text)
    original = deepcopy(bp["blueprint"]["entities"])
    for a, z in zip(original, b.entities, strict=True):
        if a["name"] == grid.pole:
            a["position"] = z["position"]
        if a != z:
            raise ValueError("a production entity differs from the source")
    bp["blueprint"]["entities"] = b.entities
    result = encode(bp)
    return result, dict(
        source=sha256(text.encode()).hexdigest(),
        sha256=sha256(result.encode()).hexdigest(),
        shifts=shifts,
        before=before,
        after=layout(b, grid),
        radius=radius,
    )


def control(source, dest, *, job="offset-control", radius=3):
    """Build and cold-test the electrical control before benchmarking."""
    source, dest = Path(source), Path(dest)
    config = Job.read(source / "replay.json")
    config.job = job
    config.power = {k: v for k, v in config.power.items() if k not in ("aligned", "adaptive")}
    plan, _ = config.plan()
    text = (source / "blueprint.txt").read_text(encoding="utf8").strip()
    (old,) = json.loads((source / "validation.json").read_text(encoding="utf8"))["cases"]
    result, delta = perturb(text, radius)
    if delta["source"] != old["blueprint_sha256"] or not old["passed"]:
        raise ValueError("unverified electrical control source")
    test = spec(
        "offset",
        result,
        [(o["name"], o["target"]) for o in old["outputs"]],
        surface=old.get("surface", "nauvis"),
    )
    test.update(
        clean_edges=True,
        pipes=old.get("pipe_assignments", []),
        guards=old.get("buffer_assignments", []),
        meters=old.get("lanes", []),
    )
    record = observe(config, test, plan, config.seconds)
    (case,) = record["cases"]
    if not case["passed"] or any(case[k] != old[k] for k in ("arms", "direct", "counts", "installed")):
        raise ValueError("failed electrical control check")
    write_json(dest / "validation.json", record)
    write_json(dest / "perturbation.json", delta)
    (dest / "blueprint.txt").write_text(result, encoding="utf8")
    return delta
