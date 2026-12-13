"""Minimum-pair interleaving of two co-linear belts with contact windows."""

from functools import lru_cache
from itertools import product

from fbg.board import E, W
from fbg.planning.model import RULES

TIERS = ("turbo", "express")
LIMITS = tuple(RULES["belts"][t]["reach"] for t in TIERS)
DORMANT, ENDED = -1, -2
GAP, BELT, IN, OUT = 0, 1, 2, 3


@lru_cache(None)
def transitions(status, limit):
    """Zero expects an exposed tile. Positive values count distance from a buried entrance."""
    if status == ENDED:
        return ((GAP, ENDED),)
    if status == DORMANT:
        return ((GAP, DORMANT), (BELT, 0), (IN, 1))
    if status == 0:
        return ((GAP, ENDED), (BELT, 0), (IN, 1))
    options = []
    if status >= 2:
        options.append((OUT, 0))
    if status < limit:
        options.append((GAP, status + 1))
    return tuple(options)


@lru_cache(None)
def columns(a, b):
    return tuple(
        (i, j, u, v)
        for (i, u), (j, v) in product(transitions(a, LIMITS[0]), transitions(b, LIMITS[1]))
        if not (i and j)
    )


@lru_cache(2048)
def schedule(left, right, windows, initial=(0, 3), through=None):
    """Windows are disjoint closed intervals with minimum turbo and express contacts."""
    starts = {start: (n, m) for start, r, n, m in windows}
    ends = {r for start, r, n, m in windows}
    if any(start > r or n + m > r - start + 1 for start, r, n, m in windows):
        return None
    if not all(left <= start <= r <= right for start, r, _, _ in windows) or any(
        k[1] >= v[0] for k, v in zip(windows, windows[1:])
    ):
        raise ValueError(windows)
    # State holds two automata and the uncovered contacts of the current machine.
    states = {(*initial, 0, 0): (0, 0, b"")}
    for x in range(left, right + 1):
        nxt = {}
        for (a, b, n, m), (ug, tiles, path) in states.items():
            n, m = starts.get(x, (n, m))
            for i, j, u, v in columns(a, b):
                p, q = max(0, n - int(bool(i))), max(0, m - int(bool(j)))
                if (p and u == ENDED) or (q and v == ENDED) or (x in ends and p + q):
                    continue
                if through is not None and (u, v)[through] == ENDED:
                    continue
                key = (u, v, p, q)
                value = (ug + (i == IN) + (j == IN), tiles + bool(i or j), path + bytes([i + 4 * j]))
                if key not in nxt or value < nxt[key]:
                    nxt[key] = value
        states = nxt
        if not states:
            return None
    best = min(
        (
            value
            for (u, v, p, q), value in states.items()
            if u <= 0 and v <= 0 and (through is None or (u, v)[through] == 0)
        ),
        default=None,
    )
    return best[2] if best else None


def materialize(b, left, y, path, initial=(0, 3), directions=(E, E)):
    starts = [left - v if v > 0 else None for v in initial]
    exposed = [set(), set()]
    for x, entry in enumerate(path, left):
        for i, action in enumerate((entry % 4, entry // 4)):
            if action == GAP:
                continue
            exposed[i].add(x)
            if action == IN:
                starts[i] = x
            elif action == OUT:
                a, z = (starts[i], y), (x, y)
                if directions[i] == W:
                    a, z = z, a
                b.tunnel(a, z, TIERS[i])
                starts[i] = None
            else:
                b.belt(x, y, directions[i], TIERS[i])
    if any(v is not None for v in starts):
        raise ValueError("unterminated weave")
    return exposed
