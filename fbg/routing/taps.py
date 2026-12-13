"""Spatial fan-out alternatives on single-material pickup belts."""

from collections import Counter, defaultdict

from fbg.board import belt_tier, move
from fbg.planning.model import belt_rate
from fbg.routing.junctions import estimate
from fbg.routing.peephole import ahead, contacts, sidefeed
from fbg.synthesis.cells import Pin, Port


def outlet(cell, t, dual=False, *, mixed=False):
    """Follow a dedicated pickup line to its last exposed tile."""
    b = cell.board
    start = t.pin.at()
    if (
        (t.full and not dual)
        or "|" in t.item
        or sum(u.pin.at() == start for u in cell.inputs) != (2 if mixed else 1)
    ):
        return
    if any(u.pin.at() == start for u in cell.outputs):
        return
    p = start
    heading = ahead(b.occ[start]) if mixed else t.pin.d
    touched = False
    hands = contacts(b)
    seen = set()
    lanes = 1 if dual else 2
    capacity = belt_rate(t.item) // lanes
    while p not in seen:
        seen.add(p)
        e = b.occ.get(p)
        if (
            not e
            or sidefeed(b, p, heading)
            or (ahead(e) - heading) % 16 == 8
            or (not dual and ahead(e) != heading)
        ):
            return
        name = e["name"]
        if not name.endswith(("transport-belt", "underground-belt")):
            return
        capacity = min(capacity, belt_rate(t.item, belt_tier(name)) // lanes)
        for _, _, side in hands.get(p, ()):
            if side != 1:
                return
            touched = True
        if e.get("type") == "input":
            p = b.jumps[*p, heading % 8, belt_tier(name)][1]
            continue
        if e.get("type") == "output" and ahead(e) != heading:
            return
        heading = ahead(e)
        dest = move(p, heading)
        if dest not in b.occ:
            if touched and all(u.pin.at() != p for u in cell.outputs):
                return Pin(*p, heading), capacity
            return
        # A second tunnel's exit can sit immediately after the first track.
        # Only its own buried entrance feeds it in the forward direction.
        if b.occ[dest].get("type") == "output":
            return
        p = dest


def cascade(g, b, nodes, width, height, *, sources=False):
    """Replace a fork with a through feed if both demand and geometric costs permit it."""
    from fbg.placement.floorplan import real

    targets = defaultdict(list)
    parent = {}
    for a, z in g.edges:
        targets[a.owner].append(z)
        parent[z.owner] = a
    reserved = Counter(
        (c.x + x, c.y + y) for c in g.cells if c.kind not in ("join", "fork") for x, y in c.board.reserved
    )
    proposals = []
    for fork in nodes:
        if fork.kind != "fork" or len(targets[fork.index]) != 2:
            continue
        left, right = targets[fork.index]
        if (
            left.item != right.item
            or fork.inputs[0].item != left.item
            or left.rate + right.rate != fork.inputs[0].rate
        ):
            continue
        if any(g.cells[z.owner].kind in ("fork", "join", "goal") for z in (left, right)):
            continue
        source = parent.get(fork.index)
        if source and (sources or g.cells[source.owner].kind in ("fork", "join")):
            continue
        for first, second in ((left, right), (right, left)):
            cell = g.cells[first.owner]
            option = outlet(cell, first, sources)
            if not option:
                continue
            tail, max_rate = option
            if first.rate + second.rate > max_rate:
                continue
            end = tail.at(cell.x, cell.y)
            escape = move(end, tail.d)
            if not (0 < escape[0] < width - 1 and 0 <= escape[1] < height) or escape in b.occ:
                continue
            if escape in b.reserved and (
                reserved[escape] != 1 or move(tail.at(), tail.d) not in cell.board.reserved
            ):
                continue
            u, v = real(g, first), real(g, second)
            a = real(g, source) if source else Pin(0, u.y)
            # The rectilinear three-terminal tree is a lower bound before pin turns.
            span = sum(max(vs) - min(vs) for vs in zip(a.at(), u.at(), v.at()))
            serial = estimate((*a.at(), a.d), (*u.at(), u.d)) + estimate((*end, tail.d), (*v.at(), v.d))
            benefit = span + (min(20, 8 + span * 0.12) if sources else 6) - serial
            if benefit > 0:
                proposals.append((benefit, fork, first, second, tail, escape))
    removed = set()
    escapes = set()
    additions = []
    for gain, fork, first, second, tail, escape in sorted(proposals, key=lambda row: -row[0]):
        if fork.index in removed or escape in escapes:
            continue
        cell = g.cells[first.owner]
        removed.add(fork.index)
        escapes.add(escape)
        b.reserved.discard(escape)
        incoming = fork.inputs[0]
        incoming.pin = first.pin
        cell.inputs[next(i for i, t in enumerate(cell.inputs) if t is first)] = incoming
        forward = Port(second.item, second.rate, tail, owner=cell.index)
        cell.outputs.append(forward)
        additions.append((forward, second))
        taps = list(cell.details.get("through", ()))
        taps.append(
            dict(
                item=second.item,
                used=float(first.rate),
                forwarded=float(second.rate),
                inlet=first.pin.at(),
                outlet=tail.at(),
                estimated_saving=gain,
            )
        )
        cell.details = dict(cell.details, through=taps)
    if removed:
        g.edges = [(a, z) for a, z in g.edges if a.owner not in removed] + additions
        g.cells = [c for c in g.cells if c.index not in removed]
        nodes[:] = [c for c in nodes if c.index not in removed]
        ids = {c.index: i for i, c in enumerate(g.cells)}
        for i, c in enumerate(g.cells):
            c.index = i
            if "sink" in c.details:
                c.details = dict(c.details, sink=ids[c.details["sink"]])
            for t in c.inputs + c.outputs:
                t.owner = c.index
        g.audit()
    return len(removed)


def pair_bus(g, item):
    """Two independent ingredients can share both a trunk and a sequence of pickup faces.

    Only pending ports can be joined. Every pickup in the upstream row sees
    the same two ingredients and each remains on its own lane through the tail.
    """
    from itertools import combinations

    from fbg.planning.model import RULES
    from fbg.routing.matching import match_pairs

    if item in g.p.raw:
        return
    pending = {id(t) for ports in g.pending.values() for t in ports}
    by_pair = defaultdict(list)
    for cell in g.cells:
        if cell.kind != "row" or cell.details.get("switch") or cell.board.wires:
            continue
        by_pad = defaultdict(list)
        for t in cell.inputs:
            if id(t) in pending and not t.full and t.item not in g.p.raw:
                by_pad[t.pin.at()].append(t)
        for pos, ports in by_pad.items():
            if len(ports) != 2 or (ports[0].pin.d - ports[1].pin.d) % 16 != 8:
                continue
            ordered = sorted(ports, key=lambda p: p.item)
            keys = tuple(p.item for p in ordered)
            if item not in keys or keys[0] == keys[1]:
                continue
            e = cell.board.occ[pos]
            if not e["name"].endswith("transport-belt") or ahead(e) % 8 == ports[0].pin.d % 8:
                continue
            step = ahead(e)
            tail = outlet(cell, ordered[0], True, mixed=True)
            can_enter = move(pos, step, -1) not in cell.board.occ
            by_pair[keys].append((cell, ordered, step, tail, can_enter))
    for keys, choices in by_pair.items():
        possible = []
        for i, j in combinations(range(len(choices)), 2):
            a, b = choices[i], choices[j]
            if a[0] is b[0]:
                continue
            totals = [p.rate + t.rate for p, t in zip(a[1], b[1], strict=True)]
            for lead, end in ((i, j), (j, i)):
                first, second = choices[lead], choices[end]
                if not first[3] or not second[4]:
                    continue
                tail, limit = first[3]
                if 2 * max(totals) > limit or max(totals) > g.cfg.lane:
                    continue
                at = first[1][0].pin.at()
                tier = belt_tier(first[0].board.occ[at]["name"])
                if max(totals) > RULES["belts"][tier]["speed"] * 60 * 4 * 4:
                    continue
                # An intermediate row still needs two independent lane sources.
                if any(g._row(k, v) is None for k, v in zip(keys, totals, strict=True)):
                    continue
                span = abs(tail.x - at[0]) + abs(tail.y - at[1])
                possible.append((lead, end, 1 + min(span, 40) / 40))
                break
        for i, j in match_pairs(len(choices), possible):
            c, up, _, exit_line, _ = choices[i]
            d, down, heading, _, _ = choices[j]
            label = "|".join(keys)
            qty = sum(p.rate for p in down)
            for origin, other in zip(up, down, strict=True):
                origin.rate += other.rate
                g.pending[other.item] = [t for t in g.pending[other.item] if t is not other]
            tail, limit = exit_line
            c.board.reserved.discard(move(tail.at(), tail.d))
            out = Port(label, qty, tail, True, c.index)
            c.outputs.append(out)
            feed = Port(label, qty, Pin(*down[0].pin.at(), heading), True, d.index)
            d.inputs = [t for t in d.inputs if all(t is not p for p in down)] + [feed]
            c.details.setdefault("pair_bus", []).append(
                dict(
                    items=keys,
                    requested_s=[float(p.rate) for p in up],
                    forwarded_s=[float(p.rate) for p in down],
                    capacity_s=limit,
                )
            )
            g.connect(out, feed)
