"""Route heat from cold-startable fuel banks through the same tile grid as material."""

from __future__ import annotations

from collections import Counter, defaultdict, deque
from dataclasses import dataclass, field
from heapq import heappop, heappush, nsmallest
from math import ceil, floor

from fbg.board import LOAD, tiles
from fbg.placement.thermal import (
    FUELS,
    PIPE,
    SOURCE,
    THERMAL,
    check,
    demand,
    distances,
    neighbors,
    pad,
    place_source,
    ports,
    reach,
    setpoint,
)
from fbg.routing import heat_crossings
from fbg.routing.router import RoutingError


def _startup(load, lengths, count):
    """Estimate charging time from thermal mass and distance to the last pipe."""
    longest = max(lengths, default=0)
    # The advancing heat front is steeper than the light-load steady-state
    # profile. Two degrees per tile approximates the observed cold-start drop.
    gradient = max(2, 1 + load / 15_000_000)
    rise = THERMAL["freezing"] - 15
    tower = count * THERMAL["tower_capacity"] * (rise + gradient * longest)
    pipes = THERMAL["pipe_capacity"] * (
        len(lengths) * rise + gradient * (len(lengths) * longest - sum(lengths))
    )
    # Devices join the load as they thaw, approximately halfway through startup.
    return ceil((tower + pipes) / (count * THERMAL["watts"] - load / 2))


def startup_seconds(entities, watts):
    """Estimate when the whole heat network thaws. Material travel adds further delay."""
    towers = [
        (floor(e["position"]["x"]), floor(e["position"]["y"])) for e in entities if e["name"] == SOURCE
    ]
    if not towers:
        return 0
    pipes = {next(tiles(e)) for e in entities if e["name"] == PIPE}
    roots = set().union(*(ports(p) for p in towers))
    path = distances(pipes, roots)
    if len(path) != len(pipes):
        raise ValueError("disconnected heat network during startup estimate")
    load = sum(watts.get(e["name"], 0) for e in entities)
    return _startup(load, path.values(), len(towers))


@dataclass(frozen=True)
class Bank:
    towers: tuple
    fuel: str

    @property
    def hot(self):
        return set().union(*(pad(c) for c, y in self.towers))

    @property
    def occupied(self):
        return self.hot | {(x - 2, y) for (x, _), y in self.towers}

    @property
    def roots(self):
        return set().union(*(ports(c) for c, y in self.towers))


def _banks(b, count, fuel, crossings):
    left, top, right, bottom = b.bounds()
    if right - left < 6:
        raise ValueError("insufficient depth for a heating tower and feeder")
    if count > 2:
        raise ValueError("thermal load exceeds the capacity of a contiguous two-tower bank")
    rows = {
        y
        for (x, y), e in b.occ.items()
        if x == left and e["name"] == LOAD and e.get("filters", [{}])[0].get("name") == fuel
    }
    x = left + 3
    for y in range(top - 2 - 3 * (count - 1), bottom + 2):
        for offset in (1,) if count == 2 else (0, 1, -1):
            taps = [((x, y), y + offset)]
            if count == 2:
                taps.append(((x, y + 3), y + 2))
            inputs = {v for c, v in taps}
            if any((left, v) in b.occ for v in inputs):
                continue
            if rows and max(rows | inputs) - min(rows | inputs) + 1 != len(rows) + count:
                continue
            bank = Bank(tuple(taps), fuel)
            covered = bank.occupied & b.occ.keys()
            if covered <= crossings.keys() and not heat_crossings.conflicts(crossings, covered, set()):
                yield bank
                break


