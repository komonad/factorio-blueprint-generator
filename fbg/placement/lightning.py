"""Place powered lightning rods with conservative coverage of all entity centers."""

from collections import Counter
from math import floor, hypot

from fbg.placement.poles import Grid

ROD = "lightning-rod"


def center(e):
    return e["position"]["x"], e["position"]["y"]


def check(entities, radius):
    rods = [center(e) for e in entities if e["name"] == ROD]
    if not rods:
        raise ValueError("missing lightning rods")
    farthest = 0
    for e in entities:
        x, y = center(e)
        distance = min(hypot(x - u, y - v) for u, v in rods)
        if distance > radius:
            raise ValueError(f"unprotected {e['name']} at {(x, y)}")
        farthest = max(farthest, distance)
    return dict(rods=len(rods), radius=radius, farthest=farthest)


def _cover(positions, pads, radius):
    from scipy.spatial import cKDTree

    tree = cKDTree(positions)
    choices = {}
    for p in sorted(pads):
        x, y = p[0] + 0.5, p[1] + 0.5
        hits = tree.query_ball_point((x, y), radius)
        if hits:
            depth = max((x - positions[i][0]) ** 2 + (y - positions[i][1]) ** 2 for i in hits)
            choices[p] = (sum(1 << i for i in hits), depth)
    uncovered = (1 << len(positions)) - 1
    result = []
    while uncovered:
        p = min(
            choices,
            key=lambda q: (-(choices[q][0] & uncovered).bit_count(), choices[q][1], q),
            default=None,
        )
        if p is None or not uncovered & choices[p][0]:
            return None
        uncovered &= ~choices[p][0]
        result.append(p)
    # A later rod can make an earlier choice redundant.
    counts = Counter(i for p in result for i in range(len(positions)) if choices[p][0] & (1 << i))
    keep = []
    for p in reversed(result):
        hits = [i for i in range(len(positions)) if choices[p][0] & (1 << i)]
        if all(counts[i] > 1 for i in hits):
            counts.subtract(hits)
        else:
            keep.append(p)
    return sorted(keep)


def install(board, radius):
    """Prefer unused sites inside the current body. Preserve both exchange columns."""
    power = Grid.detect(board.entities)
    left, top, right, bottom = board.bounds()
    pads = set()
    for e in board.entities:
        if e["name"] != power.pole:
            continue
        x, y = map(floor, center(e))
        pads.update(
            (u, v)
            for u in range(max(left + 1, x - power.lo), min(right - 1, x + power.hi))
            for v in range(max(top - 1, y - power.lo), min(bottom + 1, y + power.hi))
            if (u, v) not in board.occ and (u, v) not in board.reserved
        )
    positions = [center(e) for e in board.entities]
    sites = _cover(positions, {p for p in pads if top <= p[1] < bottom}, radius)
    if sites is None:
        sites = _cover(positions, pads, radius)
    if sites is None:
        raise ValueError("insufficient powered sites for lightning rods")
    for site in sites:
        board.add(ROD, *site)
    board.tags["lightning"] = check(board.entities, radius)
    return board.tags["lightning"]
