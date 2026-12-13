"""Match shared-feed consumption to independently constrained production groups."""

from collections import defaultdict
from copy import deepcopy
from math import floor

from fbg.board import tiles
from fbg.placement.beacons import demands, zone
from fbg.placement.regularity import centers, influence
from fbg.planning.model import installed_rate


def mobilize(b, p, links, power):
    """Enumerate powered retreats that cannot accelerate another machine."""
    x, y = p
    left, top, right, bottom = b.bounds()
    owned = set(zone(x, y))
    poles = [
        tuple(floor(e["position"][k]) for k in ("x", "y")) for e in b.entities if e["name"] == power.pole
    ]
    for u in range(max(left + 2, x - 3), min(right - 2, x + 4)):
        for v in range(max(top + 1, y - 3), min(bottom - 1, y + 4)):
            q = u, v
            if not links.get(q) or not links[q] < links[p]:
                continue
            cells = zone(u, v)
            if any(t in b.reserved or (t not in owned and t in b.occ) for t in cells):
                continue
            if any(power.covers(pole, q) for pole in poles):
                yield q


def trim(b, g, recipe, power, *, exclude=(), limit=12):
    """Reduce a consumer's peak load while keeping every affected group feasible."""
    groups = demands(g, b)
    sites = centers(b)
    links = influence(b)
    owners = defaultdict(set)
    active = set()
    for i, d in enumerate(groups):
        for j, m in enumerate(d.machines):
            uid = m["entity_number"]
            owners[uid].add(i)
            if d.recipe == recipe and not d.coupled and not d.pools and d.cell not in exclude:
                active.add(uid)
    fixed = {n for i, _, j, _ in b.wires for n in (i, j)}
    removed = defaultdict(int)

    def rate(i, lose):
        d = groups[i]
        work = []
        for j, m in enumerate(d.machines):
            k = m["entity_number"]
            count = d.existing(j) - removed[k] - int(k in lose)
            name = d.recipes[j] if d.recipes else d.recipe
            work.append(d.share(j) * float(installed_rate(name, count, m)))
        return d.total(work)

    trials = []
    for p, e in sorted(sites.items()):
        if e["entity_number"] in fixed or not active.intersection(links[p]):
            continue
        for q in [None, *mobilize(b, p, links, power)]:
            lose = links[p] - links[q] if q else links[p]
            if not active.intersection(lose) or not lose <= owners.keys():
                continue
            affected = {i for k in lose for i in owners[k]}
            trials.append((p, q, lose, affected))
    remaining = set(sites)
    pads = set()
    edits = []
    for _ in range(limit):
        options = []
        for p, q, lose, affected in trials:
            if p not in remaining or (q and pads.intersection(zone(*q))):
                continue
            after = {i: rate(i, lose) for i in affected}
            if any(v < groups[i].rate - 1e-8 for i, v in after.items()):
                continue
            gain = sum(rate(i, ()) - after[i] for i in affected if groups[i].recipe == recipe)
            if gain <= 1e-8:
                continue
            adjacent = [after[i] / groups[i].rate for i in affected if groups[i].recipe != recipe]
            score = (-round(gain, 8), bool(q), -min(adjacent, default=10), len(lose), p, q or ())
            options.append((score, p, q, lose, affected))
        if not options:
            break
        _, p, q, lose, affected = min(options)
        remaining.remove(p)
        if q:
            pads.update(zone(*q))
        for k in lose:
            removed[k] += 1
        edits.append(
            dict(
                site=p,
                destination=q,
                cells=sorted({groups[i].cell for i in affected if groups[i].recipe == recipe}),
            )
        )
    return edits


