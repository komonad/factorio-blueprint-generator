"""Place generated cells in shelves, place small junctions, route nets and connect power."""

from __future__ import annotations

from collections import defaultdict
from dataclasses import dataclass, field
from math import sqrt
from random import Random

from fbg.board import Board, E, N, S, V, move
from fbg.placement.power import electrify
from fbg.routing.router import Link, RoutingError, flexible, route
from fbg.synthesis.cells import Pin


@dataclass(frozen=True)
class Floor:
    rows: int = 0
    gap: int = 2
    aisle: int = 3
    border: int = 4
    aspect: float = 1.7
    rounds: int = 55
    seed: int = 0
    anneal: int = 0
    inventory: bool = False
    align: bool = False
    squeeze: bool = False
    stitch: bool = False
    free_outputs: bool = True
    bank_weight: float = 1.0
    pivot: bool = False
    inset: float = 0
    locality: float = 0
    restarts: int = 1
    contour: bool = False
    intake: float = 0
    trim: int = 0
    rematch: bool = False
    reverse: bool = False
    trunk: int = 0
    bundle: int = 0
    rebalance: float = 0
    escape: float = 0
    source_capacity: float = 0
    source_saving: float = 0
    crop: tuple = (0, 0, 0, 0)
    compact_sinks: bool = False
    inlets: dict = field(default_factory=dict)
    exchange: float = 0
    supply_order: bool = False
    through: bool | str = False
    regional: bool = False
    inlet_reserve: float | None = None
    balance_ports: bool = False
    residual: str = "off"
    collect: bool = False
    spines: float = 0
    grid_freedom: int = 2
    grid_variant: int = 0
    interlock: bool = False
    repair: tuple = ()


def append(board, c, x, y):
    c.x, c.y = x, y
    offset = len(board.entities)
    for e in c.board.entities:
        d = e.get("direction", 0)
        attrs = {k: v for k, v in e.items() if k not in ("name", "entity_number", "position", "direction")}
        from math import floor

        board.add(e["name"], floor(e["position"]["x"]) + x, floor(e["position"]["y"]) + y, d, **attrs)
    for a, i, b, j in c.board.wires:
        board.wires.append([a + offset, i, b + offset, j])
    for (a, b, d, t), (src, dst) in c.board.jumps.items():
        board.jumps[x + a, y + b, d, t] = ((x + src[0], y + src[1]), (x + dst[0], y + dst[1]))
    for (a, b), material in c.board.net.items():
        board.net[x + a, y + b] = material
    for (a, b), item in c.board.sinks.items():
        board.sinks[x + a, y + b] = item
    for a, b in c.board.reserved:
        board.reserved.add((x + a, y + b))
    for anchors, slots in c.board.tags.get("hands", ()):
        # A junction placed later may share the same belt tier but carry a different net.
        hand = c.board.occ[anchors[0]]
        d = hand.get("direction", 0)

        def contact(p):
            for sign in (-1, 1):
                e = c.board.occ.get(move(p, d, sign), {})
                if e.get("name", "").endswith("belt"):
                    return sign, e.get("direction", 0), e["name"].split("-")[0]

        side = contact(anchors[0])
        legal = [p for p in slots if side is not None and contact(p) == side]
        if set(anchors) <= set(legal) and len(legal) > len(anchors):
            board.tags.setdefault("hands", []).append(
                ([(x + a, y + b) for a, b in anchors], [(x + a, y + b) for a, b in legal])
            )


def real(g, port):
    c = g.cells[port.owner]
    return Pin(port.pin.x + c.x, port.pin.y + c.y, port.pin.d)


def fold_sink(c, width):
    """Reserve a straight belt when upstream merging can change arrival phase."""
    (item,) = c.board.sinks.values()
    c.board = Board()
    if len(c.inputs) == 2:
        for t, d in zip(c.inputs, (S, N), strict=True):
            t.pin = Pin(0, 0, d)
        run = 2 if c.details.get("settle") else 1
        c.x = width - run - 1
        for x in range(run):
            c.board.belt(x, 0)
        c.board.sink(run, 0, item)
    else:
        (t,) = c.inputs
        t.pin = Pin(0, 0, E)
        c.x = width - 3
        c.board.belt(0, 0)
        c.board.belt(1, 0)
        c.board.sink(2, 0, item)


