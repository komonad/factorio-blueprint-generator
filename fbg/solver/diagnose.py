"""Trace a measured outlet deficit back through the actual production graph."""

from collections import Counter, defaultdict, deque
from math import floor

from fbg.planning.model import FURNACE, REC, yield_factor
from fbg.solver.discharge import alternatives


def location(pos):
    return floor(pos["x"]), floor(pos["y"])


def ingredient_waits(m, recipe):
    waits = Counter(m.get("lacking", {}))
    # An empty furnace has no active ingredient slot during starvation.
    if m["name"] == FURNACE and len(REC[recipe]["inputs"]) == 1:
        (k,) = REC[recipe]["inputs"]
        n = m.get("states", {}).get("no_ingredients", 0)
        if n:
            waits[k] += n
    return waits


def measurements(g, case, seconds):
    """Measure each homogeneous group in base crafts per second.

    The game counts bonus products as completions. Dividing by the combined
    yield factor makes the count comparable to input and recipe demand.
    """
    actual = {location(m["position"]): m for m in case.get("machines", ())}
    incoming = defaultdict(Counter)
    for h in case.get("hands", ()):
        if h.get("destination"):
            incoming[location(h["destination"])].update(h.get("items", {}))
    for c in g.cells:
        groups = defaultdict(list)
        demand = Counter()
        for recipe, q, units in c.needs:
            demand[recipe] += float(q)
            for u in units:
                x, y = location(u["position"])
                groups[recipe].append((c.x + x, c.y + y))
        if not groups and c.details.get("allocation"):
            for a in c.details["allocation"]:
                demand[a["recipe"]] += float(a["target"])
            for u in c.board.entities:
                recipe = u.get("recipe")
                if recipe in demand:
                    x, y = location(u["position"])
                    groups[recipe].append((c.x + x, c.y + y))
        for recipe, points in groups.items():
            units = []
            for p in dict.fromkeys(points):
                m = actual.get(p)
                if m is None:
                    break
                if m.get("set_recipe"):
                    n = m.get("completions", {}).get(recipe, 0)
                else:
                    if m.get("recipe") and m["recipe"] != recipe:
                        break
                    n = m["crafts"]
                yield_per_cycle = float(
                    yield_factor(recipe, g.p.levels, m["name"], prod_slots=m.get("productivity_modules"))
                )
                units.append((p, m, n / yield_per_cycle))
            else:
                if not units or demand[recipe] <= 0:
                    continue
                made = sum(n for _, _, n in units) / seconds
                waits = Counter()
                grabs = Counter()
                for p, m, _ in units:
                    waits.update(ingredient_waits(m, recipe))
                    grabs.update(incoming[p])
                yield dict(
                    cell=c.index,
                    recipe=recipe,
                    nominal=demand[recipe],
                    actual=made,
                    attainment=made / demand[recipe],
                    waiting_ticks=dict(waits),
                    output_blocked_ticks=sum(
                        m.get("states", {}).get("full_output", 0) for _, m, _ in units
                    ),
                    pickup_s={k: round(n / seconds, 5) for k, n in grabs.items()},
                    waiting_at={
                        k: [p for p, m, _ in units if ingredient_waits(m, recipe)[k]] for k in waits
                    },
                    worst_wait_ticks={
                        k: max(ingredient_waits(m, recipe)[k] for _, m, _ in units) for k in waits
                    },
                )


