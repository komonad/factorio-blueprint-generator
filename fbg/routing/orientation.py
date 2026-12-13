"""Choose independent left and right endpoints for the two faces of an assembly row."""

from collections import defaultdict
from copy import deepcopy
from math import floor

from fbg.board import tiles
from fbg.planning.model import MACH
from fbg.routing.junctions import estimate
from fbg.synthesis.cells import Pin


def reflect(c, top, bottom):
    from fbg.placement.packing import core

    before = core(c)
    first = c.needs[0][2][0]
    size = MACH[first["name"]]["size"]
    y = floor(first["position"]["y"]) - size // 2
    centers = c.details["centers"]
    axis = centers[0] + centers[-1] - (size % 2 == 0)

    def selected(v):
        return (top and v < y) or (bottom and v >= y + size)

    def mirror(pt):
        return (axis - pt[0], pt[1]) if selected(pt[1]) else pt

    def direction(d):
        return (-d) % 16

    other = deepcopy(c)
    b = other.board
    b.occ = {}
    for e in b.entities:
        x, v = e["position"].values()
        if selected(floor(v)) and (e["name"].endswith("belt") or e["name"].endswith("inserter")):
            e["position"]["x"] = axis + 1 - x
            e["direction"] = direction(e.get("direction", 0))
        for p in tiles(e):
            if p in b.occ:
                return
            b.occ[p] = e
    b.reserved = set(map(mirror, b.reserved))
    if b.reserved.intersection(b.occ):
        return
    b.jumps = {
        (*mirror((x, v)), d, tier): (mirror(a), mirror(z)) for (x, v, d, tier), (a, z) in b.jumps.items()
    }
    if "hands" in b.tags:
        b.tags["hands"] = [
            (tuple(map(mirror, anchors)), tuple(map(mirror, slots))) for anchors, slots in b.tags["hands"]
        ]
    for t in other.inputs + other.outputs:
        p = t.pin
        if selected(p.y):
            t.pin = Pin(*mirror(p.at()), direction(p.d))
    new = core(other)
    if before[1:] != new[1:]:
        return
    other.details["reversed"] = [k for k, v in (("top", top), ("bottom", bottom)) if v]
    return other, before[0] - new[0]


def choose(g, points, width):
    """Optimize whole-row alternatives for fixed shelf slots using pin-level distances."""
    positions = {c.index: (x, y) for c, x, y, _, _ in points}
    adj = defaultdict(list)
    incident = defaultdict(list)
    offsets = {id(t): t.pin for c in g.cells for t in c.inputs + c.outputs}
    for a, z in g.edges:
        adj[a.owner].append(z)

    def visit(a, z, w):
        if g.cells[z.owner].kind in ("fork", "join"):
            for t in adj[z.owner]:
                visit(a, t, w * 0.75)
            return
        edge = a, z, w
        if a:
            incident[a.owner].append(edge)
        incident[z.owner].append(edge)

    for a, z in g.edges:
        if a.owner in positions:
            visit(a, z, 1)
    for t in g.external:
        visit(None, t, 1)

    def pin(t):
        p = offsets[id(t)]
        x, y = positions[t.owner]
        return (*p.at(x, y), p.d)

    def cost(i):
        score = 0
        for a, z, w in incident[i]:
            if a is None:
                score += pin(z)[0] * w
            else:
                u = pin(a)
                v = pin(z) if z.owner in positions else (width - 5, u[1], 4)
                score += estimate(u, v) * w
        return score

    def use(c, other, x):
        positions[c.index] = x, positions[c.index][1]
        for t, new in zip(c.inputs + c.outputs, other.inputs + other.outputs, strict=True):
            offsets[id(t)] = new.pin

    options = {}
    for c, x, y, _, _ in points:
        if c.kind != "row" or not c.details.get("centers") or c.details.get("switch"):
            continue
        if c.details.get("chain") and not c.details.get("bridge"):
            continue
        variants = [(c, x)]
        for top, bottom in ((True, False), (False, True), (True, True)):
            if (
                top
                and not c.inputs
                or bottom
                and (not c.outputs or "buffer" in c.details or "opposed" in c.details)
            ):
                continue
            result = reflect(c, top, bottom)
            if result:
                other, dx = result
                variants.append((other, x + dx))
        if len(variants) > 1:
            options[c.index] = variants
    chosen = {}
    for _ in range(3):
        for i, variants in options.items():
            c = g.cells[i]

            def price(v):
                use(c, *v)
                return cost(i)

            chosen[i] = min(variants, key=price)
            use(c, *chosen[i])
    result = []
    for c, x, y, cx, cy in points:
        if c.index in chosen:
            other, x = chosen[c.index]
            c.board, c.details, c.needs = other.board, other.details, other.needs
            for t in c.inputs + c.outputs:
                t.pin = offsets[id(t)]
        result.append((c, x, y, cx, cy))
    return result
