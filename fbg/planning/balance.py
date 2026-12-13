"""Stoichiometric columns and exact reconstruction of feasible steady-state rates."""

from __future__ import annotations

from collections import defaultdict
from dataclasses import dataclass
from fractions import Fraction as F


def column(plan, name):
    """One execution can consume and produce the same material."""
    recipe = plan.rules.recipes[name]
    net = {k: -F(v) for k, v in plan.ingredients(name).items()}
    for item in recipe["outputs"]:
        net[item] = net.get(item, 0) + plan.output(name, item)
    return {k: v for k, v in net.items() if v}


def _viable(columns, raw):
    # A closed component can have a steady state even when it needs priming.
    # Eliminate only demands that have no producer left anywhere in the component.
    active = columns
    while True:
        possible = set(raw)
        for net in active.values():
            possible.update(k for k, amount in net.items() if amount > 0)
        keep = {r: net for r, net in active.items() if net.keys() <= possible}
        if len(active) == len(keep):
            return active
        active = keep


def _remove_inverse_pairs(columns, boundaries):
    """A closed two-recipe conversion cannot contribute any net flow.

    When an internal material appears in exactly two opposite columns,
    balancing that material cancels the entire pair, including co-products.
    """
    incident = defaultdict(list)
    for name, col in columns.items():
        for item in col.keys() - boundaries:
            incident[item].append(name)
    drop = set()
    for item, names in incident.items():
        if len(names) != 2:
            continue
        a, b = (columns[r] for r in names)
        if (
            a.keys() == b.keys()
            and a[item] * b[item] < 0
            and all(a[k] * b[item] == b[k] * a[item] for k in a)
        ):
            drop.update(names)
    return {r: col for r, col in columns.items() if r not in drop}


def _reachable(columns, raw):
    possible = set(raw)
    while True:
        count = len(possible)
        for net in columns.values():
            if all(q > 0 or k in possible for k, q in net.items()):
                possible.update(net)
        if len(possible) == count:
            return possible


def _explain(plan, item):
    options = []
    for name, recipe in plan.rules.data["recipes"].items():
        if item not in recipe["outputs"] or recipe.get("hidden"):
            continue
        if name in plan.rules.excluded:
            options.append(plan.rules.explain(name))
        else:
            options.append(f"{name} needs {', '.join(recipe['inputs'])}")
    return f"no available route to {item}" + (" (" + " | ".join(options) + ")" if options else "")


def _recovery_routes(columns, selected, targets, raw):
    """Find conversions that turn otherwise stranded co-products into external feed."""
    consumed = {k for net in selected.values() for k, q in net.items() if q < 0}
    surplus = {k for net in selected.values() for k, q in net.items() if q > 0} - consumed - set(targets)
    if not surplus:
        return set()
    # A useful conversion must both use a co-product and reach a material
    # which the factory would otherwise import.
    available = set(surplus)
    candidates = {}
    changed = True
    while changed:
        changed = False
        for name, net in columns.items():
            if name in selected or name in candidates:
                continue
            if any(q < 0 and k in available for k, q in net.items()):
                candidates[name] = net
                available.update(k for k, q in net.items() if q > 0)
                changed = True
    wanted = set(raw) & consumed
    result = set()
    changed = True
    while changed:
        changed = False
        for name, net in candidates.items():
            if name not in result and any(q > 0 and k in wanted for k, q in net.items()):
                result.add(name)
                wanted.update(k for k, q in net.items() if q < 0)
                changed = True
    return result


@dataclass
class System:
    columns: dict
    balances: dict
    raw: tuple


def allowed_columns(plan):
    """Apply local recipe and equipment restrictions before tracing material demand."""
    rules = plan.rules
    for item, r in plan.alternatives.items():
        if r not in rules.recipes:
            raise ValueError(rules.explain(r))
        if column(plan, r).get(item, 0) <= 0:
            raise ValueError(f"{r} does not supply a net output of {item}")
    for r in plan.productivity_modules:
        if r not in rules.recipes:
            raise ValueError(rules.explain(r))
        plan.modules(r)
    for r, machine in plan.buildings.items():
        rules.check_machine(r, machine)
    columns = {}
    for r in rules.recipes:
        net = column(plan, r)
        if any(q > 0 and plan.alternatives.get(item, r) != r for item, q in net.items()):
            continue
        columns[r] = net
    return columns


