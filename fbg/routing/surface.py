"""Keep underground belts only beneath occupied tiles on the finished floor."""

from fbg.board import belt_name, belt_tier, direction, move, segment, tiles
from fbg.routing.peephole import ahead, contacts, fed, ground, sidefeed


def empty_spans(b):
    """Yield straight tunnel pairs with no entity over any intermediate tile."""
    for (x, y, axis, tier), (a, z) in b.jumps.items():
        if (x, y) != a or tier == "pipe":
            continue
        d = direction(a, z)
        inside = tuple(p for p, _ in segment(move(a, d), z)) if move(a, d) != z else ()
        if all(p not in b.occ for p in inside):
            yield a, z, inside


def cap_pickup(b, p, items, wired):
    """End a dead-end pickup in the direction of its hand before opening a crossing."""
    e = b.occ[p]
    active = items.get(p, ())
    if len(active) != 1 or active[0][2] != 1 or p in wired:
        return False
    hand, arm, _ = active[0]
    d = ahead(e)
    if arm["name"] == "long-handed-inserter" or ahead(arm) % 8 == d % 8 or sidefeed(b, p, d):
        return False
    if not ground(e):
        if not e["name"].endswith("underground-belt") or e.get("type") != "output":
            return False
        tier = belt_tier(e["name"])
        src, exit_ = b.jumps[*p, d % 8, tier]
        new = move(p, d, -1)
        if exit_ != p or new in b.occ or new in b.reserved or sidefeed(b, new, d):
            return False
        if new in (src, move(src, d)):
            return False
        for q, _ in segment(src, p):
            b.jumps[*q, d % 8, tier] = (src, new)
        del b.jumps[*p, d % 8, tier]
        b.add(e["name"], *new, d, type="output")
        e["name"] = belt_name(tier, "transport-belt")
        e.pop("type")
    e["direction"] = direction(p, hand)
    return True


def open_spans(b):
    """Resolve crossings on one surface at a time. Reject any unintended lane merge."""
    opened = added = capped = 0
    items = contacts(b)
    wired = {
        p
        for i, k, j, target_port in b.wires
        if k != 5 or target_port != 5
        for idx in (i, j)
        for p in tiles(b.entities[idx - 1])
    }
    while True:
        spans = []
        for a, z, inside in empty_spans(b):
            d = direction(a, z)
            risks = [
                move(p, side, -1)
                for p in inside
                for side in ((d + 4) % 16, (d - 4) % 16)
                if fed(b, p, side)
            ]
            spans.append((len(risks), len(inside), a, z, inside, risks))
        if not spans:
            return dict(opened=opened, ground_added=added, capped_pickups=capped)
        before = opened
        for _, _, a, z, inside, risks in sorted(spans):
            if any(p in b.occ for p in inside):
                continue
            d = direction(a, z)
            if any(sidefeed(b, p, d) for p in (a, z)) or a in wired or z in wired:
                continue
            if not all(cap_pickup(b, p, items, wired) for p in risks):
                continue
            capped += len(risks)
            tier = belt_tier(b.occ[a]["name"])
            if b.jumps.get((*a, d % 8, tier)) != (a, z):
                continue
            for p in (a, z):
                e = b.occ[p]
                e["name"] = belt_name(tier, "transport-belt")
                e.pop("type")
            for p in (a, *inside, z):
                del b.jumps[*p, d % 8, tier]
            for p in inside:
                b.belt(*p, d, tier)
            opened += 1
            added += len(inside)
        if opened == before:
            raise ValueError(f"no unambiguous surface route for {spans[0][2:4]}")
