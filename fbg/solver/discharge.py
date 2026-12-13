"""Differential tests for the last hand on each independently metered output lane."""

from copy import deepcopy

from fbg.board import BELT, UG, E, N, S
from fbg.synthesis.cells import Infeasible, buffer_tail


def prepare(g):
    """Reserve the union of the straight and side-entry footprints before routing."""
    terminals = {c.index for c in g.cells if c.kind == "goal"}
    terminals.update(
        a.owner
        for a, z in g.edges
        if g.cells[z.owner].kind == "goal"
        and g.cells[a.owner].kind == "join"
        and g.cells[a.owner].details.get("sink") == z.owner
    )
    editable = {a.owner for a, z in g.edges if z.owner in terminals}
    for c in g.cells:
        if (
            c.index in editable
            and c.kind == "row"
            and c.details.get("item") in g.p.outlets()
            and not c.details.get("buffer")
            and c.details.get("count", 0) > 1
        ):
            try:
                buffer_tail(c)
            except Infeasible:
                continue
    return g


def alternatives(g):
    """Map sink index and side to a removable spur on the immediate producer."""
    goals = sorted((c for c in g.cells if c.kind == "goal"), key=lambda c: c.y)
    result = {}
    for i, goal in enumerate(goals):
        for a, z in g.edges:
            c = g.cells[a.owner]
            if z.owner == goal.index and c.details.get("buffer"):
                result[c.index] = (
                    i,
                    0 if z.pin.y < 0 or z.pin.d == S else 1 if z.pin.y > 0 or z.pin.d == N else -1,
                )
            if c.kind == "join" and z.owner == goal.index and c.details.get("sink") == goal.index:
                for source, feed in g.edges:
                    row = g.cells[source.owner]
                    if feed.owner == c.index and row.details.get("buffer"):
                        result[row.index] = (i, 0 if (feed.pin.d - a.pin.d) % 16 == 4 else 1)
    return result


def drop_straight(board, g, without):
    """Bypass chosen spurs without moving a machine, external net, beacon or pole."""
    if not without:
        return board
    b = deepcopy(board)
    removed = set()
    for i in sorted(without):
        c = g.cells[i]
        u, v = c.details["buffer"]
        x, y = u + c.x, v + c.y + 1

        def check(dx, dy, name):
            e = b.occ[x + dx, y + dy]
            if e["name"] != name:
                raise ValueError(f"spur at {x},{y} is obstructed")
            return e

        a = check(-2, 0, BELT)
        if a.get("direction", 0) != N:
            raise ValueError("invalid main belt corner")
        a["direction"] = E
        for dx in (-2, -1, 1):
            belt = check(dx, -1, BELT if dx == -2 else UG)
            removed.add(belt["entity_number"])
            del b.occ[x + dx, y - 1]
        for dx in (-1, 0, 1):
            del b.jumps[x + dx, y - 1, 4, "turbo"]
        b.reserved.discard((x - 1, y))
        b.belt(x - 1, y)
    b.entities = [e for e in b.entities if e["entity_number"] not in removed]
    old_to_new = {e["entity_number"]: i for i, e in enumerate(b.entities, 1)}
    b.wires = [[old_to_new[a], i, old_to_new[z], j] for a, i, z, j in b.wires]
    for i, e in enumerate(b.entities, 1):
        e["entity_number"] = i
    return b


def misses(result, ports):
    implicated = set()
    for cell, (index, lane) in ports.items():
        out = result["outputs"][index]
        if (lane < 0 and not out["passed"]) or (
            lane >= 0 and out["lane_short"][lane] and not out["passed"]
        ):
            implicated.add(cell)
    return implicated
