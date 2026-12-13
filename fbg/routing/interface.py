"""Left-edge interval packing for homogeneous loader banks and fluid sources."""

from collections import defaultdict
from statistics import median

from fbg.board import FLUID, LOAD, tiles


def bank_positions(items, fluids, height, *, spread=1.0, penalties=None):
    """Assign a contiguous interval to each item and a separated tile to each liquid.

    For a fixed bank start, sorting by target row minimizes unweighted L1 travel.
    The subset recurrence places the next interval or skips a free tile.
    """
    grouped = defaultdict(list)
    for k, p in items:
        grouped[k].append(p)
    groups = []
    for k, points in sorted(grouped.items()):
        ordered = sorted(points, key=lambda v: (v[1], v[0]))
        groups.append((k, False, len(ordered), ordered))
    for k, points in sorted(fluids.items()):
        groups.append((k, True, 1, list(points)))
    if not groups:
        return {}
    groups.sort(key=lambda g: median(y for x, y in g[3]))
    # With many input types, keep their median order and optimize all starts.
    n = len(groups)
    sequential = n > 10
    limit = n if sequential else (1 << n) - 1
    prices = []
    for k, fluid, width, points in groups:
        targets = tuple((x, y - i) for i, (x, y) in enumerate(points))
        if fluid:
            center = median(y for _, y in points)
            prices.append([0.7 * abs(i - center) for i in range(height)])
        else:
            prices.append(
                [
                    sum(abs(i - y) * (1 + spread * 12 / max(2, x)) for x, y in targets)
                    for i in range(height - width + 1)
                ]
            )
    if penalties:
        for (k, fluid, width, points), row in zip(groups, prices, strict=True):
            for start in range(len(row)):
                row[start] += penalties.get((k, start), 0)
    # The last bit of state remembers whether the preceding tile has a pipe.
    states = [{} for _ in range(height + 1)]
    states[0][0, False] = (0, ())

    def update(y, key, value):
        best = states[y].get(key)
        if best is None or value[0] < best[0]:
            states[y][key] = value

    for y in range(height):
        for (mask, wet), (score, path) in states[y].items():
            update(y + 1, (mask, False), (score, path))
            if mask == limit:
                continue
            choices = (mask,) if sequential else (i for i in range(n) if not (mask >> i) & 1)
            for i in choices:
                k, fluid, width, _ = groups[i]
                if (fluid and wet) or y + width > height:
                    continue
                nxt = mask + 1 if sequential else mask | (1 << i)
                update(y + width, (nxt, fluid), (score + prices[i][y], path + ((k, y),)))
    answer = min(
        (v for (mask, w), v in states[-1].items() if mask == limit), key=lambda pair: pair[0], default=None
    )
    if answer is None:
        raise ValueError("not enough left-edge space for loader banks")
    return dict(answer[1])


def check_edge(entities):
    from fbg.board import E, footprint

    left, _, stop, _ = footprint(pt for e in entities for pt in tiles(e))
    right = stop - 1
    has_sinks = any(e["name"] == LOAD and e.get("type") == "input" for e in entities)
    for e in entities:
        xs = {x for x, y in tiles(e)}
        output = e["name"] == LOAD and e.get("type") == "input"
        source = e["name"] == FLUID or (e["name"] == LOAD and e.get("type") == "output")
        if (left in xs) != source:
            raise ValueError(f"invalid inlet edge: {e['name']} at {e['position']}")
        if has_sinks and (right in xs) != output:
            raise ValueError(f"invalid outlet edge: {e['name']} at {e['position']}")
        if e["name"] == LOAD and e.get("direction", 0) != E:
            raise ValueError("inlet and outlet loaders must face east")
    return left


def check_banks(inputs):
    groups = defaultdict(list)
    for t in inputs:
        if t["kind"] != "item":
            continue
        if t["a"] != t["b"]:
            raise ValueError("mixed filters in an input bank")
        groups[t["a"]].append(t["position"]["y"])
    out = {}
    for name, ys in sorted(groups.items()):
        start = min(ys)
        if sorted(ys) != [start + i for i in range(len(ys))]:
            raise ValueError(f"noncontiguous input bank for {name}: {sorted(ys)}")
        out[name] = dict(first_y=start, last_y=max(ys), count=len(ys))
    return out
