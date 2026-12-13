"""Adapter for the negotiated-congestion grid router."""

import os
import subprocess
from dataclasses import dataclass

from fbg.board import Board, V, move
from fbg.planning.model import MACH
from fbg.runtime import NATIVE, WORK
from fbg.synthesis.cells import Pin, ports


@dataclass
class Link:
    a: Pin
    b: Pin
    item: str
    rate: float


class RoutingError(ValueError):
    def __init__(self, message, *, sites=(), links=(), conflicts=None):
        super().__init__(message)
        self.sites = tuple(sites)
        self.links = tuple(links)
        self.conflicts = conflicts


def executable(name="router"):
    src = NATIVE / (name + ".rs")
    from fbg.runtime import digest

    stem = name + "-" + digest(src)[:12]
    dest = WORK / (stem + ".exe" if os.name == "nt" else stem)
    dest.parent.mkdir(parents=True, exist_ok=True)
    if not dest.exists():
        from tempfile import TemporaryDirectory

        # Publish only a linked executable. Concurrent solves may build the same hash.
        with TemporaryDirectory(dir=WORK) as tmp:
            built = type(dest)(tmp) / dest.name
            subprocess.run(["rustc", "--edition=2021", "-O", str(src), "-o", str(built)], check=True)
            if not dest.exists():
                try:
                    built.rename(dest)
                except FileExistsError:
                    pass
    return dest


def hand_pools(b):
    """Every slot must touch the same machine and the same belt tier as the original hand."""
    for anchors, slots in b.tags.get("hands", ()):
        old = set(anchors)
        first = b.occ[anchors[0]]
        d = first.get("direction", 0)
        machine_side = 1 if b.occ.get(move(anchors[0], d), {}).get("name") in MACH else -1
        machine = b.occ.get(move(anchors[0], d, machine_side))

        def allowed(p):
            if p in b.reserved or (p not in old and p in b.occ):
                return False
            if b.occ.get(move(p, d, machine_side)) is not machine:
                return False
            belt = b.occ.get(move(p, d, -machine_side), {})
            other = b.occ.get(move(anchors[0], d, -machine_side), {})
            return (
                belt.get("name", "").endswith("belt")
                and belt["name"].split("-")[0] == other.get("name", "").split("-")[0]
            )

        free = [p for p in slots if allowed(p)]
        if len(free) > len(old) and old <= set(free):
            yield anchors, free


def pipe_access(b):
    """A connected fluid box can have more than one opening on the machine perimeter."""
    from math import floor

    access = {}

    def allow(p, k):
        if p in b.net and k != b.net[p]:
            raise RoutingError(f"fluid contact at {p}: {k} and {b.net[p]}")
        if p not in b.occ:
            access[p] = k if access.get(p, k) == k else None

    for p, k in b.net.items():
        for d in V:
            allow(move(p, d), k)
    for e in b.entities:
        if e["name"] not in MACH or not e.get("recipe"):
            continue
        x, y = map(floor, (e["position"]["x"], e["position"]["y"]))
        for k, (dx, dy), _ in ports(e["recipe"], e["name"], e.get("direction", 0), all_openings=True):
            allow((x + dx, y + dy), k)
    return access


def flexible(b, pin, turns):
    end = b.occ[pin.at()]
    return bool(turns and end["name"].endswith("transport-belt") and end.get("direction", 0) == pin.d)


def approaches(b, links, width, height, *, turns):
    """Reserve forced steps and enumerate legal predecessor tiles for each remaining inlet."""
    fixed = set()
    choices = []
    for link in links:
        a, z = link.a, link.b
        step = move(a.at(), a.d)
        if step == z.at():
            continue
        fixed.add(step)
        if flexible(b, z, turns):
            choices.append((link, step))
        else:
            fixed.add(move(z.at(), z.d, -1))
    options = []
    movable = {p for anchors, _ in hand_pools(b) for p in anchors}
    for link, step in choices:
        z = link.b
        incoming = []
        for offset in (0, 4, 12):
            point = move(z.at(), (z.d + offset) % 16, -1)
            x, y = point
            if point == step:
                incoming = []
                break
            if (
                0 <= x < width
                and 0 <= y < height
                and (point not in b.occ or point in movable)
                and point not in b.reserved
                and point not in fixed
            ):
                incoming.append(point)
        else:
            if not incoming:
                raise RoutingError(f"no available approach {link}", sites=[z.at()], links=[link])
            if len(incoming) == 1:
                fixed.add(incoming[0])
            else:
                options.append(tuple(incoming))
    return fixed, tuple(options)


