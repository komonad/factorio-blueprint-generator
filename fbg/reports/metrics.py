"""Comparable physical bills, normalized input flows and inventory deltas."""

from __future__ import annotations

from collections import Counter

from fbg.board import FLUID, LOAD, POWER, is_outlet, move, tiles
from fbg.placement.poles import POLES
from fbg.planning.model import MACH, REC
from fbg.planning.optimizer import RAW_WEIGHTS

# A configurable purchasing index. It is independent of the ore required for operating the line.
UNIT_PRICE = {
    "turbo-transport-belt": 1.0,
    "turbo-underground-belt": 5,
    "turbo-splitter": 12,
    "express-transport-belt": 0.65,
    "express-underground-belt": 3.4,
    "express-splitter": 8,
    "roboport": 25,
    "pipe": 0.08,
    "heat-pipe": 3,
    "lightning-rod": 3,
    "heat-interface": 15,
    "pipe-to-ground": 0.65,
    "overflow-valve": 1.2,
    "substation": 15,
    "small-electric-pole": 0.5,
    "medium-electric-pole": 2,
    "big-electric-pole": 5,
    "assembling-machine-1": 4,
    "assembling-machine-2": 10,
    "assembling-machine-3": 22,
    "centrifuge": 30,
    "electric-furnace": 7,
    "foundry": 52,
    "electromagnetic-plant": 52,
    "cryogenic-plant": 68,
    "chemical-plant": 10,
    "biochamber": 24,
    "crusher": 15,
    "recycler": 17,
    "captive-biter-spawner": 64,
    "oil-refinery": 28,
    "beacon": 28,
    "speed-module-3": 33,
    "productivity-module-3": 38,
    "stack-inserter": 9,
    "bulk-inserter": 4,
    "fast-inserter": 2,
    "inserter": 1,
    "long-handed-inserter": 1.5,
    "steel-chest": 1.8,
    "decider-combinator": 1.5,
    "arithmetic-combinator": 1.5,
    "storage-tank": 1,
    "constant-combinator": 1,
    "infinity-chest": 0,
    "infinity-pipe": 0,
    LOAD: 0,
    FLUID: 0,
    POWER: 0,
}
QUALITY_PRICE = {"normal": 1, "uncommon": 2, "rare": 4, "epic": 8, "legendary": 15}


def price(item, overrides=None):
    name, quality = item.split("@")
    table = overrides or {}
    return table.get(item, table.get(name, UNIT_PRICE.get(name, 1)) * QUALITY_PRICE[quality])


def construction_cost(bill, prices=None):
    """Use the same item and quality multipliers for a layout and a reference inventory."""
    totals = Counter()
    for key, amount in bill.items():
        name = key.split("@")[0]
        if name in (LOAD, FLUID, POWER, "infinity-chest", "infinity-pipe"):
            group = "interfaces"
        elif "-module-" in name:
            group = "modules"
        elif name in MACH or name == "beacon":
            group = "production"
        elif name.endswith("inserter"):
            group = "arms"
        else:
            group = "infrastructure"
        totals[group] += price(key, prices) * amount
    return dict(
        cost_index=round(sum(totals.values()), 4),
        cost_breakdown={k: round(v, 4) for k, v in totals.items()},
    )


def input_index(inputs, weights=None):
    prices = RAW_WEIGHTS | (weights or {})
    return float(sum(prices.get(k, 1) * v for k, v in inputs.items()))


def adjacent_runs(points):
    """Two touching horizontal pairs on parallel lines within five rows."""
    return [
        ((x, y), (x + 3, y), (x + dx, y + dy), (x + dx + 3, y + dy))
        for x, y in sorted(points)
        if (x + 3, y) in points
        for dy in (3, 4, 5)
        for dx in (-1, 0, 1)
        if (x + dx, y + dy) in points and (x + dx + 3, y + dy) in points
    ]


def transport_length(b):
    """Center-line length in tiles, counting both tunnel mouths and splitter halves."""
    belt = pipe = 0
    for e in b.entities:
        name = e["name"]
        if name.endswith("belt"):
            belt += 1
        elif name.endswith("splitter"):
            belt += 2
        elif name in ("pipe", "pipe-to-ground", "overflow-valve"):
            pipe += 1
    for (x, y, _, tier), (a, z) in b.jumps.items():
        if (x, y) in (a, z):
            continue
        if tier == "pipe":
            pipe += 1
        else:
            belt += 1
    return belt, pipe


