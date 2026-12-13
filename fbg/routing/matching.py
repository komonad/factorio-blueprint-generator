"""Match exchangeable product lanes to spatially dispersed consumers."""

from collections import defaultdict

from fbg.planning.model import belt_rate
from fbg.routing.junctions import estimate
from fbg.synthesis.cells import hand_candidates


def reset(g):
    """The annealer and each repair start from the same logical port identities."""
    if not hasattr(g, "_baseline"):
        g._baseline = (
            list(g.edges),
            [(t, t.pin, t.rate) for c in g.cells for t in c.inputs + c.outputs],
            [(c, c.board, c.details, c.needs, list(c.inputs), list(c.outputs)) for c in g.cells],
            list(g.external),
        )
    edges, pins, boards, external = g._baseline
    g.edges = list(edges)
    g.external = list(external)
    for t, pin, rate in pins:
        t.pin, t.rate = pin, rate
    g.cells = [row[0] for row in boards]
    for i, row in enumerate(boards):
        c, b, details, needs, inputs, *outputs = row
        c.board, c.details, c.needs, c.inputs = b, details, needs, list(inputs)
        if outputs:
            c.outputs = list(outputs[0])
        c.index = i
        for t in c.inputs + c.outputs:
            t.owner = i


def assign(g):
    from scipy.optimize import linear_sum_assignment

    sinks = defaultdict(list)
    sources = defaultdict(list)
    pads = defaultdict(list)
    for i, (src, dst) in enumerate(g.edges):
        sinks[src.owner].append(dst)
        if g.cells[src.owner].kind in ("join", "fork") or "|" in src.item:
            continue
        sources[src.item, src.rate].append(i)
        if g.cells[src.owner].details.get("branches"):
            arms = hand_candidates("extract", src.rate, 8, g.cfg)[-1]
            pads[src.owner, src.item, arms].append(i)

    def destinations(t):
        c = g.cells[t.owner]
        if c.kind in ("join", "fork"):
            for u in sinks[c.index]:
                yield from destinations(u)
        else:
            yield (*t.pin.at(c.x, c.y), t.pin.d)

    def match(group, pin_only):
        if len(group) < 2:
            return 0
        links = [g.edges[i] for i in group]
        starts = [(*t.pin.at(g.cells[t.owner].x, g.cells[t.owner].y), t.pin.d) for t, z in links]
        targets = [tuple(destinations(z)) for t, z in links]
        costs = [[sum(estimate(a, z) for z in ends) / len(ends) for ends in targets] for a in starts]
        ii, jj = linear_sum_assignment(costs)
        gain = sum(costs[i][i] - costs[i][j] for i, j in zip(ii, jj))
        if gain <= 1e-6:
            return 0
        if pin_only:
            pins = [t.pin for t, z in links]
            for i, j in zip(ii, jj):
                links[j][0].pin = pins[i]
        else:
            for i, j in zip(ii, jj):
                g.edges[group[i]] = (links[i][0], links[j][1])
        return gain

    for _ in range(4):
        gain = sum(match(group, False) for group in sources.values())
        gain += sum(match(group, True) for group in pads.values())
        if not gain:
            break
    g.audit()


