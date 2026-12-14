"""Couple placement, tower-site prices, directed routing and integer tower selection."""

from __future__ import annotations

from dataclasses import dataclass

from fbg.board import move
from fbg.placement.beacons import candidates, capacities, demands, preferences, solve, zone
from fbg.placement.floorplan import Floor, place
from fbg.placement.poles import DEFAULT
from fbg.placement.power import electrify
from fbg.routing.router import RoutingError, approaches, route


@dataclass(frozen=True)
class Allocation:
    margin: float = 0.085
    price: int = 320
    pre_seconds: float = 3
    post_seconds: float = 3
    repairs: int = 1
    single: bool = False
    share: float = 0
    turns: bool = False
    polish: int = 0
    express: float = 0
    simplify: int = 3
    lock: bool = False
    branch: bool = False
    lattice: float = 0
    legalize: bool = False
    regular: bool = False
    shorten: int = 0
    nodes: int = 0
    pipe_passes: int = 0
    thin: float = 0
    relocate: int = 0
    reserve_power: int = 0
    belt_price: int = 0
    bend_price: int = 0
    extra_pairs: int = 0
    negotiate: bool = False
    service: bool = False
    previews: int = 0
    axis_price: float = 0
    early_bend: int = 0
    archive: int = 0
    guard_capacity: bool = False
    joint_power: bool = False
    exchanges: int = 0


def check_extent(b):
    from collections import defaultdict

    nets = defaultdict(list)
    for p, k in b.net.items():
        nets[k].append(p)
    for k, pts in nets.items():
        for axis in zip(*pts):
            if max(axis) - min(axis) + 1 > 320:
                raise RoutingError(f"pipeline exceeds 320 tiles: {k}")


def pivot(g, error, blocked, banks, starts, outlets=None):
    """Cut one junction anchor or increase the price of moving an inlet bank through a conflict."""
    if not error.sites:
        return None

    def distance(point):
        return min(abs(x - point[0]) + abs(y - point[1]) for x, y in error.sites)

    outlets = outlets or {}
    nearby = [(distance(p), item) for p, item in outlets.items() if distance(p) <= 3]
    if nearby or (min(p[0] for p in error.sites) <= 2 and starts):
        _, y = min(error.sites)
        exposed = {v.item for v in error.links if v.a.at() in outlets}
        item = (
            min(nearby, key=lambda t: (t[1] not in exposed, t))[1]
            if nearby
            else min(exposed or starts, key=lambda k: abs(starts[k] - y))
        )
        key = item, starts[item]
        banks[key] = banks.get(key, 0) + 100
        return dict(bank=item, old_y=key[1])
    ends = {p.at() for link in error.links for p in (link.a, link.b)}
    options = []
    for c in g.cells:
        if c.kind not in ("fork", "join"):
            continue
        pins = {p.pin.at(c.x, c.y) for p in c.inputs + c.outputs}
        d = min(map(distance, pins))
        if d > 10 and not pins & ends:
            continue
        score = d - 4 * int(bool(pins & ends))
        options.append((score, c.index, c.x, c.y))
    if not options:
        return None
    _, node, x, y = min(options)
    for dx in (-1, 0, 1):
        for dy in (-1, 0, 1):
            blocked.add((node, x + dx, y + dy))
    return dict(node=node, old_position=[x, y])


def allocate(g, f=Floor(), strategy=Allocation(), *, power=DEFAULT, construction=False):
    def build(clearance, heat=None):
        return _attempt(g, f, strategy, power, construction, clearance, heat)

    if g.p.surface in g.p.rules.data["heating"]:
        from fbg.placement.heating import reroute

        return reroute(build, g)
    return build(None)


