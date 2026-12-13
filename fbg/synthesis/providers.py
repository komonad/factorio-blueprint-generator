"""Assign downstream belt contacts to the production rates of competing recipes."""

from __future__ import annotations

from collections import defaultdict


def _whole(ports, capacities):
    """Try whole-port assignments first, keeping one witness per residual vector."""
    states = {capacities: ()}
    for port in ports:
        updated = {}
        for free, assignments in states.items():
            for i, available in enumerate(free):
                if available < port.rate:
                    continue
                rest = free[:i] + (available - port.rate,) + free[i + 1 :]
                updated.setdefault(rest, assignments + (i,))
                if len(updated) > 4096:
                    return None
        if not updated:
            return None
        states = updated
    return next(iter(states.values()))


def assign(ports, supplies, join):
    """Keep exact producer quotas. Divide a full belt into equal lanes before mixing."""
    if any(q <= 0 for q in supplies.values()) or sum(t.rate for t in ports) != sum(supplies.values()):
        raise ValueError("solid supply differs from total pickup demand")
    # None denotes an external port. Keep tied local choices in recipe order.
    providers = sorted(supplies, key=lambda r: (r is None, r))
    result = defaultdict(list)
    ordered = sorted(ports, key=lambda t: -t.rate)
    whole = _whole(ordered, tuple(supplies[r] for r in providers))
    if whole is not None:
        for index, port in zip(whole, ordered, strict=True):
            result[providers[index]].append(port)
        return result

    remaining = supplies.copy()

    def fill(port):
        eligible = [r for r in providers if remaining[r] >= port.rate]
        if eligible:
            recipe = min(eligible, key=remaining.get)
            remaining[recipe] -= port.rate
            result[recipe].append(port)
            return
        if port.full:
            a, b = join(port, port.rate / 2)
            fill(a)
            fill(b)
            return
        # Every extra side load closes one producer's outstanding supply.
        recipe = max(providers, key=remaining.get)
        a, b = join(port, remaining[recipe])
        result[recipe].append(a)
        remaining[recipe] = 0
        fill(b)

    for port in ordered:
        fill(port)
    if any(remaining.values()):
        raise ValueError("unassigned production")
    return result