def combine_lanes(g, threshold):
    """Move a consumer's two side feeds upstream when their rectilinear paths overlap."""
    from fbg.placement.floorplan import real
    from fbg.synthesis.cells import Pin, Port
    from fbg.synthesis.graph import merge

    groups = defaultdict(list)
    predecessors = defaultdict(list)
    for i, (a, z) in enumerate(g.edges):
        c = g.cells[z.owner]
        predecessors[z.owner].append(a)
        if c.kind == "row" and not z.full and z.rate * 2 <= belt_rate(z.item):
            groups[c.index, z.pin.x, z.pin.y].append(i)

    def origin(t):
        if g.cells[t.owner].kind in ("join", "fork"):
            ps = [origin(v) for v in predecessors[t.owner]]
            if not ps or any(v is None for v in ps):
                return
            return tuple(sum(v[j] for v in ps) / len(ps) for j in (0, 1))
        return real(g, t).at()

    def distance(u, v):
        return sum(abs(a - b) for a, b in zip(u, v))

    inserted = []
    for (cid, x, y), indices in groups.items():
        if len(indices) != 2:
            continue
        i, j = indices
        a, z = g.edges[i]
        b, t = g.edges[j]
        if (z.pin.d - t.pin.d) % 16 != 8:
            continue
        c = g.cells[cid]
        e = c.board.occ[x, y]
        if not e["name"].endswith("transport-belt"):
            continue
        p, q = origin(a), origin(b)
        if not p or not q:
            continue
        r = real(g, z).at()
        saving = (distance(p, r) + distance(q, r) - distance(p, q)) / 2
        if saving < threshold:
            continue
        label = a.item + "|" + b.item
        joint = merge(label, [a.rate, b.rate], side_ports=True)
        joint.inputs[0].item = a.item
        joint.inputs[1].item = b.item
        joint.details = dict(lanes=[a.item, b.item], saving=saving)
        g.add(joint, False)
        inserted.append(joint)
        g.edges[i] = (a, joint.inputs[0])
        g.edges[j] = (b, joint.inputs[1])
        feed = Port(label, a.rate + b.rate, Pin(x, y, e.get("direction", 0)), True, cid)
        c.inputs.remove(t)
        c.inputs[c.inputs.index(z)] = feed
        g.connect(joint.outputs[0], feed)
    g.audit()
    return inserted


def pair_sources(g, capacity, threshold, *, balanced=()):
    """Feed two terminals from one full external belt when their demand and locations allow."""
    from itertools import combinations
    from statistics import median

    from fbg.placement.floorplan import real
    from fbg.synthesis.graph import split

    outputs = defaultdict(list)
    for src, dst in g.edges:
        outputs[src.owner].append(dst)

    def leaves(t):
        if g.cells[t.owner].kind in ("join", "fork"):
            for d in outputs[t.owner]:
                yield from leaves(d)
        else:
            yield real(g, t).at()

    points = []
    for p in g.external:
        coords = list(leaves(p))
        points.append(tuple(median(a) for a in zip(*coords)))
    choices = []
    for i, j in combinations(range(len(g.external)), 2):
        a, b = g.external[i], g.external[j]
        if a.item != b.item or a.rate + b.rate > min(capacity, belt_rate(a.item)):
            continue
        # On nearly saturated banks, combining two partial lanes leaves the
        # full-width draws independent of a shared splitter's priority.
        if a.item in balanced and max(a.rate, b.rate) * 2 > belt_rate(a.item):
            continue
        x, y = points[i]
        u, v = points[j]
        # The near endpoint fixes the horizontal savings. Splitting costs two
        # belt squares plus the additional separation of the demand rows.
        saving = min(x, u) - abs(y - v) * 0.6 - 2
        if a.item in balanced:
            saving += max(0, threshold - saving) + 1
        if saving >= threshold:
            choices.append((i, j, saving))
    if not choices:
        return []
    nodes = []
    taken = set()
    for i, j in match_pairs(len(g.external), choices):
        a, b = g.external[i], g.external[j]
        cell = g.add(split(a.item, [a.rate, b.rate]), False)
        cell.inputs[0].full = True
        cell.details.update(external=a.item)
        nodes.append(cell)
        for terminal, demand in zip(cell.outputs, (a, b), strict=True):
            g.connect(terminal, demand)
        taken.update((i, j))
    g.external = [p for i, p in enumerate(g.external) if i not in taken] + [c.inputs[0] for c in nodes]
    g.audit()
    return nodes