def trace(g, case, seconds):
    """Follow only starved ingredients of underproducing groups, through joins and forks."""
    groups = list(measurements(g, case, seconds))
    by_cell = defaultdict(list)
    for t in groups:
        by_cell[t["cell"]].append(t)
    upstream = defaultdict(list)
    for a, z in g.edges:
        upstream[z.owner].append((a.owner, a.item))
    goals = sorted((c for c in g.cells if c.kind == "goal"), key=lambda c: c.y)
    lanes = alternatives(g)
    problems = []
    roots = []
    for i, out in enumerate(case["outputs"]):
        if out["passed"]:
            continue
        active = [
            k
            for k, (idx, lane) in lanes.items()
            if idx == i and (lane < 0 or not out.get("lane_short") or out["lane_short"][lane])
        ]
        start = active or ([goals[i].index] if i < len(goals) else [])
        todo = deque((k, out["name"], []) for k in start)
        seen = set()
        evidence = []
        while todo:
            k, product, path = todo.popleft()
            if (k, product) in seen:
                continue
            seen.add((k, product))
            providers = [t for t in by_cell[k] if product in REC[t["recipe"]]["outputs"]]
            if not providers:
                for other, item in upstream[k]:
                    if item == product or not by_cell[k]:
                        todo.append((other, item, path))
                continue
            for t in providers:
                if t["attainment"] >= 1 - 1e-8:
                    continue
                recipe = t["recipe"]
                step = path + [dict(cell=k, product=product, recipe=recipe)]
                evidence.append(t)
                for item, ticks in t["waiting_ticks"].items():
                    if ticks < min(60, seconds) or item not in REC[recipe]["inputs"]:
                        continue
                    if item in g.p.raw:
                        peers = [
                            v
                            for v in groups
                            if v["recipe"] == recipe
                            and v["cell"] != k
                            and (v["actual"] - v["nominal"]) * seconds > 1
                        ]
                        peers.sort(key=lambda v: v["nominal"] - v["actual"])
                        data = case.get("flows", {}).get(product, {})
                        need = t["nominal"] * float(REC[recipe]["inputs"][item])
                        roots.append(
                            dict(
                                output=out["name"],
                                item=item,
                                path=step,
                                required_s=need,
                                pickup_s=t["pickup_s"].get(item),
                                consumed_s=t["actual"] * float(REC[recipe]["inputs"][item]),
                                wait_ticks=ticks,
                                worst_wait_ticks=t["worst_wait_ticks"][item],
                                machines=t["waiting_at"][item],
                                excess_cells=[v["cell"] for v in peers],
                                product_inventory_change=data.get("produced", 0) - data.get("used", 0),
                            )
                        )
                    else:
                        if any(item in REC[v["recipe"]]["outputs"] for v in by_cell[k]):
                            todo.append((k, item, step))
                        for other, material in upstream[k]:
                            if material == item:
                                todo.append((other, item, step))
        problems.append(
            dict(
                output=out["name"],
                target=out["target"],
                rate=out["rate"],
                lane_short=out.get("lane_short"),
                cells=start,
                underproducing=evidence,
            )
        )
    roots.sort(key=lambda v: (v["consumed_s"] / v["required_s"], -v["wait_ticks"]))
    return dict(outlets=problems, shortages=roots)


def plots(g, report, reference, *, strict=False, failed=None):
    """Relate full-window production counts to sampled machine states for failed copies."""
    from statistics import mean

    from fbg.validation.throughput import failures

    locations = {location(m["position"]): m for m in reference["machines"]}
    seconds = report["elapsed"] / 60
    for index, plot in enumerate(report["plots"], 1):
        if failed is not None and index not in failed:
            continue
        outputs = [
            dict(
                name=t["item"],
                target=t["target"],
                rate=mean(t["samples"]),
                minimum=min(t["samples"]),
                passed=not failures(t["samples"], t["target"], strict, item=t["item"]),
            )
            for t in plot["outputs"]
        ]
        if failed is None and all(v["passed"] for v in outputs):
            continue
        if not plot.get("machines"):
            raise ValueError("missing diagnostic machine states")
        units = []
        for m in plot["machines"]:
            ref = locations[location(m["position"])]
            if ref.get("set_recipe"):
                continue
            entry = dict(
                m,
                name=ref["name"],
                recipe=m.get("recipe") or ref.get("recipe"),
                productivity_modules=ref.get("productivity_modules"),
            )
            if entry.get("recipe") in REC:
                entry["lacking"] = dict(ingredient_waits(entry, entry["recipe"]))
                entry["states"] = {k: v for k, v in entry["states"].items() if k != "no_ingredients"}
            units.append(entry)
        case = dict(outputs=outputs, machines=units, buffer_checks=plot.get("buffer_checks", []))
        yield (
            dict(
                plot=index,
                elapsed_s=seconds,
                sampled_s=len(plot["outputs"][0]["samples"]),
                diagnosis=trace(g, case, seconds),
            ),
            case,
        )
