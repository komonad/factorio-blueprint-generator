"""Local edits to routed belts with fixed machine faces and fixed merge sites."""

from collections import defaultdict

from fbg.board import belt_tier, move, segment, tiles
from fbg.planning.model import MACH, RULES


def ground(e):
    return e is not None and e["name"].endswith("transport-belt")


def conveyor(e):
    return e is not None and e["name"].endswith(("belt", "splitter", "loader"))


def ahead(e):
    return e.get("direction", 0)


def contacts(b):
    active = defaultdict(list)
    for e in b.entities:
        if not e["name"].endswith("inserter"):
            continue
        p = next(tiles(e))
        distance = 2 if e["name"] == "long-handed-inserter" else 1
        for sign in (-1, 1):
            active[move(p, ahead(e), distance * sign)].append((p, e, sign))
    return active


def fed(b, p, d):
    """Can an item arrive at p in direction d?"""
    e = b.occ.get(move(p, d, -1))
    return conveyor(e) and ahead(e) == d and e.get("type") != "input"


def sidefeed(b, p, d):
    return fed(b, p, (d + 4) % 16) or fed(b, p, (d - 4) % 16)


def shift(b, p, active, dest, skip):
    """Move a pickup or discharge along one uninterrupted face of its machine."""
    if len(active[p]) != 1 or not ground(b.occ.get(dest)) or dest in skip:
        return False
    e = b.occ[p]
    d = ahead(e)
    other = b.occ[dest]
    if d != ahead(other) or e["name"] != other["name"] or sidefeed(b, dest, d):
        return False
    hand, arm, sign = active[p][0]
    if hand in skip or "control_behavior" in arm or arm["name"] == "long-handed-inserter":
        return False
    # The live side of an input extends upstream, the live side of an output downstream.
    if move(p, d, -sign) != dest or ahead(arm) % 8 == d % 8:
        return False
    new = move(hand, d, -sign)
    if new in b.occ or new in skip or new in b.reserved:
        return False
    machine = b.occ.get(move(hand, ahead(arm), -sign))
    if not machine or machine["name"] not in MACH or b.occ.get(move(new, ahead(arm), -sign)) is not machine:
        return False
    if active.get(dest):
        return False
    from fbg.placement.poles import POLES

    if not any(
        e["name"] in POLES
        and all(
            abs(e["position"][axis] - (v + 0.5)) < POLES[e["name"]][e.get("quality", "normal")]["supply"]
            for axis, v in zip(("x", "y"), new)
        )
        for e in b.entities
    ):
        return False
    del b.occ[hand]
    b.occ[new] = arm
    arm["position"] = dict(x=new[0] + 0.5, y=new[1] + 0.5)
    active[dest] = [(new, arm, sign)]
    active.pop(p)
    return True


def trim(b, skip, move_hands, removed):
    active = contacts(b)
    shifts = set()
    count = 0
    todo = [p for p, e in b.occ.items() if ground(e)]
    while todo:
        p = todo.pop()
        if p in skip or not ground(b.occ.get(p)):
            continue
        e = b.occ[p]
        d = ahead(e)
        q, a = move(p, d), move(p, d, -1)
        if sidefeed(b, p, d):
            continue
        ends = not conveyor(b.occ.get(q))
        starts = not fed(b, p, d)
        if not ends and not starts:
            continue
        if active.get(p):
            arm = active[p][0][1]
            if not move_hands or not shift(b, p, active, a if ends else q, skip):
                continue
            shifts.add(arm["entity_number"])
        del b.occ[p]
        removed.add(e["entity_number"])
        count += 1
        todo.extend([q, a])
    return count, len(shifts)