def system(plan, *, fixed, oil=None):
    """Restrict the balance to possible net suppliers of the requested products."""
    columns = _remove_inverse_pairs(allowed_columns(plan), set(plan.raw) | plan.targets.keys())
    columns = _viable(columns, plan.raw)
    ready = _reachable(columns, plan.raw)
    supply = defaultdict(list)
    for r, net in columns.items():
        if fixed and any(q < 0 and k not in ready for k, q in net.items()):
            continue
        for k, q in net.items():
            if q > 0:
                supply[k].append(r)

    selected = {}
    pending = list(reversed(plan.targets))
    seen = set(plan.raw)
    while pending:
        item = pending.pop()
        if item in seen:
            continue
        seen.add(item)
        options = supply[item]
        if not options:
            raise ValueError(_explain(plan, item))
        if fixed:
            primary = [r for r in options if r.startswith("casting-") or r == item]
            if primary:
                options = primary[:1]
        for name in options:
            if name not in selected:
                selected[name] = columns[name]
                pending.extend(k for k, q in reversed(columns[name].items()) if q < 0)
    # A raw material is still a potential destination for recovered fluid.
    # Resolve any extra inputs to the conversion before building the rows.
    if routes := _recovery_routes(columns, selected, plan.targets, plan.raw):
        todo = sorted(routes, reverse=True)
        while todo:
            name = todo.pop()
            if name in selected:
                continue
            selected[name] = columns[name]
            for k, q in columns[name].items():
                if q < 0 and k not in seen:
                    seen.add(k)
                    todo.extend(supply[k])
    # Oil fractions share a refinery. The endpoint preference applies only
    # when both the corresponding processing and cracking routes are present.
    if "advanced-oil-processing" in selected:
        if oil == "crude" and "light-oil-cracking" in selected:
            selected.pop("basic-oil-processing", None)
        elif oil == "water" and "basic-oil-processing" in selected:
            selected.pop("heavy-oil-cracking", None)
    balances = defaultdict(dict)
    for name, net in selected.items():
        for item, value in net.items():
            balances[item][name] = value
    for item in plan.targets:
        if item not in balances:
            raise ValueError(_explain(plan, item))
    inputs = tuple(k for k in balances if k in plan.raw)
    return System(selected, dict(balances), inputs)


def eliminate(equations, keys, approximate=None):
    """Sparse rational elimination. Only free variables need a numerical estimate."""
    pivots = {}
    for terms, value in equations:
        row = {k: F(q) for k, q in terms.items() if k in keys and q}
        rhs = F(value)
        while row:
            first = next((k for k in row if k in pivots), next(iter(row)))
            scale = row.pop(first)
            if first not in pivots:
                pivots[first] = ({k: q / scale for k, q in row.items()}, rhs / scale)
                break
            coeffs, old = pivots[first]
            rhs -= old * scale
            for k, q in coeffs.items():
                updated = row.get(k, 0) - scale * q
                if updated:
                    row[k] = updated
                else:
                    row.pop(k, None)
        else:
            if rhs:
                raise ValueError("no exact material balance, check inputs and co-product outlets")
    free = set(keys) - pivots.keys()
    if free and approximate is None:
        return None
    result = {k: F(float(approximate[k])).limit_denominator(10**9) for k in free}
    for k, (terms, rhs) in reversed(pivots.items()):
        result[k] = rhs - sum(v * result[t] for t, v in terms.items())
    if any(q < 0 for q in result.values()):
        raise ValueError("material balance would require a negative rate, check co-product outlets")
    return result


def reconstruct(plan, model, *, approximate=None, inputs=None, limits=None, exports=()):
    eq = [
        (terms, plan.targets.get(k, 0))
        for k, terms in model.balances.items()
        if k not in model.raw and k not in exports
    ]
    if approximate is not None:
        # Retain tight bounds when a numerical solution mixes several suppliers.
        for k in model.raw:
            if k in exports:
                continue
            if inputs[k] < 1e-9:
                eq.append((model.balances[k], 0))
            elif k in (limits or {}) and abs(inputs[k] - float(limits[k])) < 1e-8:
                eq.append((model.balances[k], -F(str(limits[k]))))
    keys = model.columns.keys() if approximate is None else approximate.keys()
    runs = eliminate(eq, keys, approximate)
    if runs is None:
        return False
    external = {}
    for k in exports:
        surplus = sum(q * runs.get(r, 0) for r, q in model.balances[k].items()) - plan.targets.get(k, 0)
        if surplus <= 0:
            raise ArithmeticError(f"inconsistent surplus flow for {k}")
        plan.surplus[k] = surplus
    for k in model.raw:
        if k in exports:
            continue
        amount = -sum((q * runs.get(r, 0) for r, q in model.balances[k].items()), F())
        if amount < 0:
            raise ValueError(f"unconsumed co-product {k}: {-amount}/s")
        if amount:
            external[k] = amount
    plan.install({r: runs[r] for r in model.columns if runs.get(r)}, external)
    plan.check()
    return True


def fixed_balance(plan, oil):
    if oil not in ("water", "crude", None):
        raise ValueError(f"unknown oil route {oil!r}")
    if plan.byproducts:
        from fbg.planning.optimizer import optimize

        optimize(plan, system(plan, fixed=True, oil=oil), integer=False)
        return
    try:
        model = system(plan, fixed=True, oil=oil)
        if reconstruct(plan, model):
            return
    except ValueError as exc:
        # A preferred single supplier may lack inputs or leave a co-product.
        # Keep explicit recipe constraints when trying all available suppliers.
        model = system(plan, fixed=False, oil=oil)
        try:
            if reconstruct(plan, model):
                return
        except ValueError:
            raise exc
    from fbg.planning.optimizer import optimize

    optimize(plan, model, integer=False)