def direct_count(b):
    def endpoints(e):
        p = next(tiles(e))
        step = 2 if e["name"] == "long-handed-inserter" else 1
        return [b.occ.get(move(p, e.get("direction", 0), dist), {}).get("name") for dist in (step, -step)]

    return sum(all(k in MACH for k in endpoints(e)) for e in b.entities if e["name"].endswith("inserter"))


def vacant_rectangle(b):
    """Largest empty surface rectangle, including spaces over underground runs."""
    left, top, right, bottom = b.bounds()
    heights = [0] * (right - left) + [0]
    best = (0, 0, 0, 0, 0)
    for y in range(top, bottom):
        for i, x in enumerate(range(left, right)):
            heights[i] = 0 if (x, y) in b.occ else heights[i] + 1
        stack = []
        for i, h in enumerate(heights):
            start = i
            while stack and stack[-1][1] > h:
                start, old = stack.pop()
                best = max(best, ((i - start) * old, i - start, old, left + start, y + 1 - old))
            if h and (not stack or stack[-1][1] < h):
                stack.append((start, h))
    area, w, h, x, y = best
    return dict(area=area, x=x, y=y, width=w, height=h)


def free_space(b, side=4, *, inset=1):
    """Count the union of vacant square pads, omitting the exclusive interface columns."""
    x_min, t, r, v = b.bounds()
    left, right = x_min + inset, r - inset
    width = max(0, right - left)
    inlet_end = left + (width + 2) // 3
    used = core = 0
    columns = [0] * width
    pads = [0] * (v - t)
    full = (1 << side) - 1
    for j, y in enumerate(range(t, v)):
        run = 0
        for i, x in enumerate(range(left, right)):
            e = b.occ.get((x, y))
            if e and x < inlet_end:
                used += 1
                core += int(e["name"] in MACH or e["name"] == "beacon" or e["name"].endswith("inserter"))
            columns[i] = 0 if e else columns[i] + 1
            run = run + 1 if columns[i] >= side else 0
            if run >= side:
                mask = full << (i + 1 - side)
                for k in range(j + 1 - side, j + 1):
                    pads[k] |= mask
    inlet = (1 << max(0, inlet_end - left)) - 1
    area = max(1, (inlet_end - left) * (v - t))
    return dict(
        open_area=sum(q.bit_count() for q in pads),
        inlet_open_area=sum((q & inlet).bit_count() for q in pads),
        inlet_fill=used / area,
        inlet_core=core / area,
    )


def hardware(counts):
    def total(suffix):
        return sum(n for k, n in counts.items() if k.endswith(suffix))

    surface = total("transport-belt")
    ends = total("underground-belt")
    splitters = total("splitter")
    pipes = counts.get("pipe", 0)
    fittings = counts.get("pipe-to-ground", 0)
    return dict(
        surface_belts=surface,
        underground_ends=ends,
        splitters=splitters,
        belt_entities=surface + ends + splitters,
        pipe_entities=pipes + fittings,
        surface_pipes=pipes,
        pipe_ends=fittings,
    )


def routing_shape(b):
    """Count ordinary belt curves, pipe elbows and short pairs in the final geometry."""
    from fbg.board import V, opposite
    from fbg.planning.model import RULES
    from fbg.routing.peephole import ahead, fed

    belts = pipes = short = short_pipe = 0
    for p, e in b.occ.items():
        name = e["name"]
        if name.endswith("transport-belt"):
            d = ahead(e)
            if not fed(b, p, d) and fed(b, p, (d + 4) % 16) != fed(b, p, (d - 4) % 16):
                belts += 1
        elif name == "pipe":
            links = []
            for d in V:
                other = b.occ.get(move(p, d))
                if not other:
                    continue
                k = other["name"]
                if k in ("pipe", FLUID) or (k == "pipe-to-ground" and ahead(other) == opposite(d)):
                    links.append(d)
            pipes += int(len(links) == 2 and links[0] % 8 != links[1] % 8)
    for (x, y, _, tier), (a, z) in b.jumps.items():
        if (x, y) != a:
            continue
        length = abs(x - z[0]) + abs(y - z[1])
        if tier == "pipe":
            short_pipe += int(2 * length < 10)
        else:
            short += int(2 * length < RULES["belts"][tier]["reach"])
    poles = {(int(e["position"]["x"]), int(e["position"]["y"])) for e in b.entities if e["name"] in POLES}
    nx = len({x for x, y in poles})
    ny = len({y for x, y in poles})
    return dict(
        belt_turns=belts,
        pipe_turns=pipes,
        turns=belts + pipes,
        short_belts=short,
        short_pipes=short_pipe,
        pole_columns=nx,
        pole_rows=ny,
        aligned_grid=bool(poles and nx * ny == len(poles)),
    )


