"""Recover fluid assignments through the real surface and underground connections."""

from collections import defaultdict

from fbg.board import FLUID, V, move, opposite, tiles, underground_pairs

END = "pipe-to-ground"


def assignments(entities, anchors):
    """Propagate fluid identities from known pipe tiles through connected fittings."""
    network = {}
    for e in entities:
        name = e["name"]
        if name in ("pipe", FLUID, END) or name.endswith("-valve"):
            network[next(tiles(e))] = (name, e.get("direction", 0))
    edges = defaultdict(set)

    def faces(name, direction):
        if name == END:
            return (direction,)
        if name.endswith("-valve"):
            return (direction, opposite(direction))
        return V

    def connect(p, q):
        edges[p].add(q)
        edges[q].add(p)

    for p, (name, d) in network.items():
        for side in faces(name, d):
            neighbor = move(p, side)
            if neighbor in network and opposite(side) in faces(*network[neighbor]):
                connect(p, neighbor)
    for start, end, _ in underground_pairs(e for e in entities if e["name"] == END):
        connect(start, end)

    mapped = dict(anchors)
    pending = list(mapped)
    while pending:
        p = pending.pop()
        for neighbor in edges[p]:
            if neighbor not in mapped:
                mapped[neighbor] = mapped[p]
                pending.append(neighbor)
            elif mapped[neighbor] != mapped[p]:
                raise ValueError(f"fluid contact at {p}: {mapped[p]} and {mapped[neighbor]}")
    return mapped


def complete(entities, probes):
    anchors = {(x, y): k for x, y, k in probes}
    return assignments(entities, anchors)


def meters(entities, probes):
    """Valves can separate multiple segments. Probe the pipes on each side."""
    network = complete(entities, probes)
    result = []
    for e in entities:
        if e["name"] not in (END, FLUID, "pipe"):
            continue
        x, y = next(tiles(e))
        if (x, y) in network:
            result.append([x, y, network[x, y]])
    return sorted(result)
