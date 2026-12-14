"""Pin-aware placement of directed splitter and side-load junctions."""

from collections import defaultdict
from statistics import median

from fbg.board import Board, V, move
from fbg.routing.router import RoutingError
from fbg.synthesis.cells import Pin


def shapes(c):
    for d in V:
        for side in ((d + 4) % 16, (d - 4) % 16):
            if c.kind == "join":
                yield d, [(0, 0, side), (0, 0, (side + 8) % 16)], [(0, 0, d)], [], [(0, 0)]
            else:
                x, y = V[side]
                body = [(0, 0), (x, y)]
                pads = [(0, 0, d), (x, y, d)]
                for first in (0, 1):
                    yield d, [pads[first]], pads, [move(body[1 - first], d, -1)], body


def estimate(a, b):
    x, y, da = a
    u, v, db = b
    dx, dy = u - x, v - y
    score = abs(dx) + abs(dy)
    ax, ay = V[da]
    bx, by = V[db]
    if ax * dx + ay * dy <= 0:
        score += 7
    if bx * dx + by * dy <= 0:
        score += 5
    if da == db and (dx * ay != dy * ax):
        score += 4
    elif da != db:
        score += 2
    return score


def clearance(board, w, h, reserved, x, y, ins, outs, required):
    """Estimate turn and tunnel options at the three exclusive junction stubs."""
    from fbg.planning.model import RULES

    occupied = {(u + x, v + y) for u, v in required}

    def spare(p):
        return (
            0 < p[0] < w
            and 0 <= p[1] < h
            and p not in board.occ
            and p not in reserved
            and p not in occupied
            and p not in board.reserved
        )

    total = 0
    for pins, flip in ((outs, 0), (ins, 8)):
        for u, v, heading in pins:
            d = (heading + flip) % 16
            first = move((u + x, v + y), d)
            choices = sum(spare(move(first, (d + turn) % 16)) for turn in (0, 4, 12))
            if not choices:
                # A buried span's first tile and its landing both keep the incoming heading.
                for tier in ("turbo", "express"):
                    for step in range(RULES["belts"][tier]["reach"] + 1):
                        p = move(first, d, step)
                        if (*p, d % 8, tier) in board.jumps:
                            break
                        if step >= 2 and spare(p) and spare(move(p, d)):
                            choices = 1
                            total += 1.5
                            break
                    if choices:
                        break
            if not choices:
                return None
            total += (3 - choices) ** 2 / 4
    return total


def place_nodes(g, nodes, b, w, h, avoid, append, isolate, escape=0, exclusions=(), heat_stubs=None):
    cold = heat_stubs is not None
    indices = {c.index for c in nodes}
    edges = defaultdict(list)
    for a, z in g.edges:
        edges[z.owner].append((z, a))
        edges[a.owner].append((a, z))
    done = set()
    centers = {c.index: (w // 2, h // 2) for c in nodes}

    def pin(t):
        c = g.cells[t.owner]
        if c.index in indices and c.index not in done:
            return (*centers[c.index], 4)
        return (*t.pin.at(c.x, c.y), t.pin.d)

    def ends(c):
        points = {id(p): pin(t) for p, t in edges[c.index]}
        ys = [v[1] for v in points.values()]
        source = (0, round(median(ys)), 4)
        return [points.get(id(t), source) for t in c.inputs], [points[id(t)] for t in c.outputs]

    for _ in range(12):
        for c in nodes:
            inp, out = ends(c)
            centers[c.index] = tuple(
                round(
                    (
                        median(v[j] for v in inp + out) * 0.7
                        + sum(v[j] for v in inp + out) * 0.3 / len(inp + out)
                    )
                )
                for j in (0, 1)
            )

    for c in sorted(nodes, key=lambda c: (c.kind != "join", c.index)):
        inp, out = ends(c)
        rx, ry = centers[c.index]
        mid = (int(median(t[0] for t in inp + out)), int(median(t[1] for t in inp + out)))

        def valid(p):
            return 1 < p[0] < w - 5 and 0 <= p[1] < h and p not in b.occ and p not in avoid

        patterns = []
        for d, ins, outs, reserved, body in shapes(c):
            required = list(body) + reserved
            required += [move((x, y), dr, -1) for x, y, dr in ins]
            required += [move((x, y), dr) for x, y, dr in outs]
            patterns.append((d, ins, outs, reserved, body, required))
        if cold:
            from fbg.placement.heating import blocked_belts, heat_clearance

            stubs = heat_stubs - b.occ.keys()
            occupied = b.occ.keys() | stubs
            thermal_price = heat_clearance(b, stubs, w, h, g.p.rules.data["heat_watts"])
            if blocked_belts(stubs, occupied, w):
                raise RoutingError("no heater site near mandatory belt approach", sites=sorted(stubs))
        best = None
        for search in (5, 11, 24, 50):
            seeds = {(rx, ry), mid}
            candidates = {
                (x + dx, y + dy)
                for x, y in seeds
                for dx in range(-search, search + 1)
                for dy in range(-search, search + 1)
                if abs(dx) + abs(dy) <= search
            }
            for x, y in sorted(candidates):
                if not valid((x, y)) or (c.index, x, y) in exclusions:
                    continue
                base = 0.12 * (abs(x - rx) + abs(y - ry))
                for d, ins, outs, reserved, body, required in patterns:
                    if not all(valid((x + i, y + j)) for i, j in required[1:]):
                        continue
                    score = base
                    for source, (i, j, dr) in zip(inp, ins):
                        score += estimate(source, (x + i, y + j, dr))
                    for dest, (i, j, dr) in zip(out, outs):
                        score += estimate((x + i, y + j, dr), dest)
                    if cold and (best is None or score < best[0]):
                        # The unused splitter input can carry heat, unlike its active belt ends.
                        contacts = {(x + i, y + j) for i, j in required[len(body) + len(reserved) :]}
                        tiles = {(x + i, y + j) for i, j in body}
                        check = stubs | contacts
                        if c.kind == "join":
                            check.update(tiles)
                        if blocked_belts(check, occupied | tiles | contacts, w):
                            continue
                        score += thermal_price(tiles, contacts, c.kind == "join")
                    if escape and (best is None or score < best[0]):
                        penalty = clearance(b, w, h, avoid, x, y, ins, outs, required)
                        if penalty is None:
                            continue
                        score += escape * penalty
                    if best is None or score < best[0]:
                        best = score, x, y, d, ins, outs, reserved, body
            if best:
                break
        if not best:
            raise RoutingError(f"cannot place junction {c.index}")
        _, x, y, d, ins, outs, reserved, body = best
        c.board = Board()
        if c.kind == "fork":
            u, v = (max(k) for k in zip(*body))
            props = {}
            if "filter" in c.details:
                # Body[0] is the left output when the other half lies to the right of travel.
                props["output_priority"] = "left" if V[(d + 4) % 16] == body[1] else "right"
                props["filter"] = dict(name=c.details["filter"], quality="normal", comparator="=")
            c.board.add("turbo-splitter", u, v, d, **props)
        else:
            c.board.belt(0, 0, d)
        c.board.reserved.update(reserved)
        for t, p in zip(c.inputs + c.outputs, ins + outs, strict=True):
            t.pin = Pin(*p)
        append(b, c, x, y)
        isolate(c)
        avoid.update(b.reserved)
        done.add(c.index)
