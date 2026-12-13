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