def _attempt(g, f, strategy, power, construction, clearance, heat=None):
    if heat is not None:
        from dataclasses import replace

        # Physical post-routing edits must respect the heat corridors in this pass.
        strategy = replace(strategy, polish=0, simplify=0, belt_price=0, pipe_passes=0)
    cuts = set()
    banks = {}
    changes = []
    starts = {}
    outlets = {}
    for step in range(strategy.relocate + 1):
        try:
            b, paths = _allocate(
                g, f, strategy, cuts, banks, starts, outlets, power, construction, clearance, heat
            )
            if changes:
                paths["relocations"] = changes
            return b, paths
        except RoutingError as error:
            if step >= strategy.relocate or not f.pivot:
                raise
            change = pivot(g, error, cuts, banks, starts, outlets)
            if change is None:
                raise
            changes.append(dict(change, sites=error.sites, reason=str(error).split(" ", 1)[0]))
    raise ValueError("invalid relocation limit")


def _allocate(g, f, strategy, cuts, banks, starts, outlets, power, construction, clearance, heat):
    """Only the final, physically placeable towers count toward a candidate's capacity."""

    def floor():
        result = place(g, f, exclusions=cuts, banks=banks, power=power)
        if clearance is not None:
            board, width, height, nets, _ = result
            board.reserved.update(clearance)
            fixed, _ = approaches(board, nets, width, height, turns=strategy.turns)
            board.tags["fixed_tiles"] = board.reserved.union(board.occ, fixed)
        return result

    b, w, h, links, fluids = floor()
    starts.update(b.tags["bank_positions"])
    outlets.clear()
    outlets.update((v.a.at(), v.item) for v in links[len(g.edges) :])
    req = demands(g, b) if g.cfg.shared else []
    doors = ()
    if strategy.joint_power:
        constraints, doors = approaches(b, links, w, h, turns=strategy.turns)
    else:
        constraints = {p for e in links for p in (move(e.a.at(), e.a.d), move(e.b.at(), e.b.d, -1))}
    from fbg.placement.grid import grid, install

    stations = b.tags.get("grid", [])
    if not stations and power.aligned and not strategy.lattice:
        stations = grid(b, w, h, constraints, [], power=power)
        install(b, stations, power)
        if strategy.joint_power:
            constraints, doors = approaches(b, links, w, h, turns=strategy.turns)
    initial = candidates(req, b, (0, 0, w, h), constraints)
    margin = strategy.margin
    if not 0 <= strategy.share < 1:
        raise ValueError("shared beacon discount must be in [0,1)")
    cost = preferences(req, initial, strategy.share)
    if heat is not None:
        heat.price_beacons(cost, initial, b.tags["fixed_tiles"])
    planned, _ = solve(
        req,
        initial,
        margin,
        seconds=strategy.pre_seconds,
        costs=cost,
        service=strategy.service,
        nodes=strategy.nodes,
        approaches=doors,
    )
    protected = []
    if strategy.reserve_power and not (strategy.lattice or strategy.regular or power.aligned):
        if strategy.joint_power:
            from fbg.placement.power import required

            reserved = b.reserved
            scarce = set()
            if strategy.guard_capacity:
                from fbg.placement.beacons import mandatory_tiles

                scarce = mandatory_tiles(req, initial, planned)
            b.reserved = reserved | constraints | scarce
            try:
                guards = tuple(required(b, w, h, initial, planned, strategy.reserve_power, power))
            finally:
                b.reserved = reserved
            if guards:
                planned, proof = solve(
                    req,
                    initial,
                    margin,
                    seconds=strategy.pre_seconds,
                    costs=cost,
                    service=strategy.service,
                    nodes=strategy.nodes,
                    power=guards,
                    grid=power,
                    approaches=doors,
                )
                protected = proof["station_sites"]
        else:
            from fbg.placement.power import protect

            protected = protect(b, w, h, constraints, planned, strategy.reserve_power, power)
        for p in protected:
            power.add(b, p)
        overlap = any(t in b.occ for p in planned for t in zone(*p))
        if protected:
            if strategy.joint_power:
                constraints, doors = approaches(b, links, w, h, turns=strategy.turns)
            initial = candidates(req, b, (0, 0, w, h), constraints)
        if overlap or (not strategy.joint_power and (strategy.previews or strategy.guard_capacity)):
            planned, _ = solve(
                req,
                initial,
                margin,
                seconds=strategy.pre_seconds,
                costs=cost,
                service=strategy.service,
                nodes=strategy.nodes,
                approaches=doors,
            )
    if not stations and (strategy.lattice or strategy.regular or power.aligned):
        stations = grid(
            b,
            w,
            h,
            constraints,
            planned,
            scale=strategy.lattice,
            regular=strategy.regular or power.aligned,
            power=power,
        )
        install(b, stations, power)
        if strategy.joint_power:
            constraints, doors = approaches(b, links, w, h, turns=strategy.turns)
        if strategy.joint_power or any(t in b.occ for p in planned for t in zone(*p)):
            initial = candidates(req, b, (0, 0, w, h), constraints)
            planned, _ = solve(
                req,
                initial,
                margin,
                seconds=strategy.pre_seconds,
                costs=cost,
                service=strategy.service,
                nodes=strategy.nodes,
                approaches=doors,
            )
    if strategy.joint_power:
        from fbg.placement.beacons import headroom

        for group, cap in zip(req, headroom(req, initial), strict=True):
            if cap["ratio"] < 0.99999:
                sites = [(int(e["position"]["x"]), int(e["position"]["y"])) for e in group.machines]
                raise RoutingError(f"coverage bound {group.recipe} {cap['ratio']:.4f}", sites=sites)
    from fbg.placement.beacons import vulnerable

    critical = vulnerable(req, initial, planned, 0) if strategy.negotiate else set()
    preview_log = []
    if strategy.previews:
        planned, critical, preview_log = negotiate(
            b, w, h, links, fluids, g, f, req, initial, cost, planned, strategy, doors
        )
    mandatory = set()
    if strategy.guard_capacity:
        from fbg.placement.beacons import mandatory_tiles

        mandatory = mandatory_tiles(req, initial, planned)
    weak_groups = set()
    penalties = {}
    chosen = None
    best = None
    for iteration in range(strategy.repairs + 1):
        if iteration:
            try:
                b, w, h, links, fluids = floor()
                for p in protected:
                    power.add(b, p)
                if stations and "grid" not in b.tags:
                    install(b, stations, power)
            except ValueError:
                break
        costs = {
            t: round(strategy.price * (1 - min(0, cost.get(p, 0))) * (2.5 if p in critical else 1))
            + penalties.get(p, 0)
            for p in planned
            for t in zone(*p)
        }
        if heat is not None:
            heat.price(costs, w, h)
        if strategy.negotiate and not stations:
            from copy import copy

            before_route = copy(b)
            before_route.occ = b.occ.copy()
            before_route.reserved = b.reserved.copy()
        keep = mandatory.copy()
        if weak_groups and strategy.guard_capacity:
            for p in critical:
                if any(i in weak_groups for i, j in initial[p]):
                    keep.update(zone(*p))
        reserved = b.reserved
        b.reserved = reserved | keep
        try:
            paths = route(
                b,
                w,
                h,
                links,
                fluids,
                rounds=f.rounds,
                compact=g.cfg.compact,
                seed=f.seed + iteration,
                costs=costs,
                turns=strategy.turns,
                polish=strategy.polish,
                express=strategy.express,
                lock=strategy.lock,
                branch=strategy.branch,
                legalize=strategy.legalize,
                pipe_passes=strategy.pipe_passes,
                bend_price=strategy.bend_price,
                relax=bool(strategy.previews),
                early_bend=strategy.early_bend,
                archive=strategy.archive,
            )
            paths["protected_tiles"] = dict(mandatory=len(mandatory), repair=len(keep - mandatory))
            check_extent(b)
        except RoutingError:
            if best is not None:
                break
            raise
        finally:
            b.reserved = reserved
        allowed = candidates(req, b, (0, 0, w, h), ())
        options = dict(
            seconds=strategy.post_seconds,
            costs=cost,
            service=strategy.service,
            nodes=strategy.nodes,
            grid=power,
        )
        from fbg.placement.power import Unserved, relief, required

        guards = {}
        retry = False
        for _ in range(6):
            options["power"] = tuple(guards)
            if strategy.single:
                from fbg.placement.beacons import avoid_parallel

                anchors, proof = avoid_parallel(req, allowed, b, margin, **options)
            else:
                anchors, proof = solve(req, allowed, margin, **options)
            if stations:
                break
            before = len(guards)
            try:
                guards.update(dict.fromkeys(required(b, w, h, allowed, anchors, grid=power)))
            except Unserved as error:
                if best is not None and not best[0]:
                    anchors = None
                    break
                if strategy.negotiate and iteration < strategy.repairs:
                    extra = relief(before_route, b, w, h, constraints, planned, power, error.bounds)
                    if extra:
                        protected.append(extra)
                        retry = True
                        break
                raise
            if len(guards) == before:
                break
        else:
            raise ValueError("substation coverage did not converge")
        if retry:
            continue
        if anchors is None:
            break
        loads = capacities(req, allowed, anchors, margin)
        lost = [p for p in planned if p not in allowed]
        bad = {i for i, x in enumerate(loads) if x["ratio"] < 1 + margin * 0.5}
        worst = min((v["ratio"] for v in loads), default=1 + margin)
        score = (worst < 0.99999, len(bad), -min(worst, 1 + margin), len(anchors), len(b.entities))
        paths["allocation"] = dict(
            attempt=iteration,
            count=len(anchors),
            planned=len(planned),
            occupied=len(lost),
            groups=loads,
            minimum=worst,
            **proof,
        )
        if best is None or score < best:
            best = score
            chosen = b, paths, anchors
        if not bad or not lost or (strategy.negotiate and worst >= 1.00001):
            break
        weak_groups.update(i for i, x in enumerate(loads) if x["ratio"] < 0.99999)
        # Raise local prices only at sites lost from under-supplied groups.
        for p in lost:
            if any(i in bad for i, j in initial[p]):
                penalties[p] = penalties.get(p, 0) + strategy.price * 2
        if not penalties:
            break
        if strategy.service and iteration < strategy.repairs:
            # Reprice candidate squares against the actual detours and junction
            # positions. Keep scarce sites when an alternative costs more to route.
            price = {}
            for site in initial:
                pads = zone(*site)
                resistance = sum(3 if pt in b.net else 1 for pt in pads if pt in b.occ)
                price[site] = cost.get(site, 0) + 0.35 * resistance + 0.9 * (site in lost)
            proposal, _ = solve(
                req,
                initial,
                margin,
                seconds=strategy.pre_seconds,
                costs=price,
                service=True,
                nodes=strategy.nodes,
                approaches=doors,
            )
            if min((v["ratio"] for v in capacities(req, initial, proposal)), default=1.0) >= 0.99999:
                planned = proposal
                critical = vulnerable(req, initial, planned, 0)
    if chosen is None:
        raise RoutingError("no measurable allocation after routing repairs")
    b, paths, anchors = chosen
    allocation = paths["allocation"]
    if strategy.negotiate and allocation["minimum"] < 0.99999:
        from fbg.routing.clearance import reclaim

        # The best complete routing can predate an infeasible, more restrictive pass.
        solution = reclaim(b, paths, req, anchors, margin, cost, power, strategy, stations)
        if solution:
            b, anchors, proof, loads = solution
            allocation.update(
                count=len(anchors), groups=loads, minimum=min(v["ratio"] for v in loads), **proof
            )
    if preview_log:
        paths["previews"] = preview_log
    if b.tags.get("residual"):
        paths["residual"] = b.tags["residual"]
    if "inlet_networks" in b.tags:
        paths["inlet_networks"] = b.tags["inlet_networks"]
    if paths["allocation"]["minimum"] < 0.99999:
        worst = min(paths["allocation"]["groups"], key=lambda group: group["ratio"])
        c = g.cells[worst["cell"]]
        points = [
            (c.x + int(e["position"]["x"] // 1), c.y + int(e["position"]["y"] // 1))
            for recipe, rate, ms in c.needs
            if recipe == worst["recipe"]
            for e in ms
        ]
        raise RoutingError(f"tower coverage {worst['recipe']} {worst['ratio']:.3f}", sites=points)
    for p in anchors:
        b.beacon(*p)
    for p in paths["allocation"].get("station_sites", ()):
        power.add(b, p)
    if stations:
        from fbg.placement.grid import finish

        finish(b, w, h, stations, power)
        paths["power_grid"] = stations
    else:
        electrify(b, grid=power)
    paths["power"] = power.summary()
    if strategy.belt_price:
        from fbg.routing.rewire import optimize

        paths["rerouted"] = optimize(
            b,
            paths,
            strategy.belt_price,
            allowance=strategy.extra_pairs,
            bend_price=strategy.bend_price,
            exchanges=strategy.exchanges,
        )
    from fbg.routing.peephole import simplify

    if construction:
        from copy import deepcopy

        from fbg.placement.construction import install as cover

        before = b
        b = deepcopy(before)
    if strategy.simplify:
        paths["simplification"] = simplify(b, g, strategy.simplify)
    if construction:
        try:
            paths["roboports"] = cover(b, power)
        except ValueError:
            from fbg.routing.clearance import bridges

            b = bridges(before, paths, power)
            if strategy.simplify:
                paths["simplification"] = simplify(b, g, strategy.simplify)
        from fbg.placement.construction import service_ports

        paths["roboports"] = service_ports(b, power)
    if strategy.shorten:
        from fbg.routing.peephole import shorten_outputs, trim_straight_outputs

        saved = 0 if f.compact_sinks else shorten_outputs(b, g, strategy.shorten)
        paths["output_columns_saved"] = saved + trim_straight_outputs(b, g)
    if strategy.thin:
        from fbg.routing.peephole import thin_rows

        paths["removed_workers"] = thin_rows(b, g, strategy.thin, paths["allocation"])
    if power.aligned:
        from fbg.placement.alignment import layout
        from fbg.placement.grid import verify

        xx, yy = verify(b, power)
        paths["alignment"] = dict(columns=xx, rows=yy, after=layout(b, power))
    return b, paths


def negotiate(b, w, h, links, fluids, g, f, groups, initial, prices, planned, strategy, doors=()):
    """Negotiate scarce beacon sites against coarse routes before detailed legalization."""
    from fbg.placement.beacons import vulnerable

    taxed = {}
    rounds = []
    best = None
    chosen = planned
    margin = strategy.margin
    for attempt in range(strategy.previews + 1):
        vital = vulnerable(groups, initial, planned, 0)
        fees = {
            t: round(strategy.price * (1 - min(0, prices.get(p, 0))) * (1.3 if p in vital else 0.45))
            for p in planned
            for t in zone(*p)
        }
        occupied, hot = route(
            b,
            w,
            h,
            links,
            fluids,
            rounds=7,
            compact=g.cfg.compact,
            seed=f.seed,
            costs=fees,
            turns=strategy.turns,
            express=strategy.express,
            lock=strategy.lock,
            branch=strategy.branch,
            legalize=True,
            preview=True,
            early_bend=strategy.early_bend,
        )
        missing = {p for p in planned if not occupied.isdisjoint(zone(*p))}
        rates = capacities(groups, initial, planned)
        weak = min((v["ratio"] for v in rates), default=1.0)
        rounds.append(
            dict(lost=len(missing), critical=len(vital & missing), conflicts=len(hot), capacity=weak)
        )
        value = (
            max(1 - weak, 0) * 550 + len(vital & missing) * 3 + len(missing) + len(hot) * 0.06,
            len(planned),
        )
        if best is None or value < best:
            best = value
            chosen = planned
        if attempt == strategy.previews or (not missing and weak >= 0.99999 and len(hot) < 10):
            break
        for p in initial:
            pts = zone(*p)
            hit = sum(t in occupied for t in pts)
            jam = sum(t in hot for t in pts)
            if hit or jam:
                taxed[p] = taxed.get(p, 0) + hit * 0.5 + jam + 3 * (p in missing)
        adjusted = {p: prices.get(p, 0) + taxed.get(p, 0) for p in initial}
        planned, _ = solve(
            groups,
            initial,
            margin,
            seconds=strategy.pre_seconds,
            costs=adjusted,
            service=True,
            nodes=strategy.nodes,
            approaches=doors,
        )
    return chosen, vulnerable(groups, initial, chosen, 0), rounds
