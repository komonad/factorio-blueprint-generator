"""Connect freezable entities to editor heat sources on cold surfaces."""

from __future__ import annotations

from collections import Counter, defaultdict, deque

from fbg.board import V, tiles
from fbg.routing.router import RoutingError

PIPE, SOURCE = "heat-pipe", "heat-interface"
TEMPERATURE = 1000


def neighbors(point):
    x, y = point
    for dx, dy in V.values():
        yield x + dx, y + dy


def reach(entity):
    """Heat consumers accept diagonal contact. Pipe segments need a shared edge."""
    return {(x + dx, y + dy) for x, y in tiles(entity) for dx in (-1, 0, 1) for dy in (-1, 0, 1)}


def components(sites):
    free = set(sites)
    for point in sorted(free):
        if point not in free:
            continue
        zone = {point}
        todo = [point]
        free.remove(point)
        while todo:
            for q in neighbors(todo.pop()):
                if q in free:
                    zone.add(q)
                    free.remove(q)
                    todo.append(q)
        yield zone


def distances(zone, sources):
    """Steps to the nearest source along actual orthogonal pipe connections."""
    distance = dict.fromkeys(sources, 0)
    pending = deque(distance)
    while pending:
        p = pending.popleft()
        for q in neighbors(p):
            if q in zone and q not in distance:
                distance[q] = distance[p] + 1
                pending.append(q)
    return distance


def source_site(zone):
    """Minimize the longest heat path, breaking ties by total pipe distance."""

    def cost(p):
        steps = distances(zone, (p,)).values()
        return max(steps), sum(steps), p

    return min(zone, key=cost)


def demand(entities, watts):
    return {e["entity_number"]: e for e in entities if watts.get(e["name"], 0) > 0}


def check(entities, watts):
    """Independently check each network and its consumers in the serialized design."""
    network = {}
    sources = set()
    for e in entities:
        if e["name"] not in (SOURCE, PIPE):
            continue
        (p,) = tiles(e)
        network[p] = e
        if e["name"] == SOURCE:
            if e.get("temperature") != TEMPERATURE or e.get("mode") != "at-least":
                raise ValueError(f"invalid heat interface at {p}")
            sources.add(p)
    longest = 0
    for zone in components(network):
        if not zone & sources:
            raise ValueError(f"disconnected heat pipe at {min(zone)}")
        longest = max(longest, max(distances(zone, zone & sources).values()))
    consumers = demand(entities, watts)
    for e in consumers.values():
        if reach(e).isdisjoint(network.keys()):
            raise ValueError(f"no heat network at {e['name']} {e['position']}")
    return dict(
        consumers=len(consumers),
        watts=sum(watts[e["name"]] for e in consumers.values()),
        sources=len(sources),
        pipes=len(network) - len(sources),
        longest_path=longest,
    )


def verify_record(surface, expected, measured, seconds):
    """Cross-check the built heat load and the game observation window."""
    if (
        not measured
        or measured.get("planet") != surface
        or measured.get("watts") != expected["watts"]
        or measured.get("freezable", -1) < expected["consumers"]
        or ("longest_path" in measured and measured["longest_path"] != expected.get("longest_path"))
        or measured.get("checked_ticks") != 60 * seconds
        or measured.get("frozen_ticks") != 0
    ):
        raise ValueError(f"invalid heating evidence on {surface}")


def blocked_belts(points, occupied, width):
    """Check each belt approach for at least one free neighboring heater contact."""
    return any(
        all(
            (x + dx, y + dy) in occupied or not 0 < x + dx < width - 1
            for dx in (-1, 0, 1)
            for dy in (-1, 0, 1)
        )
        for x, y in points
    )


def screen(b, watts, forced, width):
    """Reject enclosed consumers before placing towers or routing optional segments."""
    occupied = b.occ.keys() | forced
    stubs = forced - b.occ.keys()
    if watts.get("turbo-transport-belt") and blocked_belts(stubs, occupied, width):
        raise RoutingError("no heater site near mandatory belt approach", sites=sorted(stubs))
    for e in demand(b.entities, watts).values():
        if not any(0 < x < width - 1 and (x, y) not in occupied for x, y in reach(e)):
            raise RoutingError(f"no heater site near {e['name']} {e['position']}", sites=tiles(e))


def conflicts(b, watts):
    """Return options to free at least one heater site per blocked device."""
    left, _, right, _ = b.bounds()
    unavailable = b.tags.get("fixed_tiles", set())
    cuts = []
    for e in demand(b.entities, watts).values():
        sites = {p for p in reach(e) if left < p[0] < right - 1}
        if sites <= b.occ.keys():
            choices = sites - unavailable
            if not choices:
                raise RoutingError(
                    f"no accessible heater site at {e['name']} {e['position']}", sites=tiles(e)
                )
            cuts.append(choices)
    return cuts