def straight_runs(b, skip, *, include_ground=False):
    """A run has one tier and direction, with all turning and merging mouths fixed."""
    parts = {}
    follows = set()
    for p, e in b.occ.items():
        if not (ground(e) or e["name"].endswith("underground-belt") and e["type"] == "input"):
            continue
        tier = belt_tier(e["name"])
        d = ahead(e)
        if tier not in RULES["belts"]:
            continue
        if ground(e) and (*p, d % 8, tier) in b.jumps:
            continue
        end = p if ground(e) else b.jumps[*p, d % 8, tier][1]
        if any(pt in skip or sidefeed(b, pt, d) for pt in {p, end}):
            continue
        parts[p] = (end, tier, d)
    for p, (end, tier, d) in parts.items():
        q = move(end, d)
        if q in parts and parts[q][1:] == (tier, d):
            follows.add(q)
    for start in sorted(parts.keys() - follows):
        end, tier, d = parts[start]
        run = [(start, end)]
        while (q := move(end, d)) in follows:
            end = parts[q][0]
            run.append((q, end))
        if include_ground or any(v != u for v, u in run):
            yield tier, d, run


def best_path(free, reach, required=(), pair_price=None):
    """A required contact may sit on either end of a tunnel but never under it."""
    n = len(free)
    fixed = set(required)
    cost = n + 1 if pair_price is None else pair_price

    def score(v):
        return (v[0] * cost + v[1], v[0], v[1], v[2])

    dp = {n: (0, 0, ())}
    for i in range(n - 1, -1, -1):
        if not free[i]:
            continue
        best = None
        for length in (0, *range(2, min(reach, n - i - 1) + 1)):
            j = i + length
            if length and j - 1 in fixed:
                break
            if not free[j] or j + 1 not in dp:
                continue
            pairs, tiles, path = dp[j + 1]
            value = (pairs + int(bool(length)), tiles + (2 if length else 1), ((i, j),) + path)
            if best is None or score(value) < score(best):
                best = value
        if best is not None:
            dp[i] = best
    return dp.get(0)


def repack(b, skip, removed, *, pickup=()):
    moved = pairs = saved = 0
    for tier, d, run in list(straight_runs(b, skip)):
        first, last = run[0][0], run[-1][1]
        pts = [p for p, _ in segment(first, move(last, d))]
        occupied = {p for step in run for p in step}
        free = [
            p in occupied
            or (p not in b.occ and p not in b.reserved and p not in skip and not sidefeed(b, p, d))
            for p in pts
        ]
        required = [i for i, p in enumerate(pts) if p in occupied and p in pickup]
        plan = best_path(free, RULES["belts"][tier]["reach"], required)
        if not plan:
            continue
        total, n, path = plan
        old = sum(a != z for a, z in run)
        if total >= old and n >= len(occupied):
            continue
        # Long clear tunnels can still be cheaper and place fewer entities than backfilling.
        if n - len(occupied) > 6 * (old - total):
            continue
        moved += 1
        pairs += old - total
        saved += len(occupied) - n
        for p in occupied:
            removed.add(b.occ.pop(p)["entity_number"])
        for p in pts:
            b.jumps.pop((*p, d % 8, tier), None)
        for i, j in path:
            if i == j:
                b.belt(*pts[i], d, tier)
            else:
                b.tunnel(pts[i], pts[j], tier)
    return dict(repacked=moved, pairs_saved=pairs, entities_saved_on_runs=saved)


def close_endpoints(b, g):
    """Terminate isolated pickup pads at their hand to prevent accidental side-loading."""
    from fbg.board import direction

    picks = contacts(b)
    capped = 0
    for c in g.cells:
        for t in c.inputs:
            local = t.pin.at()
            if any(u.pin.at() == local for u in c.outputs):
                continue
            p = t.pin.at(c.x, c.y)
            e = b.occ.get(p)
            if not ground(e) or move(local, ahead(e)) in c.board.occ:
                continue
            if not conveyor(b.occ.get(move(p, ahead(e)))):
                continue
            for hand, arm, sign in picks.get(p, ()):
                if sign == 1 and arm["name"] != "long-handed-inserter":
                    e["direction"] = direction(p, hand)
                    capped += 1
                    break
    return capped


def _outlet_obstacles(b):
    wired = {i for a, _, z, _ in b.wires for i in (a, z)}
    return set(contacts(b)) | {
        p for p, e in b.occ.items() if "control_behavior" in e or e["entity_number"] in wired
    }