def match_pairs(count, choices):
    """Maximum total gain among vertex-disjoint pairs, using the binary matching polytope."""
    import numpy as np
    from scipy.optimize import Bounds, LinearConstraint, milp
    from scipy.sparse import csc_matrix

    if not choices:
        return []
    rows = [i for pair in choices for i in pair[:2]]
    matrix = csc_matrix(
        (np.ones(len(rows)), (rows, np.arange(len(rows)) // 2)), shape=(count, len(choices))
    )
    solution = milp(
        [-gain for i, j, gain in choices],
        integrality=1,
        bounds=Bounds(0, 1),
        constraints=LinearConstraint(matrix, ub=1),
    )
    if not solution.success:
        raise ValueError("no valid lane matching")
    return [(pair[0], pair[1]) for take, pair in zip(solution.x, choices, strict=True) if take > 0.5]


def trunk_saving(a, z, b, t):
    """Rectilinear saving for two paths sharing one contiguous segment.

    Each branching point slides freely inside the bounding rectangle of its
    terminal pair. The shortest common part joins the two closest sides.
    """

    def distance(p, q):
        return sum(abs(u - v) for u, v in zip(p, q))

    span = sum(max(0, min(u, v) - max(x, y), min(x, y) - max(u, v)) for x, y, u, v in zip(a, b, z, t))
    return distance(a, z) + distance(b, t) - distance(a, b) - distance(z, t) - span


def bundle(g, threshold):
    """Choose a maximum-weight matching between single-lane runs with fixed ends."""
    from itertools import combinations

    from fbg.placement.floorplan import real
    from fbg.synthesis.graph import merge, split

    lanes = {}
    for i, (src, dst) in enumerate(g.edges):
        if src.rate * 2 > belt_rate(src.item) or "|" in src.item:
            continue
        if any(g.cells[t.owner].kind in ("join", "fork") for t in (src, dst)):
            continue
        lanes[i] = real(g, src).at(), real(g, dst).at()
    choices = []
    for i, j in combinations(lanes, 2):
        a, z = g.edges[i]
        b, t = g.edges[j]
        finish = z.owner == t.owner and g.cells[z.owner].kind == "goal"
        if z.owner == t.owner and not finish:
            continue
        if not finish and (g.cells[z.owner].kind == "goal" or g.cells[t.owner].kind == "goal"):
            continue
        saved = trunk_saving(*lanes[i], *lanes[j])
        gain = saved - (0 if finish else 7 if a.item == b.item else 11)
        if gain >= threshold:
            choices.append((i, j, gain, finish))
    if not choices:
        return []
    selected = set(match_pairs(len(g.edges), [(i, j, k) for i, j, k, _ in choices]))
    nodes = []
    for i, j, gain, finish in choices:
        if (i, j) not in selected:
            continue
        a, z = g.edges[i]
        b, t = g.edges[j]
        label = a.item if a.item == b.item else a.item + "|" + b.item
        joint = merge(label, [a.rate, b.rate], side_ports=True)
        joint.inputs[0].item = a.item
        joint.inputs[1].item = b.item
        joint.details = dict(lanes=[a.item, b.item], saving=gain)
        nodes.append(g.add(joint, False))
        g.edges[i] = (a, joint.inputs[0])
        g.edges[j] = (b, joint.inputs[1])
        if finish:
            end = g.cells[z.owner]
            goal = merge(label, [a.rate + b.rate], True)
            end.board, end.inputs = goal.board, goal.inputs
            end.inputs[0].owner = end.index
            joint.details["sink"] = end.index
            g.connect(joint.outputs[0], end.inputs[0])
        else:
            fork = split(label, [a.rate, b.rate])
            fork.outputs[0].item = a.item
            fork.outputs[1].item = b.item
            if a.item != b.item:
                fork.details["filter"] = a.item
            nodes.append(g.add(fork, False))
            g.connect(joint.outputs[0], fork.inputs[0])
            g.connect(fork.outputs[0], z)
            g.connect(fork.outputs[1], t)
    g.audit()
    return nodes
