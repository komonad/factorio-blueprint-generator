"""One criterion for individual outlets, replica arrays and continuous samples."""

from fbg.planning.model import belt_rate


def failures(data, target, strict=False, *, item=None):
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
        target != belt_rate(item) or list(lanes) == [target * len(data) / 2] * 2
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