INTERFACES = frozenset((LOAD, FLUID, POWER, "infinity-chest", "infinity-pipe"))


def body(b):
    """View of the production hardware. Preserve entity numbers and external wire references."""
    from copy import copy

    boundary = INTERFACES
    view = copy(b)
    view.entities = [e for e in b.entities if e["name"] not in boundary]
    view.occ = {p: e for p, e in b.occ.items() if e["name"] not in boundary}
    if not view.occ:
        raise ValueError("empty factory body")
    return view


def footprint_metrics(b, prices=None, *, include_interfaces=False):
    """Measure the body and keep the full imported inventory for simulation checks."""
    frame = b.metrics()
    site = b if include_interfaces else body(b)
    m = frame.copy() if include_interfaces else site.metrics()
    m["frame"] = {k: frame[k] for k in ("width", "height", "area", "used", "entities", "counts")}
    m.update(
        depth=m["width"],
        interface_width=m["height"],
        used_fraction=m["used"] / m["area"],
        aspect_ratio=max(m["width"], m["height"]) / min(m["width"], m["height"]),
    )
    m.update(hardware(m["counts"]))
    m.update(free_space(site, inset=int(include_interfaces)))
    m["vacant"] = vacant_rectangle(site)
    m["largest_void"] = m["vacant"]["area"]
    m.update(construction_cost(m["bill"], prices))
    return m


def physical(b, p, prices=None, weights=None, *, include_interfaces=False):
    m = footprint_metrics(b, prices, include_interfaces=include_interfaces)
    from fbg.reports.analytics import analysis

    geom = analysis(b)
    m.update(
        parallel_beacons=len(geom["parallel"]),
        parallel_columns=geom["parallel_columns"],
        hand_tunnels=len(geom["hand_tunnels"]),
        across_rows=geom["across_rows"],
        across_columns=geom["across_columns"],
    )
    from fbg.placement.construction import inspect

    m.update(inspect(b))
    from fbg.routing.surface import empty_spans

    m["empty_underground"] = sum(1 for _ in empty_spans(b))
    m.update(routing_shape(b))
    from fbg.placement.regularity import centers, regularity

    m.update(regularity(centers(b)))
    from fbg.placement.alignment import layout
    from fbg.placement.poles import Grid

    wiring = layout(b, Grid.detect(b.entities))
    m.update(
        diagonal_wires=wiring["diagonal"],
        straight_wires=wiring["straight"],
        straight_fraction=wiring["straight_fraction"],
        pole_axes=wiring["columns"] + wiring["rows"],
    )
    m["belt_tiles"], m["pipe_tiles"] = transport_length(b)
    m["routing_tiles"] = m["belt_tiles"] + m["pipe_tiles"]
    m["direct"] = direct_count(b)
    m["coverage_per_beacon"] = geom["coverage"]
    m["towers_per_machine"] = geom["coverage"] * m["counts"].get("beacon", 0) / max(1, m["machines"])
    if p.surface in p.rules.data.get("lightning", {}):
        m["lightning_rods"] = m["counts"].get("lightning-rod", 0)
    if p.surface in p.rules.data["heating"]:
        m["heating_watts"] = sum(p.rules.data["heat_watts"].get(k, 0) * v for k, v in m["counts"].items())
        m["heat_sources"] = m["counts"].get("heat-interface", 0)
        m["heat_pipes"] = m["counts"].get("heat-pipe", 0)
    m["input_index"] = input_index(p.inputs, weights)
    m["underground_pairs"] = sum(n for k, n in m["counts"].items() if k.endswith("underground-belt")) // 2
    m["beacons"] = m["counts"].get("beacon", 0)
    m["poles"] = sum(m["counts"].get(k, 0) for k in POLES)
    m["inlets"] = dict(
        Counter(
            e["filters"][0]["name"] for e in b.entities if e["name"] == LOAD and e.get("type") == "output"
        )
    )
    m["input_belts"] = sum(m["inlets"].values())
    m["ports"] = m["input_belts"] + sum(e["name"] == FLUID and not is_outlet(e) for e in b.entities)
    return m