def _slide(board, n):
    ends = list(board.sinks.items())
    board.remove([board.occ[x - d, y] for (x, y), _ in ends for d in range(1, n + 1)])
    board.sinks.clear()
    for (x, y), k in ends:
        e = board.occ.pop((x, y))
        e["position"] = dict(x=x - n + 0.5, y=y + 0.5)
        board.occ[x - n, y] = e
        board.sinks[x - n, y] = k


def trim_straight_outputs(b, g):
    """Consume the unused right margin shared by every single-input outlet."""
    from fbg.board import BELT, Board, E
    from fbg.synthesis.cells import Pin

    goals = [c for c in g.cells if c.kind == "goal"]
    if not goals or any(len(c.inputs) != 1 or c.inputs[0].pin.d != E for c in goals):
        return 0
    right = b.bounds()[2] - 1
    exits = {(x + c.x, y + c.y): c for c in goals for x, y in c.board.sinks}
    if exits.keys() != b.sinks.keys() or any(x != right for x, _ in exits):
        return 0
    rows = {y for _, y in exits}
    edge = max((x + 1 for x, y in b.occ if y not in rows), default=1)
    if edge >= right:
        return 0
    blocked = _outlet_obstacles(b)
    for _, y in exits:
        # Keep a straight tile immediately upstream of each loader. Its pulse
        # measurements must not depend on which side of a junction was active.
        x = right - 1
        while x >= edge - 1:
            belt = b.occ.get((x, y), {})
            if belt.get("name") != BELT or ahead(belt) != E or (x, y) in blocked or sidefeed(b, (x, y), E):
                break
            x -= 1
        edge = max(edge, x + 2)
        if edge >= right:
            return 0
    _slide(b, right - edge)
    for (_, y), c in exits.items():
        c.x, c.y = edge - 1, y
        c.inputs[0].pin = Pin(0, 0, E)
        c.board = Board()
        c.board.belt(0, 0)
        c.board.sink(1, 0, b.sinks[edge, y])
    return right - edge


def shorten_outputs(b, g, maximum=2):
    """Slide a bank of sinks along its final straight runs without moving a junction."""
    from copy import deepcopy

    from fbg.board import BELT, E

    if not b.sinks:
        return 0
    goals = [c for c in g.cells if c.kind == "goal"]
    if any(c.details.get("settle") for c in goals):
        maximum = min(maximum, 1)

    blocked = _outlet_obstacles(b)

    def shiftable(points, steps):
        x = max(p[0] for p in points)
        if x != b.bounds()[2] - 1 or any(u != x for u, y in points):
            return False
        if any(u >= x - steps and (x, y) not in points for u, y in b.occ):
            return False
        for u, y in points:
            for k in range(1, steps + 2):
                e = b.occ.get((u - k, y), {})
                if e.get("name") != BELT or ahead(e) != E or (u - k, y) in blocked:
                    return False
        return True

    for n in range(min(maximum, 2), 0, -1):
        if not shiftable(b.sinks, n):
            continue
        if not all(shiftable_local(c, n) for c in goals):
            continue
        _slide(b, n)
        for c in goals:
            c.board = deepcopy(c.board)
            _slide(c.board, n)
        return n
    return 0


def shiftable_local(c, n):
    from fbg.board import BELT

    return all(
        c.board.occ.get((x - d, y), {}).get("name") == BELT
        for x, y in c.board.sinks
        for d in range(1, n + 1)
    )