def assign_sinks(g, goals, height):
    """Assign unordered output slots by minimum total vertical travel."""
    from scipy.optimize import linear_sum_assignment

    starts = defaultdict(list)
    for a, z in g.edges:
        starts[z.owner].append((a, z))

    def sources(i):
        for item in g.cells[i].fluids:
            for c in g.cells:
                if c.kind != "goal":
                    yield from (y + c.y for _, y in c.fluids.get(item, ()))
        for a, z in starts[i]:
            if g.cells[a.owner].kind in ("join", "fork"):
                yield from sources(a.owner)
            else:
                yield real(g, a).y - z.pin.y

    profiles = [tuple(sources(c.index)) for c in goals]

    def cost(ys, y):
        if not ys:
            return 0
        return sum(abs(v - y) for v in ys) + 0.18 * abs(sum(ys) / len(ys) - y)

    best = None
    for shift in range(4):
        centers = list(range(2 + shift, height - 2, 4))
        if len(centers) < len(goals):
            continue
        matrix = [[cost(ys, y) for y in centers] for ys in profiles]
        ii, jj = linear_sum_assignment(matrix)
        assigned = {int(i): centers[int(j)] for i, j in zip(ii, jj)}
        # Refine each match without restricting it to a common slot pitch.
        for i in sorted(assigned, key=lambda i: len(profiles[i])):
            valid = [
                y
                for y in range(2, height - 2)
                if all(abs(y - z) >= 4 for k, z in assigned.items() if k != i)
            ]
            assigned[i] = min(valid, key=lambda y: (cost(profiles[i], y), abs(y - assigned[i])))
        score = sum(cost(profiles[i], y) for i, y in assigned.items())
        if best is None or score < best[0]:
            best = score, {goals[i].index: y for i, y in assigned.items()}
    if best is None:
        raise RoutingError("not enough free output slots")
    return best[1]


