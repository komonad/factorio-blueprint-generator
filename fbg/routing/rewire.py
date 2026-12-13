"""Reoptimize routed conveyor inventory with the physical factory held fixed."""

import subprocess

from fbg.routing.router import RoutingError, executable


def parse(line):
    values = iter(map(int, line.split()))
    return list(zip(values, values, values, strict=True))


def optimize(b, paths, tax, passes=3, allowance=0, bend_price=0, exchanges=0):
    width, height, records = b.tags["_routes"]
    size = width * height

    def index(pt):
        return pt[1] * width + pt[0]

    def point(k):
        return k % width, k // width

    def occupied(line):
        for _, a, z in parse(line):
            yield point(a)
            if a != z:
                yield point(z)

    movable = {p for _, _, line in records for p in occupied(line)}
    blocked = {
        index(p) for p in (set(b.occ) - movable) | b.reserved if 0 <= p[0] < width and 0 <= p[1] < height
    }
    for (x, y, axis, tier), (start, end) in b.jumps.items():
        if tier == "pipe" or start in movable:
            continue
        layer = {"turbo": 1, "express": 7}[tier]
        blocked.add((layer + axis // 4) * size + index((x, y)))
    data = [[width, height, 0, 0, 0], [len(blocked), *sorted(blocked)], [0], [len(records)]]
    data.extend(spec for _, spec, _ in records)
    data.extend([[0, 0, 0, 0, 0, 0, 0], [tax, passes, allowance]])
    data.extend([len(line.split()) // 3, *line.split()] for _, _, line in records)
    data.append([bend_price, exchanges])
    payload = "\n".join(" ".join(map(str, row)) for row in data) + "\n"
    out = subprocess.run([str(executable())], input=payload.encode(), capture_output=True, timeout=60)
    lines = out.stdout.decode().splitlines()
    if out.returncode or len(lines) != len(records):
        raise RoutingError("illegal path exchange: " + out.stderr.decode(errors="replace")[-350:])
    edits = []
    victims = []
    for (i, spec, line), new in zip(records, lines, strict=True):
        if line.split() == new.split():
            continue
        for p in occupied(line):
            ent = b.occ[p]
            if not ent["name"].endswith("belt"):
                raise ValueError("non-belt surface in path exchange")
            victims.append(ent)
        edits.append((i, new))
    before = b.metrics()
    removed = {e["entity_number"] for e in victims}
    if any(a in removed or z in removed for a, _, z, _ in b.wires):
        raise ValueError("wired belt in path exchange")
    from fbg.board import tiles

    lost = set()
    for ent in victims:
        p = next(tiles(ent))
        lost.add(p)
        del b.occ[p]
    b.jumps = {k: v for k, v in b.jumps.items() if k[-1] == "pipe" or v[0] not in lost}
    b.entities = [e for e in b.entities if e["entity_number"] not in removed]
    remap = {e["entity_number"]: i for i, e in enumerate(b.entities, 1)}
    b.wires = [[remap[a], i, remap[z], j] for a, i, z, j in b.wires]
    for i, e in enumerate(b.entities, 1):
        e["entity_number"] = i
    for i, new in edits:
        length = pairs = 0
        for k, a, z in parse(new):
            p, q = point(a), point(z)
            length += 1 + abs(p[0] - q[0]) + abs(p[1] - q[1])
            if k < 4:
                b.belt(*p, k * 4)
            else:
                b.tunnel(p, q, "express" if k >= 13 else "turbo")
                pairs += 1
        row = paths["nets"][i]
        paths["lengths"]["belt"] += length - row["length"]
        paths["lengths"]["detour"] += length - row["length"]
        row.update(pairs=pairs, length=length, detour=length - row["lower_bound"])
    b.tags["_routes"] = (
        width,
        height,
        [(i, spec, new) for (i, spec, line), new in zip(records, lines, strict=True)],
    )
    after = b.metrics()
    return dict(replaced=len(edits), saved=before["entities"] - after["entities"])