def simplify(b, g, level=3):
    before = b.metrics()
    capped = close_endpoints(b, g)
    removed = set()
    skip = {p for c in g.cells for p in [(c.x + t.pin.x, c.y + t.pin.y) for t in c.inputs + c.outputs]}
    for c in g.cells:
        buffers = list(c.details.get("buffers", ()))
        if "buffer" in c.details:
            buffers.append(c.details["buffer"])
        for x, y in buffers:
            skip.update((c.x + x + dx, c.y + y + dy) for dx in range(-3, 4) for dy in range(-2, 3))
    for p in b.sinks:
        skip.add(move(p, 4, -1))
    for a, _, z, _ in b.wires:
        for number in (a, z):
            skip.update(tiles(b.entities[number - 1]))
    n, m = trim(b, skip, level >= 2, removed)
    result = dict(trimmed=n, hands_moved=m, capped=capped)
    if level >= 3:
        hands = contacts(b)
        locked = {p for p, arms in hands.items() if level < 4 or any(sign != 1 for _, _, sign in arms)}
        result.update(repack(b, skip | locked, removed, pickup=hands))
    b.entities = [e for e in b.entities if e["entity_number"] not in removed]
    remap = {e["entity_number"]: i for i, e in enumerate(b.entities, 1)}
    b.wires = [[remap[a], u, remap[z], v] for a, u, z, v in b.wires]
    for i, e in enumerate(b.entities, 1):
        e["entity_number"] = i
    after = b.metrics()
    if (before["arms"], before["machines"]) != (after["arms"], after["machines"]):
        raise ValueError("machine population changed")
    result.update(entities_saved=before["entities"] - after["entities"])
    return result


def thin_rows(b, g, margin, allocation):
    """Remove surplus independent workers only when their entire load can be reassigned."""
    from fbg.placement.beacons import demands
    from fbg.planning.model import REC, installed_rate
    from fbg.synthesis.cells import hand_candidates

    by_cell = {d.cell: d for d in demands(g, b) if len(d.machines) > 1}
    active = contacts(b)
    changes = []
    for c in g.cells:
        if (
            c.kind != "row"
            or c.index not in by_cell
            or len(c.needs) != 1
            or c.details.get("chain")
            or c.details.get("buffer")
            or c.details.get("switch")
        ):
            continue
        d = by_cell[c.index]
        recipe, target, machines = c.needs[0]
        rates = [float(installed_rate(recipe, n, e)) for n, e in zip(d.fixed, d.machines)]
        capacity = sum(rates)
        removed = set()
        for j in sorted(range(len(machines)), key=lambda j: rates[j]):
            if capacity - rates[j] < d.rate * (1 + margin):
                break
            arms = [hand for p in tiles(d.machines[j]) for _, hand, _ in active.get(p, ())]
            if not arms or any(hand.get("control_behavior") for hand in arms):
                continue
            remaining = len(machines) - len(removed) - 1
            # The remaining workers need enough transfer slots at their increased duty.
            tracks = c.details.get("tracks", [])
            if any(
                hand_candidates(
                    "feed",
                    target * sum(REC[recipe]["inputs"][k] for k in t) / len(machines),
                    8,
                    g.cfg,
                    mixed=len(t) > 1,
                )[2]
                < hand_candidates(
                    "feed",
                    target * sum(REC[recipe]["inputs"][k] for k in t) / remaining,
                    8,
                    g.cfg,
                    mixed=len(t) > 1,
                )[2]
                for t in tracks
            ):
                break
            if (
                c.outputs
                and hand_candidates("extract", c.outputs[0].rate / len(machines), 8, g.cfg)[2]
                < (hand_candidates("extract", c.outputs[0].rate / remaining, 8, g.cfg)[2])
            ):
                break
            removed.add(j)
            capacity -= rates[j]
            b.remove([d.machines[j], *arms], production=True)
            changes.append(
                dict(cell=c.index, recipe=recipe, position=d.machines[j]["position"], arms=len(arms))
            )
        if removed:
            workers = [e for j, e in enumerate(machines) if j not in removed]
            c.needs = [(recipe, target, workers)]
            c.details = c.details | dict(
                count=len(workers),
                centers=[e["position"]["x"] for e in workers],
                capacity=capacity * float(g.p.output(recipe, c.details["item"])),
            )
            entry = next(t for t in allocation["groups"] if t["cell"] == c.index)
            entry.update(
                beacons=[n for j, n in enumerate(d.fixed) if j not in removed],
                slack=capacity - entry["capacity"] + entry["slack"],
                capacity=capacity,
                ratio=capacity / d.rate,
            )
    if changes:
        allocation["minimum"] = min(t["ratio"] for t in allocation["groups"])
    return changes
