"""Hard layout limits and ordered optimization preferences in physical units."""

from math import isfinite

MINIMIZE = {
    "area": "area",
    "depth": "depth",
    "interface_width": "interface_width",
    "arms": "arms",
    "beacons": "beacons",
    "machines": "machines",
    "entities": "entities",
    "cost": "cost_index",
    "inputs": "input_index",
    "input_belts": "input_belts",
    "underground_pairs": "underground_pairs",
    "wiring": "routing_tiles",
    "belts": "belt_tiles",
    "pipes": "pipe_tiles",
    "poles": "poles",
    "surface_belts": "surface_belts",
    "underground_ends": "underground_ends",
    "splitters": "splitters",
    "belt_entities": "belt_entities",
    "pipe_entities": "pipe_entities",
    "largest_void": "largest_void",
    "open_area": "open_area",
    "inlet_open_area": "inlet_open_area",
    "logistics_missing": "logistics_missing",
    "roboports": "roboports",
    "construction_missing": "construction_missing",
    "parallel_columns": "parallel_columns",
    "beacon_stagger": "beacon_stagger",
    "aspect_ratio": "aspect_ratio",
    "turns": "turns",
    "belt_turns": "belt_turns",
    "pipe_turns": "pipe_turns",
    "diagonal_wires": "diagonal_wires",
    "pole_axes": "pole_axes",
    "short_belts": "short_belts",
    "short_pipes": "short_pipes",
}
MAXIMIZE = {
    "occupancy": "used_fraction",
    "beacon_joins": "beacon_joins",
    "direct": "direct",
    "shared_rows": "across_rows",
}
COLUMNS = MINIMIZE | MAXIMIZE | {"tick_us": "tick_us"}
BOUNDS = {"max_" + k: v for k, v in MINIMIZE.items()} | {"min_" + k: v for k, v in MAXIMIZE.items()}


def valid_number(x):
    return type(x) in (int, float) and isfinite(x) and x >= 0


def priorities(items):
    if not isinstance(items, (tuple, list)):
        raise ValueError("optimize must be a list of metrics")
    seen = set()
    for entry in items:
        if isinstance(entry, str):
            key, tol = entry, 0
        elif isinstance(entry, dict) and len(entry) == 1:
            ((key, tol),) = entry.items()
        else:
            raise ValueError("use a metric or a single metric with relative tolerance")
        if key not in COLUMNS or key in seen or not valid_number(tol) or tol > 1:
            raise ValueError(f"invalid or repeated preference: {entry}")
        seen.add(key)
        yield key, tol


def validate(limits):
    if not isinstance(limits, dict):
        raise ValueError("constraints must be an object")
    for key, value in limits.items():
        if key in ("minimum_input_belts", "switches"):
            if type(value) is not bool:
                raise ValueError(f"{key} must be true or false")
        elif key == "min_occupancy" and (not valid_number(value) or value > 1):
            raise ValueError("min_occupancy must be between zero and one")
        elif key == "max_aspect_ratio" and (not valid_number(value) or value < 1):
            raise ValueError("max_aspect_ratio must be at least one")
        elif key == "construction":
            if value not in ("connected", "perimeter"):
                raise ValueError("construction must be connected or perimeter")
        elif key not in BOUNDS or not valid_number(value):
            raise ValueError(f"invalid constraint {key}={value}")


def enforce(limits, metrics, plan):
    for key, value in limits.items():
        if key == "minimum_input_belts" and value:
            target = plan.belt_needs()
            if fuel := metrics.get("heating_fuel"):
                target[fuel] = target.get(fuel, 0) + metrics["heat_sources"]
            if metrics["inlets"] != target:
                raise ValueError(
                    f"input banks {metrics['inlets']} differ from their capacity bounds {target}"
                )
        if key == "construction":
            if value == "connected" and (metrics["construction_missing"] or metrics["robot_networks"] != 1):
                raise ValueError("construction requires complete coverage by one robot network")
            if value == "perimeter" and metrics["perimeter_missing"]:
                raise ValueError("perimeter roboports cannot cover the factory interior")
        if key not in BOUNDS:
            continue
        cost = metrics[BOUNDS[key]]
        if (key.startswith("max_") and cost > value) or (key.startswith("min_") and cost < value):
            raise ValueError(f"{key}={value}, got {cost}")


def choose(rows, order, *, evidence=None):
    """Each tolerance is relative to the best value among the remaining candidates."""
    pool = list(rows)
    if not pool:
        raise ValueError("no feasible candidates")
    trace = []
    prefs = list(priorities(order))
    for key, tol in prefs:
        if key == "tick_us":
            # Retain a tie unless a paired difference clears both tolerance and control noise.
            pair = (evidence or {}).get("comparisons", {})
            names = [v["name"] for v in pool]
            covered = all(b in pair.get(a, {}) for a in names for b in names if a != b)
            slower = set()
            if covered:
                for a in names:
                    for b in names:
                        if a == b:
                            continue
                        q = pair[a][b]
                        if q["verdict"] == "slower" and q["interval"]["low_pct"] > 100 * tol:
                            slower.add(a)
            if len(slower) == len(pool):
                slower.clear()
            pool = [v for v in pool if v["name"] not in slower]
            trace.append(
                dict(
                    metric=key,
                    tolerance=tol,
                    remaining=[r["name"] for r in pool],
                    status="single"
                    if len(names) == 1
                    else "unmeasured"
                    if not covered
                    else "separated"
                    if slower
                    else "inconclusive",
                )
            )
            continue
        if key == "occupancy":
            pool = efficient_layouts(pool)
        maximize = key in MAXIMIZE
        field = COLUMNS[key]
        best = (max if maximize else min)(row["metrics"][field] for row in pool)
        delta = abs(best) * tol
        cutoff = best - delta if maximize else best + delta
        pool = [
            row
            for row in pool
            if (row["metrics"][field] >= cutoff if maximize else row["metrics"][field] <= cutoff)
        ]
        trace.append(
            dict(metric=key, tolerance=tol, best=best, cutoff=cutoff, remaining=[v["name"] for v in pool])
        )

    def tie(row):
        m = row["metrics"]
        return tuple(m[COLUMNS[k]] * (-1 if k in MAXIMIZE else 1) for k, t in prefs if k != "tick_us") + (
            row["name"],
        )

    return min(pool, key=tie), trace


def efficient_layouts(rows):
    """Exclude layouts whose higher fill only comes from additional buildings."""
    fields = ("area", "arms", "machines", "beacons", "belt_entities", "pipe_entities", "cost_index")
    costs = [tuple(row["metrics"][k] for k in fields) for row in rows]
    return [
        row
        for row, value in zip(rows, costs, strict=True)
        if not any(
            left != value and all(x <= y for x, y in zip(left, value, strict=True)) for left in costs
        )
    ]