def place(g, f, *, exclusions=(), banks=None, power=None):
    from fbg.routing.matching import assign, reset

    reset(g)
    rnd = Random(f.seed)
    b = Board()
    shelves = [c for c in g.cells if c.kind not in ("goal", "join", "fork")]
    goals = [c for c in g.cells if c.kind == "goal"]
    nodes = [c for c in g.cells if c.kind in ("join", "fork")]
    sizes = {}
    for c in g.cells:
        x, y, u, v = c.bounds()
        sizes[c.index] = (u - x, v - y)
    length = sum(sizes[c.index][0] + f.gap for c in shelves)
    pitch = max(sizes[c.index][1] for c in shelves) + f.aisle
    rows = max(1, min(len(shelves), f.rows or round(sqrt(length / (f.aspect * pitch)))))
    raw_fluids = {k for c in g.cells for k in c.fluids if k in g.p.inputs}
    inlet_height = len(g.external) + 2 * len(raw_fluids) + 1
    height = max(rows * pitch - f.aisle + 2 * f.border, len(goals) * 4 + 4, inlet_height)
    consumers = defaultdict(list)
    producers = defaultdict(list)
    for a, z in g.edges:
        consumers[a.owner].append(z.owner)
        producers[z.owner].append(a.owner)
    goal_y = {c.index: (i + 0.5) * height / len(goals) for i, c in enumerate(goals)}
    affinity = {}

    def destination(i):
        if i not in affinity:
            children = [destination(j) for j in consumers[i]]
            extra = 1 if g.cells[i].kind in ("row", "fluid") else 0.15
            affinity[i] = (
                max((d for d, y in children), default=0) + extra,
                sum(y for d, y in children) / len(children) if children else goal_y.get(i, height / 2),
            )
        return affinity[i]

    # Keep each final lane near its output side while separating mirrored sources.
    for c in goals:
        for j, dep in enumerate(producers[c.index]):
            if g.cells[dep].kind == "row":
                offset = (j - (len(producers[c.index]) - 1) / 2) * pitch
                affinity[dep] = (1, goal_y[c.index] + offset)
    if g.cfg.shared:
        from fbg.placement.packing import strips

        scale = height

        def distance(i):
            depth, dy = destination(i)
            return depth, dy / scale

        width, height, points = strips(g, f, shelves, goals, distance, inlet_height)
        goal_y = {c.index: (i + 0.5) * height / len(goals) for i, c in enumerate(goals)}
        if f.reverse:
            from fbg.routing.orientation import choose

            points = choose(g, points, width)
        if f.trim:
            from fbg.placement.packing import horizontal

            width, points = horizontal(points, width, f)
        west, north, east, south = f.crop
        if any(f.crop):
            width -= west + east
            height -= north + south
            if height < max(inlet_height, len(goals) * 4 + 4) or width < 8:
                raise RoutingError("cropped interface exceeds floor")
            points = [(c, x - west, y - north, cx - west, cy - north) for c, x, y, cx, cy in points]
            from fbg.placement.packing import fit_frame

            points = fit_frame(points, width, height, f.compact_sinks)
        if f.repair:
            from fbg.placement.relax import shifts

            points = shifts(points, g, width, height, f.repair)
        if power and power.adaptive:
            from fbg.placement.grid import install
            from fbg.placement.lattice import register

            points, stations = register(g, points, width, height, f, power)
            install(b, stations, power)
            b.tags["grid"] = stations
        coords = {}
        for c, x, y, cx, cy in points:
            append(b, c, x, y)
            coords[c.index] = (cx, cy)
            if c.kind == "fan":
                for j in consumers[c.index]:
                    if j in goal_y:
                        goal_y[j] = c.outputs[0].pin.y + c.y
    else:
        bins = [[] for _ in range(rows)]
        fill = [0] * rows
        expected = length / rows
        order = sorted(
            shelves,
            key=lambda c: (
                destination(c.index)[0],
                -sizes[c.index][0],
                rnd.random() if f.seed else c.index,
            ),
        )
        for c in order:
            i = c.index
            size = sizes[i][0] + f.gap
            depth, dy = destination(i)
            if c.kind == "fluid":
                dy = height * 0.68
                depth = 100
            if f.seed:
                dy += rnd.uniform(-0.8, 0.8) * pitch

            def cost(j):
                off = abs(f.border + (j + 0.5) * pitch - dy)
                return (
                    max(0, fill[j] + size - expected) * 3 + fill[j] * (0.5 if depth > 1 else 1) + off,
                    j,
                )

            j = min(range(rows), key=cost)
            bins[j].append(c)
            fill[j] += size
        width = max(fill) - f.gap + 2 * f.border + 8
        coords = {}
        for j, row in enumerate(bins):
            row.sort(key=lambda c: -100 if c.kind == "fluid" else -destination(c.index)[0])
            available = max(fill) - fill[j]
            x = f.border + 2 + (available // 2 if len(row) == 1 else 0)
            for i, c in enumerate(row):
                left, top, _, _ = c.bounds()
                w, h = sizes[c.index]
                y = f.border + j * pitch + (pitch - f.aisle - h) // 2
                append(b, c, x - left, y - top)
                coords[c.index] = (x + w // 2, y + h // 2)
                x += w + f.gap
                if len(row) > 1:
                    x += ((i + 1) * available) // (len(row) - 1) - (i * available) // (len(row) - 1)
    if any(f.crop):
        if not g.cfg.shared:
            raise ValueError("crop requires shared placement")
        if any(x < 1 or x >= width - 1 or y < 0 or y >= height for x, y in set(b.occ) | b.reserved):
            raise RoutingError("cropped perimeter intersects a production cell")
    if f.free_outputs:
        goal_y = assign_sinks(g, goals, height)
    for c in goals:
        cy = max(2, min(height - 3, int(goal_y[c.index])))
        c.x, c.y = width - (1 if c.fluids else 5), cy
        coords[c.index] = (c.x, cy)
    if f.rematch:
        assign(g)
    if f.rebalance:
        from fbg.routing.redistribute import reassign

        reassign(g, f.rebalance)
    if f.through and f.pivot:
        from fbg.routing.taps import cascade

        b.tags["cascades"] = cascade(g, b, nodes, width, height)
    if f.trunk:
        if not f.pivot:
            raise ValueError("shared belts require directional junctions")
        from fbg.routing.matching import combine_lanes

        nodes.extend(combine_lanes(g, f.trunk))
    if f.bundle:
        if not f.pivot:
            raise ValueError("paired trunks require directional junctions")
        from fbg.routing.matching import bundle

        nodes.extend(bundle(g, f.bundle))
    balanced = {
        k
        for k, n in f.inlets.items()
        if f.balance_ports and (1 + g.cfg.reserve) * g.p.inputs.get(k, 0) > g.p.rules.belt_rate(k) * n
    }
    if f.residual != "off":
        if not f.pivot or f.residual not in ("tight", "all"):
            raise ValueError("residual feeds require directional junctions and a known mode")
        from fbg.routing.residual import apply

        b.tags["residual"] = apply(
            g, b, nodes, width, height, f.inlets, saturated_only=f.residual == "tight", collect=f.collect
        )
    if f.source_capacity:
        if not f.pivot or not 0 < f.source_capacity <= 240:
            raise ValueError("paired inputs need directional junctions and 0 < capacity <= 240")
        from fbg.routing.matching import pair_sources

        nodes.extend(pair_sources(g, f.source_capacity, f.source_saving, balanced=balanced))
        if f.through == "full":
            b.tags["cascades"] += cascade(g, b, nodes, width, height, sources=True)
    for source, target in g.edges:
        dest = g.cells[target.owner]
        if dest.kind == "goal" and len(dest.inputs) == 2 and g.cells[source.owner].details.get("mix"):
            dest.details["settle"] = True
    for c in goals:
        if f.compact_sinks and not c.fluids:
            fold_sink(c, width)
        append(b, c, c.x, c.y)
    avoid = set(b.reserved)
    heat_stubs = set() if g.p.surface in g.p.rules.data["heating"] else None

    def isolate(c):
        for ports, s in ((c.inputs, -1), (c.outputs, 1)):
            for t in ports:
                pin = real(g, t)
                stub = move(pin.at(), pin.d, s)
                avoid.add(stub)
                if heat_stubs is not None and (s == 1 or not flexible(b, pin, True)):
                    heat_stubs.add(stub)
        for points in c.fluids.values():
            for x, y in points:
                for d in V:
                    avoid.add(move((c.x + x, c.y + y), d))

    for c in shelves + goals:
        isolate(c)
    if f.pivot:
        from fbg.routing.junctions import place_nodes

        place_nodes(g, nodes, b, width, height, avoid, append, isolate, f.escape, exclusions, heat_stubs)
    else:
        pos = dict(coords)
        for c in nodes:
            pos[c.index] = (width / 2, height / 2)
        for _ in range(12):
            for c in nodes:
                i = c.index
                nbr = [pos[n] for n in consumers[i] + producers[i]] or [(width / 2, height / 2)]
                if not producers[i]:
                    nbr.append((0, sum(t[1] for t in nbr) / len(nbr)))
                pos[i] = tuple(sum(t[a] for t in nbr) / len(nbr) for a in range(2))
        for c in sorted(nodes, key=lambda c: (c.kind != "join", c.index)):
            ox, oy = map(round, pos[c.index])
            w, h = sizes[c.index]

            def valid(x, y):
                if not (2 <= x <= width - 8 and 1 <= y <= height - 2):
                    return False
                rect = range(-1, 2) if c.kind == "join" else range(2)
                # Adjacent splitter outputs need independent escape paths.
                return all(
                    (xx, yy + y) not in b.occ and (xx, yy + y) not in avoid
                    for xx in range(x - 1, x + w + 1 + (c.kind == "fork"))
                    for yy in rect
                )

            for radius in range(width + height):
                ring = [
                    (ox + i, oy + s * (radius - abs(i)))
                    for i in range(-radius, radius + 1)
                    for s in (-1, 1)
                ]
                spot = next((p for p in ring if valid(*p)), None)
                if spot:
                    break
            else:
                raise RoutingError(f"cannot place {c.kind}")
            append(b, c, *spot)
            isolate(c)
            avoid.update(b.reserved)
    links = [Link(real(g, a), real(g, z), a.item, a.rate) for a, z in g.edges]
    fluids = defaultdict(list)
    for c in g.cells:
        for k, ps in c.fluids.items():
            fluids[k].extend((x + c.x, y + c.y) for x, y in ps)
    from fbg.routing.interface import bank_positions

    raw_pipes = {k: pts for k, pts in fluids.items() if k in g.p.inputs}
    items = [(t.item, real(g, t).at()) for t in g.external]
    from fbg.routing.manifold import fits, ordered
    from fbg.routing.manifold import place as source_network

    banks_by_item = defaultdict(list)
    for p in sorted(g.external, key=lambda t: (t.item, real(g, t).y, real(g, t).x)):
        banks_by_item[p.item].append(p)
    if set(f.inlets) - set(g.p.raw):
        raise RoutingError("inlet limits require external items")
    options = {}
    penalties = dict(banks or {})
    for item, targets in banks_by_item.items():
        count = f.inlets.get(item, len(targets))
        if count < len(targets):
            if item in balanced:
                # Feed any partial-width group from the nearest outer row.
                # A full-width middle input then supplies two splitter sides.
                light = [i for i, t in enumerate(targets) if t.rate <= g.p.rules.belt_rate(item) / 2]
                if len(light) == 1:
                    i = light[0]
                    targets.insert(0 if i * 2 < len(targets) else len(targets), targets.pop(i))
            targets, plans = ordered(
                targets,
                count,
                capacity=g.p.rules.belt_rate(item),
                reserve=None if item in balanced else f.inlet_reserve,
            )
            banks_by_item[item] = targets
            options[item] = plans
            for y in range(height - len(targets) + 1):
                if not any(fits(b, y, t) for t in plans):
                    penalties[item, y] = float("inf")
    starts = bank_positions(items, raw_pipes, height, spread=f.bank_weight, penalties=penalties)
    b.tags["bank_positions"] = starts.copy()
    for k in sorted(raw_pipes):
        y = starts[k]
        source = b.fluid(0, y, k)
        if k in g.p.providers:
            # Leave room for recovered fluid before the external supply tops up the segment.
            source["infinity_settings"]["percentage"] = 0.5
        fluids[k].append((0, y))
    for item, targets in banks_by_item.items():
        start = starts[item]
        cap = f.inlets.get(item, len(targets))
        if cap < len(targets):
            pins = source_network(b, item, start, [p.rate for p in targets], cap, options=options[item])
        else:
            pins = []
            for j in range(len(targets)):
                b.source(0, start + j, item)
                pins.append(Pin(0, start + j))
        for p, origin in zip(targets, pins, strict=True):
            links.append(Link(origin, real(g, p), p.item, p.rate))
    # Every unused tile of either interface stays clear through power and routing.
    b.reserved.update((x, y) for x in (0, width - 1) for y in range(height))
    return b, width, height, links, fluids


def assemble(g, f=Floor()):
    if g.cfg.shared:
        from fbg.solver.allocation import allocate

        return allocate(g, f)
    b, w, h, links, fluids = place(g, f)
    paths = route(b, w, h, links, fluids, rounds=f.rounds, compact=g.cfg.compact, seed=f.seed)
    electrify(b)
    return b, paths