def observed(case, seconds, p, weights=None):
    from fbg.validation.utilization import physical_flows, supply_mix

    towers = case["counts"].get("beacon", 0)
    incidence = sum(m["beacons"] for m in case["machines"])
    # Archived runs have only the game's aggregate counters for recycled fluids.
    net = "flow_adjustments" in case or any("reported" in t for t in case["outputs"])
    flows = physical_flows(case) if net else case["flows"]
    inputs = {k: (flows[k]["used"] - (flows[k]["produced"] if net else 0)) / seconds for k in p.inputs}
    drift = {
        k: t["produced"] - t["used"] for k, t in flows.items() if k not in p.inputs and k not in p.outlets()
    }

    topology = {}
    if mix := supply_mix(case, p, seconds):
        topology["supply_mix"] = mix
    if all("towers" in m for m in case["machines"]):
        from fbg.reports.analytics import measured_towers

        topology.update(measured_towers(case["machines"], towers))
    if case.get("hands"):
        from fbg.reports.handload import summary

        topology["hand_activity"] = summary(case["hands"])
    if "surface_usage" in case:
        from fbg.reports.lanes import surface_usage

        topology["surface_usage"] = surface_usage(case)
    if "lane_usage" in case:
        topology["lane_usage"] = case["lane_usage"]
    return dict(
        **topology,
        direct=case["direct"],
        coverage_per_beacon=incidence / towers if towers else 0,
        towers_per_machine=incidence / max(1, len(case["machines"])),
        observed_inputs_s=inputs,
        observed_input_index=input_index(inputs, weights),
        intermediate_net_production=drift,
        passed=case["passed"],
        outputs=[{k: v for k, v in t.items() if k != "series"} for t in case["outputs"]],
    )


def key(m, objective):
    if objective == "balanced":
        primary = m["area"] + 30 * m["arms"] + 0.009 * m["cost_index"] + 4 * m["underground_pairs"]
    else:
        primary = m[
            {
                "cost": "cost_index",
                "inputs": "input_index",
                "arms": "arms",
                "area": "area",
                "underground": "underground_pairs",
                "wiring": "routing_tiles",
                "machines": "machines",
                "entities": "entities",
            }[objective]
        ]
    return primary, m["area"], m["arms"], m["cost_index"], m["underground_pairs"]


def axes(m):
    return tuple(
        m[k]
        for k in (
            "area",
            "arms",
            "cost_index",
            "input_index",
            "underground_pairs",
            "interface_width",
            "parallel_columns",
            "beacons",
            "routing_tiles",
            "entities",
            "machines",
            "depth",
            "input_belts",
            "poles",
            "pipe_tiles",
            "belt_tiles",
            "surface_belts",
            "underground_ends",
            "splitters",
            "belt_entities",
            "pipe_entities",
            "largest_void",
            "roboports",
            "construction_missing",
        )
    ) + (-m["across_rows"], -m["direct"])


def select(frontier, objective, slack):
    """Compare widths against one area baseline, never a chain of near-equalities."""
    best = min(frontier, key=lambda t: key(t["metrics"], objective))
    optimum = key(best["metrics"], objective)[0]
    limit = optimum * (1 + slack if objective in ("area", "balanced") else 1)
    pool = [t for t in frontier if key(t["metrics"], objective)[0] <= limit]
    minimum = min(t["metrics"]["area"] for t in pool)
    near = [t for t in pool if t["metrics"]["area"] <= minimum * (1 + slack)]
    return min(
        near,
        key=lambda t: (
            t["metrics"]["interface_width"],
            t["metrics"]["parallel_columns"],
            t["metrics"]["beacons"],
            -t["metrics"]["across_rows"],
            key(t["metrics"], objective),
        ),
    )


def transport_weights(plan, weights=None):
    """Relative material value carried on one filled belt tile, discounted on long chains."""
    from math import log1p

    from fbg.planning.model import FLUIDS

    cost = RAW_WEIGHTS | (weights or {})

    def unit(k):
        if k in plan.raw or k in FLUIDS:
            return cost.get(k, 0.1 if k in FLUIDS else 1.0)
        if k not in cost:
            sources = plan.providers[k]
            quantity = sum(plan.runs[r] * plan.output(r, k) for r in sources)
            total = sum(
                plan.runs[r] * sum(unit(name) * n for name, n in plan.ingredients(r).items())
                for r in sources
            )
            cost[k] = float(total / quantity)
        return cost[k]

    return {k: 1 + 0.38 * log1p(unit(k)) for r in plan.runs for k in REC[r]["outputs"] if k not in FLUIDS}