def _candidates(b, count, fuel, crossings):
    left, top, right, bottom = b.bounds()
    grouped = []
    for bank in _banks(b, count, fuel, crossings):
        low = min(top, bank.towers[0][0][1] - 1)
        high = max(bottom, bank.towers[-1][0][1] + 2)
        for a, z in (
            (low, high),
            (min(top - 1, low), high),
            (low, max(bottom + 1, high)),
            (min(top - 1, low), max(bottom + 1, high)),
        ):
            grouped.append((z - a, bank, a, z))
    return sorted(
        set(grouped),
        key=lambda q: (q[0], abs(q[1].towers[0][0][1] - (top + bottom) // 2), q[2], q[1].towers),
    )


def _paths(zone, roots, prices, adjacent):
    """Shortest routes from the tower faces. Moving material dominates pipe length."""
    todo = []
    dist = {}
    parent = {}
    for p in roots & zone:
        dist[p] = prices.get(p, 1)
        heappush(todo, (dist[p], p))
        parent[p] = None
    while todo:
        cost, p = heappop(todo)
        for q in adjacent[p]:
            # All incoming edges have the same cost. The first settled
            # neighbor therefore gives a shortest path to this tile.
            if q in dist or q not in zone:
                continue
            dist[q] = cost + prices.get(q, 1)
            parent[q] = p
            heappush(todo, (dist[q], q))
    return dist, parent


def _tree(zone, bank, prices, adjacent, contacts, cover):
    """Connect the farthest consumers first, sharing trunk contacts when possible."""
    roots = bank.roots
    dist, parent = _paths(zone, roots, prices, adjacent)
    served = {i for p in bank.hot for i in cover.get(p, ())}
    chosen = []
    displaced = set()
    for i, (sites, movable) in enumerate(contacts):
        if i in served:
            continue
        best = None
        for q in sites:
            if q in dist:
                value = (dist[q], -len(cover[q] - served), q)
                if best is None or value < best:
                    best = value
        if best:
            chosen.append((best[0], best[2], i))
        elif movable:
            # An enclosed belt must move even when no path can visit its tile.
            displaced.update(movable)
        else:
            return None
    result = set()
    counts = Counter(served)
    for _, p, i in sorted(chosen, reverse=True):
        if i in served:
            continue
        while p is not None and p not in result:
            result.add(p)
            served.update(cover.get(p, ()))
            p = parent[p]
    counts.update(i for p in result for i in cover.get(p, ()))
    tips = deque(sorted(result, key=lambda q: (-dist[q], q)))
    while tips:
        p = tips.popleft()
        if p not in result or any(counts[i] == 1 for i in cover.get(p, ())):
            continue
        connected = result.intersection(adjacent[p])
        if len(connected) + int(p in roots) <= 1:
            result.remove(p)
            counts.subtract(cover.get(p, ()))
            tips.extend(connected)
    return result, displaced


def _routes(b, watts, *, relax=False, fuel=FUELS[0], explore=0):
    left, top, right, bottom = b.bounds()
    consumers = demand(b.entities, watts)
    count = explore or max(1, ceil(sum(watts[e["name"]] for e in consumers.values()) / THERMAL["watts"]))
    crossings = heat_crossings.options(b)
    movable = b.occ.keys() - b.tags.get("fixed_tiles", set()) if relax else set()
    barrier = max(100, (right - left + bottom - top) * 4)
    prices = dict.fromkeys(movable, barrier)
    prices.update(dict.fromkeys(crossings, 6))
    contacts = []
    cover = defaultdict(set)
    for i, e in enumerate(consumers.values()):
        sites = {p for p in reach(e) if left < p[0] < right - 1 and (p not in b.occ or p in prices)}
        contacts.append((sites, movable.intersection(tiles(e))))
        for p in sites:
            cover[p].add(i)
    adjacent = {}
    limit = None
    floors = {}
    for height, bank, low, high in _candidates(b, count, fuel, crossings if explore else {}):
        if limit is not None and height > limit:
            break
        if (low, high) not in floors:
            floors[low, high] = {
                (x, y)
                for x in range(left + 1, right - 1)
                for y in range(low, high)
                if (x, y) not in b.occ or (x, y) in prices
            }
            for p in floors[low, high] - adjacent.keys():
                adjacent[p] = tuple(neighbors(p))
        free = floors[low, high] - bank.occupied
        for _ in range(4):
            plan = _tree(free, bank, prices, adjacent, contacts, cover)
            if plan is None:
                break
            tree, isolated = plan
            occupied = tree | bank.occupied if explore else tree
            bad = heat_crossings.conflicts(crossings, occupied, movable)
            if explore and bad & bank.occupied:
                break
            if bad - movable:
                free -= bad - movable
                continue
            blocked = (tree & movable - crossings.keys()) | bad | isolated
            score = (
                len(blocked),
                height,
                len(tree) + 8 * len(tree & crossings.keys()),
                len(tree),
            )
            if not blocked and not explore:
                limit = height
            yield score, bank, tree, blocked, crossings
            break


def _route(b, watts, *, relax=False, fuel=FUELS[0]):
    options = _routes(b, watts, relax=relax, fuel=fuel)
    best = min(options, key=lambda route: route[0], default=None)
    if best is None:
        raise ValueError("no connected heat path from the fuel bank")
    return best[1:]


def _compact(b, bank, tree, watts):
    """Prune parallel paths, then try sharing branches with a growing connected cover."""
    from fbg.routing.surface import empty_spans

    left, top, right, bottom = b.bounds()
    hot, roots, occupied = bank.hot, bank.roots, bank.occupied
    low = min(y for _, y in hot | tree)
    high = max(y for _, y in hot | tree) + 1
    zone = {
        (x, y)
        for x in range(left + 1, right - 1)
        for y in range(min(low, top), max(high, bottom))
        if (x, y) not in b.occ and (x, y) not in occupied
    }
    zone = distances(zone, roots).keys()
    adjacent = {p: tuple(q for q in neighbors(p) if q in zone) for p in zone}
    contacts = [reach(e) for e in demand(b.entities, watts).values()]
    # Each tunnel needs a surface obstruction from the bank or a heat pipe.
    contacts.extend(set(inside) for a, z, inside in empty_spans(b) if occupied.isdisjoint(inside))
    cover = defaultdict(set)
    needed = set()
    for i, sites in enumerate(contacts):
        if sites.isdisjoint(hot):
            needed.add(i)
            for p in sites & zone:
                cover[p].add(i)

    def connected_after_cut(layout, cut):
        # Every component created by removing one pipe touches its former
        # neighbors. All tower ports belong to a single virtual vertex.
        ends = layout.intersection(adjacent[cut])
        if not ends:
            return True
        fed = cut in roots
        pending = deque(layout & roots if fed else [ends.pop()])
        visited = {cut}
        while pending and ends:
            p = pending.popleft()
            if p in visited:
                continue
            visited.add(p)
            ends.discard(p)
            if not fed and p in roots:
                fed = True
                pending.extend(roots & layout)
            pending.extend(q for q in adjacent[p] if q in layout and q not in visited)
        return not ends

    def shrink(layout):
        layout = layout.copy()
        paths = distances(layout, roots)
        counts = Counter(i for p in layout for i in cover[p])
        for p in sorted(layout, key=lambda p: (-paths[p], len(cover[p]), p)):
            if any(counts[i] < 2 for i in cover[p]):
                continue
            if connected_after_cut(layout, p):
                layout.remove(p)
                counts.subtract(cover[p])
        return layout

    def grow(extra):
        result = set()
        missing = set(needed)
        while missing:
            parent = dict.fromkeys(sorted(result))
            pending = deque((p, 0) for p in parent)
            for p in sorted(roots & zone - result):
                pending.append((p, 1))
                parent[p] = None
            best = None
            while pending:
                p, depth = pending.popleft()
                if best and depth > best[1] + extra:
                    break
                gain = len(cover[p] & missing)
                if gain:
                    value = (depth / gain, depth, p)
                    if best is None or value < best:
                        best = value
                for q in adjacent[p]:
                    if q not in parent:
                        parent[q] = p
                        pending.append((q, depth + 1))
            if not best:
                raise ValueError("missing heat contact after underground crossing")
            p = best[2]
            while p is not None and p not in result:
                result.add(p)
                missing -= cover[p]
                p = parent[p]
        return result

    def score(points):
        length = max(distances(points, roots).values(), default=0)
        return 2 * len(points) + length, len(points), length

    return min((shrink(t) for t in (tree, grow(0), grow(3))), key=score)


# Rank an extra burner and inlet as a five-minute startup penalty. Doubling
# power saves roughly half the charging time under similar distributions.
_EXTRA_SOURCE_SECONDS = 5 * 60


def _source_choices(b, watts, fuel, count):
    """Rank unpruned trees before spending time on local pipe exchanges."""
    from copy import deepcopy

    seen = set()
    for _, bank, tree, _, crossings in _routes(b, watts, fuel=fuel, explore=count):
        key = bank, frozenset(tree)
        if key in seen:
            continue
        seen.add(key)
        trial = deepcopy(b)
        heat_crossings.apply(trial, crossings, tree | bank.occupied)
        load = sum(watts.get(e["name"], 0) for e in trial.entities)
        if load > count * THERMAL["watts"]:
            continue
        depth = distances(tree, bank.roots)
        score = (_startup(load, depth.values(), count), len(tree), max(depth.values(), default=0))
        yield score, bank, tree, crossings, trial, load


def _startup_plan(b, watts, fuel):
    """Compare bank positions when thermal mass makes a cold start expensive."""
    best = None
    for count in (1, 2):
        if best and best[0][0] <= 2 * _EXTRA_SOURCE_SECONDS:
            break
        candidates = _source_choices(b, watts, fuel, count)
        for _, bank, tree, crossings, trial, load in nsmallest(8, candidates, key=lambda row: row[0]):
            layout = _compact(trial, bank, tree, watts)
            depth = distances(layout, bank.roots)
            startup = _startup(load, depth.values(), count)
            score = (
                startup + (count - 1) * _EXTRA_SOURCE_SECONDS,
                len(layout),
                max(depth.values(), default=0),
            )
            if best is None or score < best[0]:
                best = score, bank, layout, tree | bank.occupied, crossings
    if best is None:
        raise ValueError("no bank with adequate heating capacity")
    return best[1:]


def install(b, watts, *, fuel=FUELS[0]):
    bank, tree, _, crossings = _route(b, watts, fuel=fuel)
    load = sum(watts.get(e["name"], 0) for e in b.entities)
    if (
        len(bank.towers) == 1
        and _startup(load, distances(tree, bank.roots).values(), 1) > 2 * _EXTRA_SOURCE_SECONDS
    ):
        bank, tree, cuts, crossings = _startup_plan(b, watts, fuel)
        heat_crossings.apply(b, crossings, cuts)
    else:
        heat_crossings.apply(b, crossings, tree)
        tree = _compact(b, bank, tree, watts)
    load = sum(watts[e["name"]] for e in demand(b.entities, watts).values())
    target = setpoint(load, max(distances(tree, bank.roots).values(), default=0))
    for center, row in bank.towers:
        place_source(b, center, row, bank.fuel, target)
    for p in sorted(tree):
        b.add(PIPE, *p)
    b.tags["heating"] = check(b.entities, watts, b.wires)
    return b.tags["heating"]


def heat_clearance(b, stubs, width, height, watts):
    """Price junctions that enclose mandatory contacts away from the outside heat network.

    The two reserved interface columns isolate adjacent rows in the packed bit grid.
    A one-tile margin at each horizontal edge is available for the heat trunk.
    """

    def bits(points):
        return sum(1 << ((y + 1) * width + x) for x, y in points)

    def horizontal(mask):
        return mask | mask << 1 | mask >> 1

    def vertical(mask):
        return mask | mask << width | mask >> width

    def grow(mask, free):
        while True:
            updated = (horizontal(mask) | vertical(mask)) & free
            if updated == mask:
                return mask
            mask = updated

    row = (1 << (width - 1)) - 2
    rim = row | row << ((height + 1) * width)
    interior = sum(row << (y * width) for y in range(height + 2))
    walls = (b.occ.keys() - heat_crossings.options(b).keys()) | stubs
    clear = interior & ~bits(walls)
    terminals = {
        next(tiles(e))
        for e in demand(b.entities, watts).values()
        if e["name"].endswith(("belt", "inserter"))
    }
    required = bits(stubs | terminals)

    def penalty(body, contacts, join):
        blocks = bits(body)
        forced = bits(contacts)
        live = grow(rim, clear & ~(blocks | forced))
        covered = vertical(horizontal(live))
        missed = (required | forced | (blocks if join else 0)) & ~covered
        return 50 * missed.bit_count()

    return penalty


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


def fuel_for(plan):
    # An energy import has its own contiguous bank, measured separately from recipe flows.
    occupied = plan.inputs.keys() | plan.providers.keys()
    return next((k for k in FUELS if k not in occupied), FUELS[0])


@dataclass
class Pressure:
    """Surface congestion history, local to one fixed machine placement."""

    compact: bool
    collisions: Counter = field(default_factory=Counter)

    def price_beacons(self, costs, centers, fixed):
        # A beacon beside several fixed terminals can seal their only heat path.
        if self.compact:
            from fbg.placement.beacons import zone

            adjacent = Counter(q for p in fixed for q in neighbors(p))
            for p in centers:
                costs[p] = costs.get(p, 0) + 0.01 * sum(adjacent[q] for q in zone(*p))

    def price(self, costs, w, h):
        # Underground links pay for only their two ends in the material grid.
        surface = 30 if self.compact else 18
        for x in range(1, w - 1):
            for y in range(h):
                p = x, y
                costs[p] = costs.get(p, 0) + surface + 75 * self.collisions[p]


def reroute(build, graph):
    """Turn inaccessible heat paths into clearance requests for the material router."""
    from copy import deepcopy

    from fbg.routing.surface import open_spans
    from fbg.solver.discharge import alternatives, drop_straight

    watts = graph.p.rules.data["heat_watts"]
    fuel = fuel_for(graph.p)
    attempts = 0
    reason = "no route through free tiles"
    history = Pressure(graph.cfg.feed_mode == "compact")
    for pressure, limit in ((history, 12), (None, 5)):
        fixed = set()
        for _ in range(limit):
            attempts += 1
            try:
                b, paths = build(fixed, pressure)
                draft = drop_straight(deepcopy(b), graph, set(alternatives(graph)))
                open_spans(draft)
                _, _, blocked, _ = _route(draft, watts, relax=True, fuel=fuel)
            except (ValueError, RuntimeError) as error:
                reason = str(error)
                break
            if not blocked:
                paths["heater_clearance"] = dict(attempts=attempts, reserved=sorted(fixed))
                return b, paths
            reason = f"{len(blocked)} blocked heat sites near {min(blocked)}"
            if pressure is None:
                fixed.update(blocked)
            else:
                pressure.collisions.update(blocked)
                # Beacons and electricity are placed outside the material router.
                fixed.update(
                    p
                    for p in blocked
                    if not draft.occ[p]["name"].endswith(("belt", "pipe", "pipe-to-ground"))
                )
    raise ValueError(f"cannot reserve heater sites: {reason}")
