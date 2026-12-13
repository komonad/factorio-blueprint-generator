"""Joint planning across Space Age surfaces and capacity-limited cargo routes."""

from __future__ import annotations

from collections import defaultdict
from dataclasses import dataclass, field
from fractions import Fraction as F
from math import ceil, inf

from fbg.config import Job
from fbg.planning.balance import (
    _recovery_routes,
    _remove_inverse_pairs,
    _viable,
    allowed_columns,
)
from fbg.planning.catalog import catalog
from fbg.planning.equipment import variants
from fbg.planning.linear import Program
from fbg.planning.model import Plan
from fbg.planning.optimizer import RAW_WEIGHTS
from fbg.synthesis.eligibility import limitations


@dataclass(frozen=True, order=True)
class Shipment:
    origin: str
    destination: str
    item: str

    def column(self):
        return {(self.origin, self.item): -1, (self.destination, self.item): 1}


def _object(value, allowed, name):
    if not isinstance(value, dict):
        raise ValueError(f"{name} must be an object")
    if extra := value.keys() - set(allowed):
        raise ValueError(f"unknown {name} fields: {sorted(extra)}")


def _number(value, field):
    try:
        result = F(str(value))
    except (ValueError, ZeroDivisionError) as e:
        raise ValueError(f"{field} requires a nonnegative number") from e
    if result < 0:
        raise ValueError(f"{field} cannot be negative")
    return result


