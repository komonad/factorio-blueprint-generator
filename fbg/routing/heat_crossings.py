"""Make space for heat pipes by rerouting straight belts below the selected tiles."""

from __future__ import annotations

from dataclasses import dataclass

from fbg.board import E, move, segment, tiles, underground_reach
from fbg.routing.peephole import best_path, contacts, straight_runs


@dataclass(frozen=True)
class Run:
    tier: str
    direction: int
    points: tuple
    occupied: frozenset
    taps: frozenset

    def plan(self, blocked):
        free = [p in self.occupied and p not in blocked for p in self.points]
        return best_path(free, underground_reach(self.tier), self.taps)


def options(b):
    skip = {move(p, E, -1) for p in b.sinks}
    wired = {n for i, _, j, _ in b.wires for n in (i, j)}
    for e in b.entities:
        if e["entity_number"] in wired or "control_behavior" in e:
            skip.update(tiles(e))
    hands = contacts(b)
    result = {}
    for tier, direction, run in straight_runs(b, skip, include_ground=True):
        first, last = run[0][0], run[-1][1]
        points = tuple(p for p, _ in segment(first, move(last, direction)))
        if len(points) < 3:
            continue
        occupied = frozenset(p for step in run for p in step)
        taps = frozenset(i for i, p in enumerate(points) if p in hands)
        line = Run(tier, direction, points, occupied, taps)
        for i in range(1, len(points) - 1):
            p = points[i]
            if p not in occupied or i in taps:
                continue
            # Any interior tile of a surface-only run admits a two-step
            # tunnel. Mixed runs require a joint plan for all mouths.
            if len(occupied) == len(points) or line.plan({p}):
                result[p] = line
    return result


def conflicts(crossings, sites, movable):
    """Keep compatible cuts together on each run before requesting a material detour."""
    conflicts = set()
    for line in {crossings[p] for p in sites & crossings.keys()}:
        if line.plan(sites):
            continue
        chosen = set()
        for p in sorted(sites & line.occupied, key=lambda q: (q in movable, q)):
            if line.plan(chosen | {p}):
                chosen.add(p)
            else:
                conflicts.add(p)
    return conflicts


def apply(b, crossings, sites):
    from fbg.routing.clearance import remove_routes

    plans = {}
    for p in sorted(sites & crossings.keys()):
        run = crossings[p]
        if run not in plans:
            solution = run.plan(sites)
            if not solution:
                raise ValueError(f"incompatible heat crossings near {p}")
            plans[run] = solution[2]
    if not plans:
        return
    remove_routes(b, {b.occ[p]["entity_number"] for run in plans for p in run.occupied})
    for run, plan in plans.items():
        for i, j in plan:
            if i == j:
                b.belt(*run.points[i], run.direction, run.tier)
            else:
                b.tunnel(run.points[i], run.points[j], run.tier)
