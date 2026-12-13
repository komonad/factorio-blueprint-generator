"""One criterion for individual outlets, replica arrays and continuous samples."""

from math import isclose, isfinite

from fbg.planning.model import FLUIDS, belt_rate


def valid_samples(item, data, count):
    if len(data) != count:
        return False
    if item in FLUIDS:
        return all(type(v) in (int, float) and isfinite(v) and v >= 0 for v in data)
    return all(type(v) is int and v >= 0 for v in data)


def check_totals(out, warmup, seconds):
    data = out["series"][warmup:]
    item = out.get("name")
    total = out["total"]
    if not valid_samples(item, data, seconds):
        raise ValueError("inconsistent measurement samples")
    if item in FLUIDS:
        stock = out.get("inventory", {})
        start, end = stock.get("start"), stock.get("end")
        if (
            out["lanes"]
            or not valid_samples(item, [start, end, out.get("produced")], 3)
            or not isclose(sum(data), total, rel_tol=1e-10, abs_tol=1e-5)
            or not isclose(out["produced"] + start - end, total, rel_tol=1e-10, abs_tol=1e-5)
        ):
            raise ValueError("inconsistent fluid delivery and inventory")
    elif sum(data) != total or not valid_samples(item, out["lanes"], 2) or sum(out["lanes"]) != total:
        raise ValueError("inconsistent measurement counters")
    return data


def continuity(series, target, item):
    """Storage needed for a steady draw at one-second boundaries with a full initial buffer."""
    if not series or not valid_samples(item, series, len(series)) or not isfinite(target) or target <= 0:
        raise ValueError("invalid continuity samples or target")
    tolerance = 1e-6 if item in FLUIDS else 0
    gap = longest = short = 0
    drawdown = peak = 0.0
    for value in series:
        short += value + tolerance < target
        gap = gap + 1 if value <= tolerance else 0
        longest = max(gap, longest)
        # Excess supply can refill the buffer only up to its capacity.
        drawdown = max(0.0, drawdown + target - value)
        peak = max(peak, drawdown)
    return dict(
        minimum_s=min(series),
        maximum_s=max(series),
        short_seconds=short,
        longest_zero_s=longest,
        buffer_units=peak,
    )


def failures(data, target, strict=False, *, item=None):
    if item in FLUIDS:
        if not valid_samples(item, data, len(data)):
            raise ValueError("invalid fluid sample")
        if not data or not isfinite(target) or target <= 0:
            raise ValueError("fluid outlet samples require a positive target")
        return (
            sum(v + 1e-6 < target for v in data)
            if strict
            else int(sum(data) + 1e-6 * len(data) < target * len(data))
        )
    capacity = belt_rate(item)
    if not data or not 0 < target <= capacity:
        raise ValueError(f"outlet samples require a positive target up to {capacity}/s")
    if target == capacity:
        return sum(v != target for v in data)
    if strict:
        return sum(v < target for v in data)
    return int(sum(data) + 1e-8 < target * len(data))


def passed(data, lanes, target, strict=False, *, item=None):
    return failures(data, target, strict, item=item) == 0 and (
        item in FLUIDS or target != belt_rate(item) or list(lanes) == [target * len(data) / 2] * 2
    )


def buffer_failures(guards, checks, seconds):
    """Match each physical consumer to its sampled cache and input-slot counters."""
    if len(guards) != len(checks):
        raise ValueError("missing buffer samples")
    faults = []
    ticks = seconds * 60
    for assigned, observed in zip(guards, checks, strict=True):
        items = set(assigned["items"])
        counters = [observed[k] for k in ("empty_ticks", "lack_ticks")]
        if (
            observed["consumer"] != assigned["consumer"]
            or observed["ticks"] != ticks
            or not items
            or any(set(row) != items for row in counters)
        ):
            raise ValueError("inconsistent buffer samples")
        shortage = observed["shortage_ticks"]
        counts = [shortage, *(v for row in counters for v in row.values())]
        if any(type(n) is not int or not 0 <= n <= ticks for n in counts):
            raise ValueError("invalid buffer duration")
        if any(counts):
            faults.append(
                dict(
                    recipe=observed["recipe"],
                    consumer=assigned["consumer"],
                    shortage_ticks=shortage,
                    empty_ticks=observed["empty_ticks"],
                    missing=observed.get("missing") or observed["lack_ticks"],
                )
            )
    return faults


def meter_failures(specimen, observed, seconds, windows=1):
    """Check belt arrivals at each pulse gate, independently of machine inventory."""
    from fbg.solver.metering import BURST

    assigned = specimen.get("regulators", [])
    checks = observed.get("metered", [])
    if len(checks) != len(assigned):
        raise ValueError("missing supply regulator readings")
    faults = []
    for gate, row in zip(assigned, checks, strict=True):
        item = gate["item"]
        if (
            row["tile"] != gate["tile"]
            or row["a"] != item
            or row["ticks"] != seconds * 60
            or row["windows"] != windows
            or len(row["lanes"]) != 2
            or any(type(n) is not int or n < 0 for n in row["lanes"])
        ):
            raise ValueError("inconsistent supply regulator readings")
        # An observation boundary can cross a credit reset and two ticks of pending pulses.
        allowance = windows * (BURST + 2 * 2 * 4)
        amount = sum(row["lanes"])
        expected = gate["step"] * row["ticks"] / gate["cost"]
        full = any(t["name"] == item and t["rate"] == belt_rate(item) for t in specimen["sinks"])
        if amount > expected + allowance or (full and amount < expected - allowance):
            faults.append(
                dict(item=item, tile=gate["tile"], expected=expected, observed=amount, allowance=allowance)
            )
    return faults