def _capacity(data, item):
    row, rocket = data["cargo"][item], data["rocket"]
    return min(rocket["weight"] // row["weight"], rocket["slots"] * row["stack"])


def payload(item):
    """One rocket of one item, subject to both payload mass and inventory slots."""
    data = catalog().data
    if item not in data["cargo"]:
        raise ValueError(f"expected a shippable solid item, got {item}")
    n = _capacity(data, item)
    if n < 1:
        raise ValueError(f"{item} exceeds the payload of a rocket")
    return n


def _sites(data):
    fields = {
        "per_min",
        "raw",
        "recipes",
        "buildings",
        "productivity_modules",
        "input_limits_s",
        "input_prices",
    }
    common = {"levels", "expected", "byproducts", "build_prices"}
    _object(data, common | {"sites", "routes", "objective"}, "network")
    sites = data.get("sites")
    if not isinstance(sites, dict) or not sites:
        raise ValueError("sites must map surfaces to local production constraints")
    jobs = {}
    plans = {}
    for surface, options in sorted(sites.items()):
        _object(options, fields, "site")
        attrs = {"per_min": {}, "raw": ()} | {k: data[k] for k in common if k in data} | options
        job = Job(surface=surface, **attrs).check(allow_empty=True)
        jobs[surface] = job
        plans[surface] = Plan(
            levels=job.levels,
            alternatives=job.recipes,
            buildings=job.buildings,
            raw=tuple(job.raw),
            surface=surface,
            productivity_modules=job.productivity_modules,
            expected=job.expected,
            byproducts=job.byproducts,
        )
    if not any(j.per_min for j in jobs.values()):
        raise ValueError("at least one surface needs a per_min target")
    return jobs, plans


def _routes(data, plans):
    routes = data.get("routes", [])
    if not isinstance(routes, list):
        raise ValueError("routes must be a list")
    cargo = {}
    limits = {}
    times = {}
    for row in routes:
        _object(row, {"from", "to", "items", "launches_per_min", "travel_s"}, "route")
        a, b = row.get("from"), row.get("to")
        if not (isinstance(a, str) and isinstance(b, str) and a in plans and b in plans and a != b):
            raise ValueError("route needs two different surfaces from sites")
        if (a, b) in limits:
            raise ValueError(f"duplicate route {a} to {b}")
        rules = plans[a].rules
        items = row.get("items", "auto")
        automatic = items == "auto"
        if automatic:
            items = rules.data["cargo"].keys() & (rules.materials - rules.fluids)
        elif not isinstance(items, list) or not items or any(not isinstance(k, str) for k in items):
            raise ValueError("route items must be auto or a nonempty list")
        duration = _number(row.get("travel_s", 0), "travel_s")
        limit = None
        if "launches_per_min" in row:
            if a == "space-platform":
                raise ValueError("rocket launch limits do not apply to orbital drops")
            limit = _number(row["launches_per_min"], "launches_per_min") / 60
        limits[a, b] = limit
        times[a, b] = duration
        for k in sorted(items):
            if k not in rules.materials or k in rules.fluids:
                raise ValueError(f"expected a shippable solid item, got {k}")
            arc = Shipment(a, b, k)
            if arc in cargo:
                raise ValueError(f"duplicate cargo {k} from {a} to {b}")
            life = rules.data["spoil_ticks"].get(k)
            if life and ceil(duration * 60) >= life:
                if automatic:
                    continue
                raise ValueError(f"{k} spoils before arrival on {b} even at full freshness")
            if automatic and a != "space-platform" and _capacity(rules.data, k) == 0:
                continue
            cargo[arc] = None if a == "space-platform" else payload(k)
    return cargo, limits, times


def _active(plans, cargo, demands):
    """Trace demand through both local conversions and permitted routes."""
    raw = {(site, k) for site, p in plans.items() for k in p.raw}
    terminals = {(site, k) for site, p in plans.items() for k in p.raw_terminals()}
    columns = {
        (site, r): {(site, k): q for k, q in col.items()}
        for site, p in plans.items()
        for r, col in allowed_columns(p).items()
    }
    columns.update({leg: leg.column() for leg in cargo})
    columns = _viable(_remove_inverse_pairs(columns, raw | demands.keys()), raw)
    supply = defaultdict(list)
    for key, col in columns.items():
        for k, q in col.items():
            if q > 0:
                supply[k].append(key)
    active = set()
    visited = set()
    todo = list(demands)
    while todo:
        item = todo.pop()
        if item in visited:
            continue
        visited.add(item)
        if not supply[item] and item not in raw:
            raise ValueError(f"no local or shipping route for {item[1]} on {item[0]}")
        for key in supply[item]:
            if key in active or (item in terminals and not isinstance(key, Shipment)):
                continue
            active.add(key)
            todo.extend(k for k, q in columns[key].items() if q < 0)
    selected = {key: col for key, col in columns.items() if key in active}
    extra = list(_recovery_routes(columns, selected, demands, raw))
    while extra:
        key = extra.pop()
        if key in selected:
            continue
        selected[key] = columns[key]
        for k, q in columns[key].items():
            if q < 0 and k not in terminals:
                extra.extend(supply[k])
    return {key: col for key, col in columns.items() if key in selected}


@dataclass
class Allocation:
    """Columns used to reconstruct per-site production and cargo from solver values."""

    purchased: dict = field(default_factory=dict)
    operations: dict = field(default_factory=dict)
    transfers: dict = field(default_factory=dict)
    exports: dict = field(default_factory=dict)
    primary: dict = field(default_factory=dict)


@dataclass
class Routes:
    cargo: dict
    limits: dict
    times: dict


def solve(data):
    """Compile the sparse flow model, minimize its primary cost and recover local jobs."""
    jobs, plans = _sites(data)
    objective = data.get("objective", "launches")
    if objective not in ("launches", "inputs", "machines", "cost", "area"):
        raise ValueError("network objective must be launches, inputs, machines, area or cost")
    routes = Routes(*_routes(data, plans))
    demands = {(s, k): q for s, j in jobs.items() for k, q in j.rates.items()}
    active = _active(plans, routes.cargo, demands)

    program = Program()
    balance = defaultdict(dict)
    groups = defaultdict(list)
    capacity = defaultdict(dict)
    columns = Allocation()
    joint = set()

    for key, col in active.items():
        if isinstance(key, Shipment):
            units = routes.cargo[key]
            factor = F(1, units) if units else F()
            j = columns.transfers[key] = program.variable(float(factor) + 1e-6)
            if units:
                capacity[key.origin, key.destination][j] = factor
                if objective == "launches":
                    columns.primary[j] = factor
            for material, q in col.items():
                balance[material][j] = q
            continue
        site, recipe = key
        plan = plans[site]
        outputs = plan.rules.recipes[recipe]["outputs"]
        if plan.byproducts and len(outputs) > 1:
            joint.update((site, k) for k in outputs)
        for setup, net, speed, price in variants(
            plan, recipe, plan.nominal_towers, objective, jobs[site].build_prices, enumerate_all=True
        ):
            j = columns.operations[site, setup] = program.variable(1 / float(speed) + 1e-6)
            groups[key].append(j)
            if objective in ("cost", "machines", "area"):
                columns.primary[j] = F(str(price)) / speed
            for item, q in net.items():
                if q:
                    balance[site, item][j] = q

    for site, job in jobs.items():
        for item in job.raw:
            if (site, item) not in balance and (site, item) not in demands:
                continue
            price = F(str(job.input_prices.get(item, RAW_WEIGHTS.get(item, 1))))
            cap = F(str(job.input_limits_s[item])) if item in job.input_limits_s else inf
            j = columns.purchased[site, item] = program.variable(price + F(1, 10**6), cap=cap)
            balance[site, item][j] = 1
            if objective == "inputs":
                columns.primary[j] = price
    for key in sorted(joint & balance.keys()):
        j = columns.exports[key] = program.variable(1e-4)
        balance[key][j] = -1
    for key in demands:
        if key not in balance:
            raise ValueError(f"no supplier for {key[1]} on {key[0]}")
    for key, terms in balance.items():
        target = demands.get(key, 0)
        program.rows.append((terms, target, target))
    for key, terms in capacity.items():
        if routes.limits[key] is not None:
            program.rows.append((terms, 0, routes.limits[key]))
    rates, _, _ = program.minimize(groups.values(), columns.primary)
    return _report(jobs, plans, objective, routes, columns, rates)


def _site_job(plan):
    """Freeze selected local mechanisms and certify the single-site job by solving it again."""
    issues = list(limitations(plan))
    if not plan.runs:
        return None, issues
    if not plan.targets:
        issues.append("site has no net product outlet")
    if issues:
        return None, issues
    job = Job(
        surface=plan.surface,
        per_min={k: str(60 * v) for k, v in plan.targets.items()},
        raw=tuple(sorted(plan.inputs)),
        byproducts=bool(plan.surplus),
        levels=plan.levels,
        buildings={r: plan.building(r) for r in plan.runs},
        productivity_modules={r: plan.modules(r) for r in plan.runs},
        recipes={k: v[0] for k, v in plan.providers.items() if len(v) == 1},
    )
    if any(plan.mixed_solid(item) for item in plan.providers):
        # Rebuild the split from exact local supply budgets, including imports.
        job.planner = "auto"
        job.objective = "inputs"
        job.input_limits_s = {k: str(v) for k, v in plan.inputs.items()}
    try:
        replay, _ = job.plan()
    except ValueError as exc:
        return None, [str(exc)]
    if plan.runs != replay.runs or plan.inputs != replay.inputs or plan.surplus != replay.surplus:
        return None, ["local planning did not reproduce the joint recipe rates"]
    return job.goals(), []


def _startup(plans, purchased, shipments):
    """Only cargo reachable at its source can enable the first craft at the receiving site."""
    available = {s: p.available(purchased[s]) for s, p in plans.items()}
    while True:
        added = set()
        for shipment in shipments:
            a, b, item = shipment["origin"], shipment["destination"], shipment["item"]
            if item in available[a] and item not in available[b]:
                available[b].add(item)
                added.add(b)
        if not added:
            break
        for site in added:
            available[site] = plans[site].available(available[site])
    return {s: blocked for s, p in plans.items() if (blocked := p.startup(available[s]))}


def _report(jobs, plans, objective, routes, columns, rates):
    incoming = defaultdict(lambda: defaultdict(F))
    outgoing = defaultdict(lambda: defaultdict(F))
    local = defaultdict(dict)
    runs = defaultdict(dict)
    launches = defaultdict(F)
    loads = []
    for (site, k), j in columns.purchased.items():
        if rates[j]:
            local[site][k] = rates[j]
    for (site, k), j in columns.exports.items():
        if rates[j]:
            plans[site].surplus[k] = rates[j]
    for (site, setup), j in columns.operations.items():
        if not rates[j]:
            continue
        p = plans[site]
        p.buildings = p.buildings | {setup.recipe: setup.building}
        p.productivity_modules = p.productivity_modules | {setup.recipe: setup.prod}
        runs[site][setup.recipe] = rates[j]
    for leg, j in sorted(columns.transfers.items()):
        if not rates[j]:
            continue
        a, b, k = leg.origin, leg.destination, leg.item
        incoming[b][k] += rates[j]
        outgoing[a][k] += rates[j]
        n = routes.cargo[leg]
        launch = rates[j] / n if n else F()
        launches[a, b] += launch
        row = dict(
            origin=a,
            destination=b,
            item=k,
            travel_s=float(routes.times[a, b]),
            travel_ticks=ceil(60 * routes.times[a, b]),
            per_min=float(rates[j] * 60),
            exact_per_min=str(rates[j] * 60),
            per_launch=n,
            launches_per_min=float(launch * 60),
        )
        if lifetime := plans[a].rules.data["spoil_ticks"].get(k):
            row["max_remaining_freshness"] = 1 - row["travel_ticks"] / lifetime
        loads.append(row)
    sites = {}
    for site, p in plans.items():
        net = defaultdict(F, jobs[site].rates)
        for k, q in outgoing[site].items():
            net[k] += q
        for src in (incoming[site], local[site]):
            for k, q in src.items():
                net[k] -= q
        p.targets = {k: q for k, q in net.items() if q > 0}
        inputs = {k: -q for k, q in net.items() if q < 0}
        p.raw = tuple(inputs)
        p.install(runs[site], inputs)
        p.check()
        job, issues = _site_job(p)
        sites[site] = dict(
            demand_s=_float(jobs[site].rates),
            purchased_s=_float(local[site]),
            imports_s=_float(incoming[site]),
            exports_s=_float(outgoing[site]),
            production=p.summary(),
            layout_limitations=issues,
            job=job,
        )
    return dict(
        objective=objective,
        value=float(sum(q * rates[i] for i, q in columns.primary.items())),
        engine="HiGHS LP",
        version=catalog().data["version"],
        variants=len(columns.operations),
        launches_per_min=float(60 * sum(launches.values())),
        shipments=loads,
        startup_blocked=_startup(plans, local, loads),
        routes=[
            dict(
                origin=a,
                destination=b,
                eligible_items=sum((arc.origin, arc.destination) == (a, b) for arc in routes.cargo),
                launches_per_min=float(60 * launches[a, b]),
                limit_per_min=float(60 * v) if v is not None else None,
            )
            for (a, b), v in sorted(routes.limits.items())
        ],
        sites=sites,
    )


def _float(values):
    return {k: float(q) for k, q in values.items()}