def reserve(cuts, blocked):
    """Greedy cover of local conflicts, with failed routing sites excluded."""
    selected = set()
    while cuts:
        options = Counter(p for cut in cuts for p in cut if p not in blocked)
        if not options:
            return None
        q = min(options, key=lambda p: (-options[p], p))
        selected.add(q)
        cuts = [cut for cut in cuts if q not in cut]
    return selected


def _grow(zone, cover, needed, seed):
    """Connect a nearby group of consumers to the tree with a shortest path."""
    tree = {seed}
    unmet = needed - cover[seed]
    while unmet:
        parent = dict.fromkeys(sorted(tree))
        todo = deque((p, 0) for p in parent)
        choice = None
        while todo:
            p, depth = todo.popleft()
            if choice and depth > choice[1] + 2:
                break
            gain = len(cover[p] & unmet)
            if gain:
                score = (depth / gain, depth, p)
                if choice is None or score < choice:
                    choice = score
            for q in neighbors(p):
                if q in zone and q not in parent:
                    parent[q] = p
                    todo.append((q, depth + 1))
        p = choice[2]
        while p not in tree:
            tree.add(p)
            unmet -= cover[p]
            p = parent[p]
    # A later path can make a leaf unnecessary.
    counts = Counter(i for p in tree for i in cover[p] & needed)
    todo = deque(sorted(tree))
    while todo:
        p = todo.popleft()
        if p not in tree or any(counts[i] == 1 for i in cover[p] & needed):
            continue
        adj = tree.intersection(neighbors(p))
        if len(adj) == 1:
            tree.remove(p)
            counts.subtract(cover[p] & needed)
            todo.extend(adj)
    return tree


def _trees(free, cover, consumers):
    groups = [(zone, set().union(*(cover[p] for p in zone))) for zone in components(free)]
    todo = set(consumers)
    chosen = []
    while todo:
        zone, served = max(groups, key=lambda g: (len(g[1] & todo), -len(g[0])))
        if served.isdisjoint(todo):
            raise ValueError("heat network has uncovered consumers")
        chosen.append((zone, served))
        todo -= served
    # Connect mandatory groups first so that shared devices can use either network.
    supplied = set()
    for idx, (zone, serve) in enumerate(reversed(chosen)):
        remaining = set().union(*(g[1] for g in chosen[: len(chosen) - idx - 1]))
        need = serve - remaining - supplied
        if not need:
            continue
        seeds = sorted(zone, key=lambda p: (-len(cover[p] & need), p))
        tree = min((_grow(zone, cover, need, p) for p in seeds[:4]), key=len)
        supplied.update(set().union(*(cover[p] for p in tree)))
        yield tree


def install(b, watts):
    """Cover the smallest feasible height and reserve both exchange columns."""
    left, top, right, bottom = b.bounds()
    cover = defaultdict(set)
    consumers = demand(b.entities, watts)
    for i, e in consumers.items():
        for p in reach(e):
            if left < p[0] < right - 1 and p not in b.occ:
                cover[p].add(i)
    for low, high in ((top, bottom), (top - 1, bottom), (top, bottom + 1), (top - 1, bottom + 1)):
        if set().union(*(s for (_, y), s in cover.items() if low <= y < high)) == consumers.keys():
            break
    else:
        raise ValueError("missing heater clearance")
    free = {(x, y) for x in range(left + 1, right - 1) for y in range(low, high) if (x, y) not in b.occ}
    for tree in _trees(free, cover, consumers):
        center = source_site(tree)
        b.add(SOURCE, *center, temperature=TEMPERATURE, mode="at-least")
        for p in sorted(tree - {center}):
            b.add(PIPE, *p)
    b.tags["heating"] = check(b.entities, watts)
    return b.tags["heating"]


def reroute(build, graph):
    """Turn blocked consumers into local routing constraints. Retry a different
    clearance choice if the current cut prevents the material network closing.
    """
    from copy import deepcopy

    from fbg.routing.surface import open_spans
    from fbg.solver.discharge import alternatives, drop_straight

    todo = [frozenset()]
    seen = set()
    reason = None
    while todo and len(seen) < 24:
        reserved = todo.pop()
        if reserved in seen:
            continue
        seen.add(reserved)
        try:
            b, paths = build(reserved)
            draft = drop_straight(deepcopy(b), graph, set(alternatives(graph)))
            open_spans(draft)
            cuts = conflicts(draft, graph.p.rules.data["heat_watts"])
        except (ValueError, RuntimeError) as error:
            if not reserved:
                raise
            reason = str(error)
            continue
        if not cuts:
            paths["heater_clearance"] = dict(attempts=len(seen), reserved=sorted(reserved))
            return b, paths
        primary = reserve(cuts, reserved)
        if not primary:
            continue
        for site in sorted(primary):
            other = reserve(cuts, reserved | {site})
            if other:
                todo.append(reserved | other)
        todo.append(reserved | primary)
    raise ValueError(f"cannot reserve heater sites: {reason or 'no route through free tiles'}")
