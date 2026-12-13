"""Interleave a shared intermediate and the two adjacent machines it feeds."""

from itertools import combinations
from math import ceil

from fbg.board import E, N, S, W
from fbg.planning.model import FLUIDS, MACH
from fbg.routing.weave import DORMANT, materialize, schedule
from fbg.synthesis.cells import (
    Cell,
    Infeasible,
    Pin,
    Track,
    _arm_row,
    _mix,
    hand_candidates,
    input_tracks,
    prefer_points,
)


def options(plan, item, rate, cfg):
    if not cfg.bridge or not cfg.shared or not cfg.direct or not cfg.side_ports:
        return
    recipe = plan.recipe(item)
    primary = plan.ingredients(recipe)
    building = plan.building(recipe)
    if MACH[building]["size"] != 3 or len(primary) != 3 or set(primary) & FLUIDS:
        return
    demand = rate / plan.output(recipe, item)
    for intermediate in primary:
        if not plan.single_source(intermediate):
            continue
        z = plan.recipe(intermediate)
        secondary = plan.ingredients(z)
        other = plan.building(z)
        if MACH[other]["size"] != 3 or not 2 <= len(secondary) <= 4 or set(secondary) & FLUIDS:
            continue
        work = demand * primary[intermediate] / plan.output(z, intermediate)
        capacity = plan.capacity(z, cfg.bridge)
        n = ceil(max(demand / (2 * plan.capacity(recipe, cfg.bridge)), work / capacity) * 1.015)
        if n < 1 or work < 0.5 * n * capacity or n > 12:
            continue
        main = {k: demand * v for k, v in primary.items() if k != intermediate}
        if max(main.values()) > cfg.lane:
            continue
        feed = {k: work * v for k, v in secondary.items()}
        if max(feed.values()) > min(83, 0.8 * cfg.lane):
            continue
        parts = []
        for first in combinations(feed, len(feed) // 2):
            second = tuple(k for k in feed if k not in first)
            if len(second) > 2:
                continue
            for a, b in ((first, second), (second, first)):
                parts.append((a, b))

        def balance(parts):
            return max(sum(feed[k] for k in x) for x in parts)

        for a, b in sorted(parts, key=balance):
            try:
                yield build(
                    plan, cfg, item, rate, recipe, demand, intermediate, z, work, main, feed, n, a, b
                )
            except Infeasible:
                continue
            break


def build(plan, cfg, item, rate, recipe, demand, part, z, work, main, feed, n, upper, lower):
    c = Cell("row")
    b = c.board
    b.tags["side_ports"] = True
    dx = 11
    right = dx * n - 1
    consumers = [i * dx + x for i in range(n) for x in (1, 9)]
    producers = [i * dx + 5 for i in range(n)]
    c.details = dict(
        recipe=recipe,
        item=item,
        count=len(consumers),
        centers=consumers,
        shared=True,
        chain=[part],
        rate=float(rate),
        bridge=n,
        tracks=[list(main), upper, lower],
    )
    inputs = Track(tuple(main), "turbo"), Track(upper, "express")
    amounts = (
        sum(main.values()) / (2 * n),
        sum(feed[k] for k in upper) / n,
        sum(feed[k] for k in lower) / n,
    )
    hands = [
        hand_candidates("feed", q, 3, cfg, mixed=len(keys) > 1)[2]
        for q, keys in zip(amounts, (main, upper, lower))
    ]
    discharge = hand_candidates("extract", rate / (2 * n), 3, cfg)[2]
    windows = []
    bottom = []
    for x in sorted(consumers + producers):
        if x in consumers:
            windows.append((x - 1, x + 1, hands[0], 0))
            bottom.append((x - 1, x + 1, discharge, 0))
        else:
            windows.append((x - 1, x + 1, 0, hands[1]))
            bottom.append((x - 1, x + 1, 0, hands[2]))
    top = input_tracks(c, inputs, main | feed, 0, right, -2, 0, windows, cfg.feed_mode)
    initial = (DORMANT, 0)
    # A straight tail provides the same removable discharge spur as a regular row.
    bottom[-2] = (right - 6, right - 5, 0, hands[2])
    bottom[-1] = (right - 4, right, 5, 0)
    path = schedule(0, right, tuple(bottom), initial, through=0)
    if path is None:
        raise Infeasible("unreachable output weave")
    _mix(c, Track(lower, "express"), feed, -1, 4)
    collect, delivery = materialize(b, 0, 4, path, initial)
    if (max(delivery) + 1, 4) not in b.occ:
        b.reserved.add((max(delivery) + 1, 4))
    c.outlet(item, rate, Pin(right, 4))

    def pads(xs, x, y):
        return [(i, y) for i in prefer_points({x - 1, x, x + 1} & xs, x)]

    for x in producers:
        p = b.machine(x, 1, z, building=plan.building(z), plan=plan)
        c.needs.append((z, work / n, [p]))
        _arm_row(b, pads(top[1], x, -1), S, amounts[1], "feed", cfg, len(upper) > 1)
        _arm_row(b, pads(delivery, x, 3), N, amounts[2], "feed", cfg, len(lower) > 1)
        units = []
        for side in (-1, 1):
            v = x + side * 4
            units.append(b.machine(v, 1, recipe, building=plan.building(recipe), plan=plan))
            _arm_row(b, pads(top[0], v, -1), S, amounts[0], "feed", cfg, True)
            _arm_row(b, pads(collect, v, 3), S, rate / (2 * n), "extract", cfg)
            q = demand * plan.ingredients(recipe)[part] / (2 * n)
            _arm_row(b, [(x + side * 2, y) for y in (1, 0, 2)], E if side > 0 else W, q, "direct", cfg)
        c.needs.append((recipe, demand / n, units))
    return c