def reprioritize(b, item, *, share=False):
    """Preserve entry priority and feed the heavier exposed branch first."""
    bank = b.tags.get("inlet_networks", {}).get(item)
    if not bank:
        return []
    columns = bank["columns"]
    rates = bank["demand_s"]
    base = bank["first_y"]
    from fbg.board import LOAD

    rows = [
        y
        for (x, y), e in b.occ.items()
        if e["name"] == LOAD and e.get("type") == "output" and e["filters"][0]["name"] == item
    ]
    if not rows:
        return []
    start = min(rows)
    candidates = [
        t
        for t in range(start - len(columns) - 1 + len(rows), start + 1)
        if t >= 0
        and all(
            not u
            or (
                b.occ.get((u, t + i), {}).get("name", "").endswith("splitter")
                and b.occ[u, t + i]["position"]["y"] == t + i + 1
            )
            for i, u in enumerate(columns)
        )
    ]
    if base != start or not candidates:
        return []
    origin = bank.get("origin_y", candidates[0] if len(candidates) == 1 else None)
    if origin not in candidates:
        return []
    ext = (0, *columns, 0)
    changes = []
    for i, x in enumerate(columns):
        if not x:
            continue
        y = origin + i
        e = b.occ[x, y]
        if e.get("filter") or e.get("filters"):
            continue
        live = [j for j in (0, 1) if y + j in rows or 0 < ext[i + 2 * j] < x]
        if len(live) < 2:
            if not share:
                continue
            priority = None
        else:
            # An outlet leading to another splitter must leave enough input
            # for its sibling. Final rows compete by nominal draw.
            direct = [j for j in (0, 1) if ext[i + 2 * j] < x]
            if not direct:
                continue
            best = max(direct, key=lambda j: rates[i + j])
            priority = ("left", "right")[best] if rates[i + best] > 120 else None
        if e.get("output_priority") != priority:
            changes.append(dict(position=(x + 0.5, y + 1), output_priority=priority, item=item))
    return changes


def apply(b, patch):
    trial = deepcopy(b)
    for v in patch.get("priorities", ()):
        pos = tuple(v["position"])
        e = trial.occ[tuple(map(floor, pos))]
        if not e["name"].endswith("splitter") or tuple(e["position"][k] for k in ("x", "y")) != pos:
            raise ValueError("splitter priority target moved")
        if v["output_priority"]:
            e["output_priority"] = v["output_priority"]
        else:
            e.pop("output_priority", None)
    if patch.get("beacons"):
        sites = centers(trial)
        deleted = []
        for change in patch["beacons"]:
            e = sites[tuple(change["site"])]
            if not change["destination"]:
                deleted.append(e)
                continue
            for t in tiles(e):
                del trial.occ[t]
            x, y = change["destination"]
            e["position"] = dict(x=x + 0.5, y=y + 0.5)
            for t in tiles(e):
                if t in trial.occ:
                    raise ValueError("beacon overlaps during load adjustment")
                trial.occ[t] = e
        if deleted:
            trial.remove(deleted)
    if patch.get("inventory"):
        from fbg.solver.inventory import install

        install(trial, patch["inventory"])
    return trial


def repairs(b, g, case, diagnosis, power, limit=6):
    """Generate independent alternatives from the same pre-commissioning board."""
    from fbg.solver.feedback import path, trials
    from fbg.solver.inventory import candidates

    seen = set()

    def plans():
        for root in diagnosis["shortages"]:
            item = root["item"]
            row = root["path"][-1]
            default = reprioritize(b, item, share=False)
            fair = reprioritize(b, item, share=True)
            if root["excess_cells"]:
                changes = trim(b, g, row["recipe"], power)
                if changes:
                    for priorities in (fair, default, []):
                        yield dict(priorities=priorities, beacons=changes)
                    partial = [t for t in changes if row["cell"] not in t["cells"]]
                    if partial and partial != changes:
                        yield dict(priorities=fair, beacons=partial)
            for priorities in (path(b, g, root), fair, default):
                if priorities:
                    yield dict(priorities=priorities)
        for v in trials(b, case):
            yield dict(priorities=[v])
        stock = candidates(b, g, diagnosis)
        if stock:
            yield dict(inventory=stock)

    for patch in plans():
        key = repr(patch)
        if key not in seen:
            yield patch
            seen.add(key)
        if len(seen) >= limit:
            break
