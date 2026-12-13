"""Route exchange around reserved service footprints on a fixed floor."""

from copy import copy, deepcopy

from fbg.board import move, tiles
from fbg.placement.construction import chain, components, missing, pads, select, sites
from fbg.placement.power import Unserved, electrify
from fbg.routing.rewire import parse
from fbg.routing.router import Link, route
from fbg.synthesis.cells import Pin


def tracks(b, *, fluids=False):
    w, _, records = b.tags["_routes"]
    free = {}
    locked = set()
    for i, spec, line in records:
        _, a, d, z, e = spec
        locked.add(move((a % w, a // w), d * 4))
        if not e & 4:
            locked.add(move((z % w, z // w), (e % 4) * 4, -1))
        for _, p, q in parse(line):
            for k in (p, q):
                free[k % w, k // w] = i
    if fluids:
        for i, _, line in b.tags.get("_fluid_routes", ()):
            for _, p, q in parse(line):
                for k in (p, q):
                    free[k % w, k // w] = i
    return free, locked


def remove_routes(b, removed):
    if any(a in removed or z in removed for a, _, z, _ in b.wires):
        raise ValueError("wired route")
    lost = set()
    for e in b.entities:
        if e["entity_number"] in removed:
            if not e["name"].endswith("belt") and e["name"] not in ("pipe", "pipe-to-ground"):
                raise ValueError("route intersects a fixed entity")
            p = next(tiles(e))
            lost.add(p)
            del b.occ[p]
            b.net.pop(p, None)
    b.jumps = {k: v for k, v in b.jumps.items() if v[0] not in lost}
    b.entities = [e for e in b.entities if e["entity_number"] not in removed]
    remap = {e["entity_number"]: i for i, e in enumerate(b.entities, 1)}
    b.wires = [[remap[a], u, remap[z], v] for a, u, z, v in b.wires]
    for i, e in enumerate(b.entities, 1):
        e["entity_number"] = i


def divert(b, paths, active):
    """Rebuild displaced belt links and fluid trees with their original terminals."""
    w, h, records = b.tags["_routes"]
    trees = b.tags.get("_fluid_routes", [])
    edits = [row for row in records if row[0] in active]
    branches = [row for row in trees if row[0] in active]
    if not edits and not branches:
        return {}
    ids = set()
    links = []
    fluids = {}
    for i, spec, line in branches + edits:
        row = paths["nets"][i]
        if spec[0]:
            fluids[row["name"]] = [(k % w, k // w) for k in spec[2:]]
        else:
            _, a, d, z, e = spec
            links.append(
                Link(Pin(a % w, a // w, d * 4), Pin(z % w, z // w, e % 4 * 4), row["name"], row["rate"])
            )
        for _, p, q in parse(line):
            ids.update(b.occ[k % w, k // w]["entity_number"] for k in (p, q))
    remove_routes(b, ids)
    result = route(
        b,
        w,
        h,
        links,
        fluids,
        rounds=48,
        turns=True,
        lock=True,
        polish=120,
        express=max((link.rate for link, (_, spec, _) in zip(links, edits) if spec[-1] & 8), default=0),
        legalize=True,
        fixed_hands=True,
        archive=16 if branches else 0,
    )
    changes = {}
    # Fluid records and the solver both enumerate trees in material order.
    fresh = b.tags.get("_fluid_routes", []) + b.tags["_routes"][2]
    for (i, _, _), (_, spec, line), row in zip(branches + edits, fresh, result["nets"], strict=True):
        if row["name"] != paths["nets"][i]["name"]:
            raise ValueError("route material changed during exchange")
        changes[i] = (spec, line, row)

    def merge(old):
        return [(i, *changes[i][:2]) if i in changes else (i, s, line) for i, s, line in old]

    b.tags["_routes"] = (w, h, merge(records))
    b.tags["_fluid_routes"] = merge(trees)
    return {i: r[2] for i, r in changes.items()}


def update(paths, changes):
    for i, row in changes.items():
        old = paths["nets"][i]
        paths["lengths"]["pipe" if row["rate"] is None else "belt"] += row["length"] - old["length"]
        paths["lengths"]["detour"] += row.get("detour", 0) - old.get("detour", 0)
        paths["nets"][i] = row


def power_conflicts(b, grid, bounds, chosen, poles):
    """Identify service pads that evict a pole supplying the uncovered load."""
    (x0, y0), (x1, y1) = bounds

    def supplies(idx):
        pos = b.entities[idx - 1]["position"]
        x, y = int(pos["x"]), int(pos["y"])
        return x - grid.lo <= x1 and x + grid.hi > x0 and y - grid.lo <= y1 and y + grid.hi > y0

    return {p for p in chosen if any(supplies(i) for i in poles[p])}


def _exchange(b, paths, grid, chosen, reserved, free, locked):
    """If a port evicts the last usable pole, move a belt to free another power pad."""
    from fbg.placement.power import relief

    view = copy(b)
    view.occ = {p: e for p, e in b.occ.items() if p not in free}
    width, height, _ = b.tags["_routes"]
    pending = [()]
    seen = set()
    failure = None
    while pending and len(seen) < 16:
        guards = pending.pop()
        if guards in seen:
            continue
        seen.add(guards)
        keep = reserved.union(*(grid.pads(p) for p in guards))
        active = {free[p] for p in keep if p in free}
        trial = deepcopy(b)
        try:
            trial.reserved.update(keep)
            changes = divert(trial, paths, active)
            trial.reserved = b.reserved.copy()
            if not grid.aligned:
                trial.wires = [w for w in trial.wires if w[1] != 5]
                trial.remove(
                    [
                        e
                        for e in trial.entities
                        if e["name"] == grid.pole and reserved.intersection(tiles(e))
                    ],
                    support=True,
                )
            for p in chosen:
                trial.add("roboport", *p)
            for p in guards:
                grid.add(trial, p)
            if not grid.aligned:
                electrify(trial, grid=grid)
            return trial, changes, guards
        except Unserved as ex:
            failure = failure or ex
            alternatives = []
            exclude = keep | locked
            for _ in range(12):
                pad = relief(view, trial, width - 1, height, exclude, [], grid, ex.bounds)
                if not pad:
                    break
                alternatives.append(guards + (pad,))
                exclude.add(pad)
            pending.extend(reversed(alternatives))
        except ValueError:
            if not guards:
                raise
    raise failure


def bridges(b, paths, grid):
    """Place construction coverage with negotiated reroutes of obstructing belt links."""
    free, locked = tracks(b)
    sketch = copy(b)
    sketch.occ = {
        q: e for q, e in b.occ.items() if q not in free and (grid.aligned or e["name"] != grid.pole)
    }
    sketch.reserved = b.reserved | locked
    points = list(sites(sketch, grid, grid.aligned))

    def covers(group):
        return not missing(b.bounds(), [points[j] for j in group])

    points = [points[i] for group in components(points) if covers(group) for i in group]
    if not points:
        raise ValueError("fixed terminals prevent connected construction coverage")
    blocks = {p: set(pads(p)) for p in points}
    lines = {p: {free[t] for t in cell if t in free} for p, cell in blocks.items()}
    poles = {
        p: {b.occ[t]["entity_number"] for t in cell if t in b.occ and b.occ[t]["name"] == grid.pole}
        for p, cell in blocks.items()
    }
    prices = {
        p: 1 + 0.052 * len(poles[p]) + 0.14 * len(lines[p]) + 0.013 * len(blocks[p] & free.keys())
        for p in points
    }
    failure = None
    for _ in range(15):
        costs = [prices[p] for p in points]
        chosen = chain(b.bounds(), points, costs)
        if not chosen:
            chosen = select(b.bounds(), points, cost=costs)
        reserved = set().union(*(blocks[p] for p in chosen))
        active = set().union(*(lines[p] for p in chosen))
        remove = set().union(*(poles[p] for p in chosen))
        try:
            trial, changes, guards = _exchange(b, paths, grid, chosen, reserved, free, locked)
        except ValueError as ex:
            failure = ex
            if isinstance(ex, Unserved):
                displaced = power_conflicts(b, grid, ex.bounds, chosen, poles)
                if displaced:
                    for p in displaced:
                        prices[p] += 10
                    continue
            nearest = getattr(ex, "links", ())
            failed = {i for i in active if any(paths["nets"][i].get("start") == v.a.at() for v in nearest)}
            for p in chosen:
                if failed:
                    prices[p] += 10 * bool(lines[p] & failed)
                else:
                    prices[p] += 0.35 if lines[p] or poles[p] else 0.05
            continue
        update(paths, changes)
        paths["pad_exchange"] = dict(belts=len(changes), poles=len(remove), replacement_sites=guards)
        paths["roboports"] = chosen
        return trial
    raise ValueError(f"construction routing failed: {failure}")


def reclaim(b, paths, groups, anchors, margin, prices, grid, settings, stations=()):
    """Exchange routed tracks for beacon sites until all production groups fit.

    Keep terminal directions, fluid networks and the rest of the placement fixed.
    A candidate is committed only after the displaced links route successfully.
    """
    from fbg.placement.beacons import avoid_parallel, candidates, capacities, headroom, solve, zone
    from fbg.placement.power import required

    w, h, _ = b.tags["_routes"]
    free, locked = tracks(b, fluids=True)
    if not free:
        return
    occupied = candidates(groups, b, (0, 0, w, h), ())
    failing = {i for i, r in enumerate(capacities(groups, occupied, anchors)) if r["ratio"] < 0.99999}
    if not failing:
        return
    sketch = copy(b)
    sketch.occ = {p: e for p, e in b.occ.items() if p not in free or p in locked}
    possible = candidates(groups, sketch, (0, 0, w, h), ())
    if any(r["ratio"] < 0.99999 for r in headroom(groups, possible)):
        return
    affected = {p for p, inc in possible.items() if any(i in failing for i, _ in inc)}
    region = {q for x, y in affected for q in ((x + i, y + j) for i in range(-5, 6) for j in range(-5, 6))}
    possible = {p: inc for p, inc in possible.items() if p in region or p in occupied}
    displaced = {p: {free[t] for t in zone(*p) if t in free} for p in possible if p not in occupied}
    if not displaced:
        return
    costs = {
        p: prices.get(p, 0) + 8 * len(displaced.get(p, ())) + 0.5 * (p not in anchors) for p in possible
    }
    guards = {}
    tries = []
    for step in range(6):
        options = dict(
            service=True,
            costs=costs,
            seconds=settings.post_seconds,
            nodes=settings.nodes,
            grid=grid,
            power=tuple(guards),
        )
        try:
            if settings.single:
                targets, proof = avoid_parallel(groups, possible, b, margin, **options)
            else:
                targets, proof = solve(groups, possible, margin, **options)
        except ValueError:
            return
        loads = capacities(groups, possible, targets, margin)
        if any(r["ratio"] < 0.99999 for r in loads):
            return
        sites = [p for p in targets if p in displaced]
        active = set().union(*(displaced[p] for p in sites))
        trial = deepcopy(b)
        pads = {q for p in targets for q in zone(*p)}
        for p in proof.get("station_sites", ()):
            pads.update(grid.pads(p))
        reserved = trial.reserved
        trial.reserved = reserved | pads
        try:
            changes = divert(trial, paths, active)
            trial.reserved = reserved
            if not stations:
                # Station guards refer to the original order of candidate beacon variables.
                extra = list(required(trial, w, h, possible, targets, grid=grid))
                if extra:
                    if any(row not in guards for row in extra):
                        guards.update(dict.fromkeys(extra))
                        continue
                    return
        except ValueError as error:
            failed = {
                i
                for i in active
                if any(paths["nets"][i].get("start") == v.a.at() for v in getattr(error, "links", ()))
            }
            if not sites:
                return
            tries.append(dict(sites=sites, links=sorted(active), failed=sorted(failed)))
            for p in sites:
                if not failed or displaced[p] & failed:
                    costs[p] += 800
            continue
        update(paths, changes)
        proof["exchanges"] = dict(sites=sites, rerouted=sorted(active), attempts=tries)
        return trial, targets, proof, loads
