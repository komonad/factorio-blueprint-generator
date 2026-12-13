"""Geometric diagnostics measured on the entire blueprint, including staggered beacon rows."""

from collections import Counter, defaultdict
from math import floor

from fbg.planning.model import MACH


def overlaps(towers, minimum=6):
    """Rows with overlapping coverage in x, including shifted anchors and one-tile gaps."""
    lines = defaultdict(list)
    for x, y in towers:
        lines[y].append(x)

    def ranges(xs):
        start = last = None
        for x in sorted(xs):
            if start is None or x - last > 4:
                if start is not None and last > start:
                    yield start - 1, last + 2
                start = x
            last = x
        if last is not None and last > start:
            yield start - 1, last + 2

    segments = {y: list(ranges(xs)) for y, xs in lines.items()}
    for y in sorted(segments):
        for v in range(y + 3, y + 6):
            for x1, x2 in segments[y]:
                for x3, x4 in segments.get(v, []):
                    start = max(x1, x3)
                    end = min(x2, x4)
                    if end - start >= minimum:
                        yield (start, y - 1, end, v + 2)


def tower_metrics(contacts):
    counts = Counter()
    across_rows = across_columns = 0
    for vectors in contacts.values():
        counts[len(vectors)] += 1
        if vectors:
            xs, ys = zip(*vectors)
            across_rows += int(min(ys) <= -3 and max(ys) >= 3)
            across_columns += int(min(xs) <= -3 and max(xs) >= 3)
    return dict(
        across_rows=across_rows,
        across_columns=across_columns,
        coverage=sum(k * n for k, n in counts.items()) / max(1, len(contacts)),
        tower_usage=dict(sorted(counts.items())),
    )


def measured_towers(machines, total=None):
    links = defaultdict(list)
    for e in machines:
        x, y = e["position"]["x"], e["position"]["y"]
        for u, v in e["towers"]:
            links[u, v].append((x - u, y - v))
    report = tower_metrics(links)
    if total is not None:
        if total < len(links):
            raise ValueError("more active beacons than installed beacons")
        if total > len(links):
            report["tower_usage"][0] = total - len(links)
            report["coverage"] = sum(map(len, links.values())) / total
    return report


def analysis(b, g=None):
    towers = set()
    machine = []
    arm_rows = set()
    for e in b.entities:
        x, y = e["position"]["x"], e["position"]["y"]
        if e["name"] == "beacon":
            towers.add((floor(x), floor(y)))
        if e["name"] in MACH:
            machine.append((x, y, MACH[e["name"]]["size"] / 2 + 4))
        if e["name"].endswith("inserter") and e.get("direction", 0) % 8 == 0:
            arm_rows.add((floor(x), floor(y)))
    contacts = {
        (u, v): [
            (x - u - 0.5, y - v - 0.5)
            for x, y, r in machine
            if max(abs(u + 0.5 - x), abs(v + 0.5 - y)) <= r
        ]
        for u, v in sorted(towers)
    }
    doubles = list(overlaps(towers))
    channels = []
    for a, z in sorted(set(v for k, v in b.jumps.items() if k[-1] != "pipe" and k[-2] == 4)):
        if any((x, a[1]) in arm_rows for x in range(min(a[0], z[0]) + 1, max(a[0], z[0]))):
            channels.append((a, z))
    return dict(
        parallel=doubles,
        parallel_columns=sum(u - x for x, y, u, v in doubles),
        **tower_metrics(contacts),
        hand_tunnels=channels,
    )
