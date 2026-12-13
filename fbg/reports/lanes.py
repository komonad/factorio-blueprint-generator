"""Locate one observation tile on each routed, point-to-point belt."""

from fbg.board import belt_tier, move
from fbg.placement.floorplan import real


def meters(b, g):
    for i, (a, z) in enumerate(g.edges):
        source, goal = real(g, a), real(g, z)
        p = move(source.at(), source.d)
        d = source.d
        seen = set()
        straight = []
        while p != goal.at() and p not in seen:
            seen.add(p)
            e = b.occ.get(p)
            if not e:
                break
            nd = e.get("direction", 0)
            name = e["name"]
            if name.endswith("underground-belt") and e.get("type") == "input":
                key = (*p, nd % 8, belt_tier(name))
                p = b.jumps[key][1]
            elif name.endswith("transport-belt"):
                if d == nd:
                    straight.append((p, name))
            else:
                break
            p = move(p, nd)
            d = nd
        if p == goal.at() and straight:
            pt, name = straight[len(straight) // 2]
            yield dict(edge=i, item=a.item, rate=float(a.rate), tile=pt, belt=name)


def summarize(case):
    probes = case.get("lanes", [])
    valid = [p for p in probes if p["seen"][0] or p["seen"][1]]
    one = [p for p in valid if min(p["seen"]) == 0]
    return dict(
        probes=len(probes),
        idle=len(probes) - len(valid),
        one_lane=len(one),
        both_lanes=len(valid) - len(one),
    )


def surface_usage(case):
    """Classify both visible lanes using the same snapshot schedule on every tile."""
    samples = case["snapshots"]
    rows = case["surface_lanes"]
    count = sum(n for k, n in case["counts"].items() if k.endswith("transport-belt"))
    if samples <= 0 or len(rows) != count or len({(t[0], t[1]) for t in rows}) != count:
        raise ValueError("incomplete surface observations")
    coverage = [0, 0, 0]
    for x, y, left, right, a, b in rows:
        if not (0 <= left <= samples and 0 <= right <= samples and a >= left and b >= right):
            raise ValueError(f"invalid lane counters at {x},{y}")
        coverage[int(left > 0) + int(right > 0)] += 1
    return dict(
        tiles=count,
        snapshots=samples,
        idle=coverage[0],
        one_lane=coverage[1],
        both_lanes=coverage[2],
        occupied_fraction=sum(t[2] + t[3] for t in rows) / (2 * samples * max(1, count)),
    )
