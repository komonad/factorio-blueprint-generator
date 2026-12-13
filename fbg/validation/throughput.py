"""One criterion for individual outlets, replica arrays and continuous samples."""


def failures(data, target, strict=False):
    if not data or not 0 < target <= 240:
        raise ValueError("outlet samples require a positive target up to 240/s")
    if target == 240:
        return sum(v != target for v in data)
    if strict:
        return sum(v < target for v in data)
    return int(sum(data) + 1e-8 < target * len(data))


def passed(data, lanes, target, strict=False):
    return failures(data, target, strict) == 0 and (target != 240 or list(lanes) == [120 * len(data)] * 2)
