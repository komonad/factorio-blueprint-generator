"""Small translations around a binding manufacturing-capacity cut."""

from collections import Counter
from copy import copy

from fbg.board import Board, move
from fbg.placement.beacons import candidates, demands, headroom
from fbg.placement.floorplan import append


def escapes(c):
    occupied = set(c.board.occ) | c.board.reserved
    for side, pins in ((-1, c.inputs), (1, c.outputs)):
        occupied.update(move(t.pin.at(), t.pin.d, side) for t in pins)
    return occupied


def shifts(points, graph, width, height, targets):
    """Minimize local supply loss before using free area to open new beacon sites."""
    trial = list(points)
    for index in targets:
        focus = next((row for row in trial if row[0].index == index), None)
        if not focus:
            continue
        c, x, y, _, _ = focus
        a, t, r, z = c.bounds()
        rect = x + a, y + t, x + r, y + z

        def distance(row):
            other, u, v, _, _ = row
            x_min, h, w, k = other.bounds()
            return max(0, x_min + u - rect[2], rect[0] - w - u, h + v - rect[3], rect[1] - k - v)

        nearby = [row for row in trial if distance(row) <= 12]
        local = copy(graph)
        local.cells = [row[0] for row in nearby]
        blocked = Counter()
        masks = {}
        for other, u, v, _, _ in trial:
            pads = {(u + i, v + j) for i, j in escapes(other)}
            blocked.update(pads)
            masks[other.index] = pads
        board = Board()
        for other, u, v, _, _ in nearby:
            append(board, other, u, v)
        groups = demands(local, board)
        if not any(d.cell == index for d in groups):
            continue
        board.occ = {}
        board.reserved = set()

        def objective(pads, dx, dy):
            # Machines shared between throughput constraints have one physical position.
            translated = {id(e): e for d in groups if d.cell == moving for e in d.machines}
            for e in translated.values():
                e["position"]["x"] += dx
                e["position"]["y"] += dy
            try:
                cover = candidates(groups, board, (0, 0, width, height), pads)
                rows = headroom(groups, cover)
                deficit = sum(max(0, 1 - v["ratio"]) for v in rows)
                tight = sum(max(0, 1.075 - v["ratio"]) for v in rows)
                space = sum(
                    1 + 0.35 * (len(links) > 1)
                    for links in cover.values()
                    if any(groups[i].cell == index for i, _ in links)
                )
                return round(deficit, 5), round(tight, 5), 4 * (abs(dx) + abs(dy)) - space
            finally:
                for e in translated.values():
                    e["position"]["x"] -= dx
                    e["position"]["y"] -= dy

        area = {
            (i, j) for i in range(rect[0] - 18, rect[2] + 18) for j in range(rect[1] - 18, rect[3] + 18)
        }
        fixed = area & blocked.keys()
        moving = index
        best = objective(fixed, 0, 0)
        change = None
        for other, u, v, _, _ in sorted(nearby, key=lambda row: (row[0].index != index, distance(row)))[:6]:
            moving = other.index
            cells = masks[moving]
            free = {p for p in cells if blocked[p] == 1}
            static = fixed - free
            for dx, dy in ((0, -1), (0, 1), (-1, 0), (1, 0), (0, -2), (0, 2), (-2, 0), (2, 0)):
                moved = {(i + dx, j + dy) for i, j in cells}
                if any(
                    not (1 <= i < width - 1 and 0 <= j < height) or (i, j) in blocked and (i, j) not in free
                    for i, j in moved
                ):
                    continue
                score = objective(static | moved, dx, dy)
                if score < best:
                    best = score
                    change = moving, dx, dy
        if change:
            key, dx, dy = change
            trial = [
                (q, a + dx, t + dy, cx + dx, cy + dy) if q.index == key else (q, a, t, cx, cy)
                for q, a, t, cx, cy in trial
            ]
    return trial
