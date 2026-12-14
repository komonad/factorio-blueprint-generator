"""Physical heat connections, burner supply and independent exchange-string checks."""

from __future__ import annotations

from collections import deque
from math import ceil, isclose, isfinite

from fbg.board import LOAD, E, N, V, W, move, tiles
from fbg.planning.model import RULES

PIPE, SOURCE, FEEDER = "heat-pipe", "heating-tower", "burner-inserter"
THERMAL = RULES["thermal"]
SIGNAL = {"type": "virtual", "name": "signal-T"}
FUELS = ("solid-fuel", "rocket-fuel", "coal")


def neighbors(point):
    x, y = point
    for dx, dy in V.values():
        yield x + dx, y + dy


def reach(entity):
    """Consumers accept diagonal contact anywhere along their footprint."""
    return {(x + dx, y + dy) for x, y in tiles(entity) for dx in (-1, 0, 1) for dy in (-1, 0, 1)}


def demand(entities, watts):
    return {e["entity_number"]: e for e in entities if watts.get(e["name"], 0) > 0}


def ports(center):
    x, y = center
    return {move((x + dx, y + dy), d) for dx, dy, d in THERMAL["ports"]}


def pad(center):
    x, y = center
    return {(x + dx, y + dy) for dx in (-1, 0, 1) for dy in (-1, 0, 1)}


def distances(pipes, roots):
    """Count the first pipe touching a tower port as one step."""
    distance = dict.fromkeys(pipes & roots, 1)
    pending = deque(distance)
    while pending:
        p = pending.popleft()
        for q in neighbors(p):
            if q in pipes and q not in distance:
                distance[q] = distance[p] + 1
                pending.append(q)
    return distance


def setpoint(watts, longest):
    """Budget the full load on the longest path and allow for burner restart."""
    drop = longest * (1 + watts / 15_000_000)
    target = ceil((THERMAL["freezing"] + drop + 30) / 10) * 10
    if target >= THERMAL["maximum"]:
        raise ValueError(f"thermal path too long for {watts} W at {longest} pipes")
    return target


def feed_control(target):
    return dict(
        circuit_enabled=True, circuit_condition=dict(first_signal=SIGNAL, constant=target, comparator="<")
    )


def place_source(b, center, row, fuel, target):
    # Burner inserters can start before the first freezable belt thaws.
    x, _ = center
    b.source(x - 3, row, fuel)
    arm = b.arm(x - 2, row, E, FEEDER, control_behavior=feed_control(target))
    tower = b.add(SOURCE, *center, control_behavior=dict(read_temperature=True, temperature_signal=SIGNAL))
    b.wire(tower, arm)


def _check_supply(occupied, wires, center, tower, target, left):
    x, y = center
    control = tower.get("control_behavior", {})
    if not control.get("read_temperature") or control.get("temperature_signal") != SIGNAL:
        raise ValueError(f"missing temperature sensor at {center}")
    for row in range(y - 1, y + 2):
        arm = occupied.get((x - 2, row), {})
        if arm.get("name") != FEEDER or arm.get("direction", N) != W:
            continue
        loader = occupied.get((x - 3, row), {})
        fuels = [f.get("name") for f in loader.get("filters", ())]
        if (
            x - 3 != left
            or loader.get("name") != LOAD
            or loader.get("type") != "output"
            or loader.get("direction", N) != E
            or loader.get("filter_mode") != "whitelist"
            or not fuels
            or fuels[0] not in FUELS
            or fuels != [fuels[0]] * 2
        ):
            raise ValueError(f"invalid heating fuel supply at {center}")
        a, z = arm["entity_number"], tower["entity_number"]
        circuit = [(i, j, k, port) for i, j, k, port in wires if i in (a, z) or k in (a, z)]
        if (
            len(circuit) != 1
            or circuit[0] not in ((a, 1, z, 1), (z, 1, a, 1))
            or arm.get("control_behavior") != feed_control(target)
        ):
            raise ValueError(f"invalid heating feedback at {center}")
        return fuels[0]
    raise ValueError(f"missing heating fuel feeder at {center}")