def route(
    b: Board,
    width,
    height,
    links,
    fluids,
    *,
    rounds=60,
    compact=True,
    seed=0,
    costs=None,
    turns=False,
    polish=0,
    express=0,
    lock=False,
    branch=False,
    legalize=False,
    pipe_passes=0,
    fixed_hands=False,
    bend_price=0,
    preview=False,
    relax=False,
    early_bend=0,
    archive=0,
):
    cells = width * height

    def index(p):
        x, y = p
        if not (0 <= x < width and 0 <= y < height):
            raise RoutingError(f"{p} outside {width}x{height}")
        return y * width + x

    def point(k):
        return k % width, k // width

    pools = [] if fixed_hands else list(hand_pools(b))
    mobile = {p for anchors, slots in pools for p in anchors}
    blocked = {index(p) for p in (set(b.occ) - mobile) | b.reserved}
    for x, y, axis, tier in b.jumps:
        layer = {"turbo": 1, "pipe": 3, "express": 7}[tier]
        blocked.add((layer + axis // 4) * cells + index((x, y)))
    names = []
    parts = []
    for k, ps in sorted(fluids.items()):
        terminals = sorted(set(ps))
        if len(terminals) < 2:
            raise RoutingError(f"{k} has no connection: {terminals}")
        names.append(k)
        parts.append([1, len(terminals), *map(index, terminals)])
    for link in links:
        a, z = link.a, link.b
        flex = flexible(b, z, turns)
        if move(a.at(), a.d) != z.at():
            for p in (move(a.at(), a.d),) if flex else (move(a.at(), a.d), move(z.at(), z.d, -1)):
                if index(p) in blocked:
                    raise RoutingError(f"blocked port {link} at {p}", sites=[p], links=[link])
        names.append(link)
        parts.append(
            [0, index(a.at()), a.d // 4, index(z.at()), z.d // 4 + 4 * flex + 8 * (link.rate <= express)]
        )
    penalties = [v for pt, k in (costs or {}).items() for v in (index(pt), int(k))]
    data = [
        [width, height, rounds, int(compact), seed],
        [len(blocked), *sorted(blocked)],
        [len(penalties) // 2, *penalties],
        [len(parts)],
        *parts,
    ]
    data.append([len(pools)])
    data.extend([len(a), len(s), *map(index, s)] for a, s in pools)
    wet = {k: i + 1 for i, k in enumerate(sorted(fluids))}
    masks = [
        (index((x, y)), wet.get(k, len(wet) + 1))
        for (x, y), k in pipe_access(b).items()
        if 0 <= x < width and 0 <= y < height
    ]
    data.append([len(masks), *(v for mask in masks for v in mask)])
    data.append(
        [
            polish,
            int(lock),
            int(branch),
            int(legalize),
            pipe_passes,
            bend_price,
            int(preview),
            int(relax),
            early_bend,
            archive,
        ]
    )
    s = "\n".join(" ".join(map(str, line)) for line in data) + "\n"
    try:
        r = subprocess.run([str(executable())], input=s.encode(), capture_output=True, timeout=45)
    except subprocess.TimeoutExpired as exc:
        raise RoutingError("routing time limit") from exc
    if r.returncode:
        raise RoutingError(r.stderr.decode(errors="replace")[-400:])
    lines = r.stdout.decode().splitlines()
    code, steps, rest = lines[0].split(" ", 2)
    if code == "NO":
        target = names[int(steps)]
        if isinstance(target, Link):
            raise RoutingError(
                f"no path {target} round {rest}", links=[target], sites=[target.a.at(), target.b.at()]
            )
        raise RoutingError(f"no path {target} round {rest}", sites=fluids[target])
    if code == "PROBE":
        import json

        used, hot = json.loads(rest)
        return set(map(point, used)), set(map(point, hot))
    if code != "OK":
        import json

        nets, offenders = json.loads(rest)
        bad = [names[i] for i in nets[:4]]
        positions = [(point(p % cells), p // cells) for p in offenders[:4]]
        raise RoutingError(
            f"conflicts {steps} at {positions} {bad}",
            sites=[p for p, layer in positions],
            links=[name for name in bad if isinstance(name, Link)],
            conflicts=int(steps),
        )
    b.tags["_routes"] = (
        width,
        height,
        [(i, parts[i], line) for i, line in enumerate(lines[1:]) if parts[i][0] == 0],
    )
    b.tags["_fluid_routes"] = [(i, parts[i], line) for i, line in enumerate(lines[1:]) if parts[i][0] == 1]
    movable = {pt: b.occ.pop(pt) for pt in mobile}
    summary = []
    for name, line in zip(names, lines[1:], strict=True):
        parts = iter(map(int, line.split()))
        length = 0
        pairs = 0
        for k, start, end in zip(parts, parts, parts, strict=True):
            a, z = point(start), point(end)
            length += 1 + abs(a[0] - z[0]) + abs(a[1] - z[1])
            if k < 4:
                b.belt(*a, k * 4)
            elif k == 8:
                b.pipe(*a, name)
            else:
                b.tunnel(a, z, "express" if k >= 13 else "pipe" if k >= 9 else "turbo")
                pairs += 1
        attributes = {}
        if not isinstance(name, str):
            a, z = name.a.at(), name.b.at()
            lower = max(0, abs(a[0] - z[0]) + abs(a[1] - z[1]) - 1)
            attributes = dict(start=a, end=z, lower_bound=lower, detour=length - lower)
        summary.append(
            dict(
                name=name if isinstance(name, str) else name.item,
                length=length,
                pairs=pairs,
                rate=None if isinstance(name, str) else float(name.rate),
                **attributes,
            )
        )
    moved = 0
    for anchors, slots in pools:
        free = [p for p in slots if p not in b.occ]
        if len(free) < len(anchors):
            raise RoutingError("unresolved hand constraint")
        for a in anchors:
            p = a if a in free else next(p for p in free if p not in anchors)
            free.remove(p)
            e = movable[a]
            e["position"] = dict(x=p[0] + 0.5, y=p[1] + 0.5)
            b.occ[p] = e
            moved += int(p != a)
    totals = dict(
        belt=sum(n["length"] for n in summary if n["rate"] is not None),
        pipe=sum(n["length"] for n in summary if n["rate"] is None),
        detour=sum(n.get("detour", 0) for n in summary),
    )
    return {
        "rounds": int(steps),
        "nets": summary,
        "movable_hands": len(mobile),
        "moved_hands": moved,
        "lengths": totals,
    }
