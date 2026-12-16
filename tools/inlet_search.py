# /// script
# requires-python = ">=3.10"
# dependencies = ["ortools==9.15.6755"]
# ///
"""Find two-input headers whose two taps each receive one lane of each material.

Each selected component occupies surface cells and consumes or emits directed
material edges. A tunnel also reserves its buried span. The only components
that change the number of streams are splitters and opposing side loads.
"""

import argparse
import json
from collections import defaultdict

from ortools.sat.python import cp_model

N, E, S, W = range(4)
A, B, MIXED = range(3)
STEPS = ((0, -1), (1, 0), (0, 1), (-1, 0))


def step(point, direction, distance=1):
    x, y = point
    dx, dy = STEPS[direction]
    return x + distance * dx, y + distance * dy


def search(width, height, taps, reach, seconds):
    model = cp_model.CpModel()
    occupied = defaultdict(list)
    buried = defaultdict(list)
    supply = defaultdict(list)
    demand = defaultdict(list)
    ports = defaultdict(list)
    forks = defaultdict(list)
    joins = []
    parts = []
    costs = []
    domain = {(x, y) for x in range(1, width + 1) for y in range(height)}

    def part(kind, tiles, direction, stream, incoming, outgoing, cost):
        use = model.new_bool_var(f"p{len(parts)}")
        parts.append((use, kind, tiles, direction, stream))
        costs.append(cost * use)
        for tile in tiles:
            occupied[tile].append(use)
        for tile, heading, cargo in incoming:
            demand[tile, heading, cargo].append(use)
        for tile, heading, cargo in outgoing:
            supply[step(tile, heading), heading, cargo].append(use)
        return use

    for p in sorted(domain):
        for d in range(4):
            left, right = (d - 1) % 4, (d + 1) % 4
            for c in (A, B, MIXED):
                for approach in (d, left, right):
                    part(
                        "belt",
                        [p],
                        d,
                        c,
                        [(p, approach, c)],
                        [(p, d, c)],
                        1 if approach == d else 7,
                    )
                for length in range(2, reach + 1):
                    end = step(p, d, length)
                    if end not in domain:
                        break
                    use = part(
                        "tunnel",
                        [p, end],
                        d,
                        c,
                        [(p, d, c)],
                        [(end, d, c)],
                        15 + length,
                    )
                    for i in range(length):
                        edge = tuple(sorted((step(p, d, i), step(p, d, i + 1))))
                        buried[edge].append(use)

            other = step(p, right)
            for c in (A, B):
                if other in domain:
                    for pin in (p, other):
                        use = part(
                            "splitter",
                            [p, other],
                            d,
                            c,
                            [(pin, d, c)],
                            [(p, d, c), (other, d, c)],
                            4,
                        )
                        forks[c].append(use)

                use = part(
                    "join",
                    [p],
                    d,
                    MIXED,
                    [(p, left, c), (p, right, 1 - c)],
                    [(p, d, MIXED)],
                    6,
                )
                joins.append(use)

    for y in range(height):
        for c in (A, B):
            p = (0, y)
            ports[c].append(part("input", [p], E, c, [], [(p, E, c)], 0))
    for y in taps:
        demand[(width + 1, y), E, MIXED].append(1)

    for c in (A, B):
        model.add_exactly_one(ports[c])
        model.add_exactly_one(forks[c])
    # Swapping the two material names preserves feasibility.
    model.add(
        sum(i * v for i, v in enumerate(ports[A]))
        < sum(i * v for i, v in enumerate(ports[B]))
    )
    model.add(sum(joins) == len(taps))
    for key in sorted(supply.keys() | demand.keys()):
        model.add(sum(supply[key]) == sum(demand[key]))
    for pool in (occupied, buried):
        for choices in pool.values():
            model.add_at_most_one(choices)
    model.minimize(sum(costs))

    solver = cp_model.CpSolver()
    solver.parameters.max_time_in_seconds = seconds
    solver.parameters.num_workers = 1
    status = solver.solve(model)
    result = {
        "status": solver.status_name(status),
        "width": width,
        "height": height,
        "taps": taps,
        "reach": reach,
    }
    if status in (cp_model.OPTIMAL, cp_model.FEASIBLE):
        result["cost"] = solver.objective_value
        result["bound"] = solver.best_objective_bound
        result["parts"] = [
            {
                "kind": kind,
                "tiles": tiles,
                "direction": "NESW"[d],
                "stream": ("A", "B", "AB")[c],
            }
            for use, kind, tiles, d, c in parts
            if solver.value(use)
        ]
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--width", type=int, required=True)
    parser.add_argument("--height", type=int, required=True)
    parser.add_argument("--taps", type=int, nargs=2, required=True)
    parser.add_argument(
        "--reach",
        type=int,
        required=True,
        help="Maximum distance between underground mouths in tiles",
    )
    parser.add_argument("--seconds", type=float, default=30)
    args = parser.parse_args()
    a, z = args.taps
    if not 0 <= a < z < args.height or args.width < 1:
        parser.error("The grid must contain two ordered, distinct tap rows")
    if args.reach < 2 or args.seconds <= 0:
        parser.error("The reach must be at least two tiles and the time limit positive")
    print(json.dumps(search(**vars(args)), indent=2))


if __name__ == "__main__":
    main()