def check(entities, watts, wires=()):
    """Reconstruct the connected heat network from the serialized entities and wires."""
    occupied = {p: e for e in entities for p in tiles(e)}
    if any(e["name"] == "heat-interface" for e in entities):
        raise ValueError("debug heat interface in factory")
    towers = {
        (int(e["position"]["x"] // 1), int(e["position"]["y"] // 1)): e
        for e in entities
        if e["name"] == SOURCE
    }
    consumers = demand(entities, watts)
    if not towers:
        raise ValueError("no heat network with a fueled tower")
    pipes = {p for p, e in occupied.items() if e["name"] == PIPE}
    faces = set().union(*(ports(c) for c in towers))
    paths = distances(pipes, faces)
    if stray := pipes - paths.keys():
        raise ValueError(f"disconnected heat pipe at {min(stray)}")
    # Adjacent, aligned tower ports pool their output in one heat buffer network.
    if len(towers) > 1:
        todo = [min(towers)]
        connected = set(todo)
        while todo:
            p = todo.pop()
            for q in towers.keys() - connected:
                if not ports(p).isdisjoint(pad(q)):
                    todo.append(q)
                    connected.add(q)
        if connected != towers.keys():
            raise ValueError("heating towers do not share a heat network")
    network = pipes.union(*(pad(c) for c in towers))
    for e in consumers.values():
        if reach(e).isdisjoint(network):
            raise ValueError(f"no heat network at {e['name']} {e['position']}")
    load = sum(watts[e["name"]] for e in consumers.values())
    capacity = len(towers) * THERMAL["watts"]
    if load > capacity:
        raise ValueError(f"heating capacity exceeded: {load} W > {capacity} W")
    longest = max(paths.values(), default=0)
    target = setpoint(load, longest)
    left = min(x for x, _ in occupied)
    fuels = {_check_supply(occupied, wires, c, e, target, left) for c, e in towers.items()}
    if len(fuels) != 1:
        raise ValueError("mixed heating fuels")
    fuel = fuels.pop()
    energy = int(THERMAL["fuels"][fuel] * THERMAL["effectivity"])
    return dict(
        consumers=len(consumers),
        watts=load,
        capacity_watts=capacity,
        sources=len(towers),
        pipes=len(pipes),
        longest_path=longest,
        setpoint_c=target,
        fuel=fuel,
        fuel_joules=THERMAL["fuels"][fuel],
        heat_joules=energy,
        tower_capacity=THERMAL["tower_capacity"],
        pipe_capacity=THERMAL["pipe_capacity"],
        fuel_per_s=load / energy,
        freezing_c=THERMAL["freezing"],
        heat_capacity=len(towers) * THERMAL["tower_capacity"] + len(pipes) * THERMAL["pipe_capacity"],
    )


def verify_record(surface, expected, measured, seconds):
    """Bind the observed heat and fuel window to the reconstructed physical load."""
    if (
        not measured
        or measured.get("planet") != surface
        or any(
            measured.get(key) != value
            and not (
                isinstance(value, float)
                and isinstance(measured.get(key), (float, int))
                and isclose(value, measured[key], rel_tol=1e-12)
            )
            for key, value in expected.items()
        )
        or measured.get("freezable", -1) < expected["consumers"]
        or seconds <= 0
        or not all(
            isinstance(measured.get(k), (int, float)) and isfinite(measured[k])
            for k in ("initial_c", "net_watts", "stored_delta_j", "prototype_watts")
        )
        or measured["initial_c"] >= expected["freezing_c"]
        or not isclose(measured["prototype_watts"], expected["watts"], abs_tol=1)
        or measured.get("checked_ticks") != 60 * seconds
        or measured.get("frozen_ticks") != 0
        or measured.get("fueled_sources") != expected["sources"]
        or not 0 < measured.get("ready_tick", 0)
        or not expected["freezing_c"]
        <= measured.get("minimum_c", 0)
        <= measured.get("maximum_c", 0)
        <= THERMAL["maximum"]
        or not all(
            isinstance(measured.get(k), (int, float)) and isfinite(measured[k]) and measured[k] >= 0
            for k in ("fuel_used", "startup_fuel", "feeder_fuel")
        )
        or not measured["startup_fuel"] > 0
        or not isclose(
            measured["net_watts"] * seconds + measured["stored_delta_j"],
            measured["fuel_used"] * expected["heat_joules"],
            abs_tol=1,
        )
    ):
        raise ValueError(f"invalid heating evidence on {surface}")
