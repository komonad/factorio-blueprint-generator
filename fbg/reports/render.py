"""Plot the exact build grid of a serialized exchange string."""

from __future__ import annotations

import json
from pathlib import Path

from fbg.board import (
    FLUID,
    LOAD,
    POWER,
    V,
    decode,
    dimensions,
    footprint,
    is_outlet,
    tiles,
    underground_pairs,
)
from fbg.planning.model import MACH, REC, RULES
from fbg.planning.recipes import PACKS
from fbg.reports.labels import LABELS, SURFACES, caption

COLORS = dict(zip(PACKS, ("#ff686b", "#7cde83", "#ccdae4", "#49b5ff", "#cd89ff", "#ffde60")))
BY_TYPE = {
    "foundry": "#d78350",
    "assembling-machine-3": "#abc2ca",
    "centrifuge": "#a2bc6e",
    "biochamber": "#cee188",
    "cryogenic-plant": "#9cebf6",
    "electromagnetic-plant": "#5fc6a9",
    "electric-furnace": "#aa8997",
    "chemical-plant": "#9094e3",
    "oil-refinery": "#9094e3",
}
LEGEND = (
    ("组装机", "#abc2ca"),
    ("铸造厂", "#d78350"),
    ("电磁工厂", "#5fc6a9"),
    ("低温工厂", "#9cebf6"),
    ("生物室", "#cee188"),
    ("电炉", "#aa8997"),
    ("化工炼油", "#9094e3"),
    ("切配方", "#ee94bc"),
    ("运算器", "#fb86cf"),
    ("插件塔", "#3b5063"),
    ("机器人平台", "#a993ff"),
    ("供电", "#fdc05c"),
    ("传送带", "#479386"),
    ("管道", "#62b6e8"),
    ("热管", "#ee9137"),
    ("热源", "#ef5841"),
    ("避雷针", "#d8acff"),
    ("堆叠爪", "#f4c25e"),
    ("其他爪", "#a1d8b2"),
    ("分流器", "#94f7c9"),
)


def marks(text, machines=()):
    recipes = {(m["position"]["x"], m["position"]["y"]): m.get("recipe") for m in machines}
    entities = decode(text)["blueprint"]["entities"]
    x, y, r, b = footprint({pt for e in entities for pt in tiles(e)})
    data = []
    links = [
        [a - x + 0.5, b0 - y + 0.5, u - x + 0.5, v - y + 0.5, int(tier == "pipe")]
        for (a, b0), (u, v), tier in underground_pairs(entities)
    ]
    for e in entities:
        name = e["name"]
        d = e.get("direction", 0)
        w, h = dimensions(name, d)
        cx, cy = e["position"]["x"] - x, e["position"]["y"] - y
        recipe = e.get("recipe", "")
        if name in MACH and not recipe:
            recipe = recipes.get((cx + x, cy + y)) or ""
        if e.get("control_behavior", {}).get("set_recipe"):
            color = "#ee94bc"
            recipe = "recipe-switch"
        elif name in MACH:
            color = COLORS.get(recipe, BY_TYPE.get(name, "#abc2ca"))
        elif name == "roboport":
            color = "#a993ff"
        elif name == "beacon":
            color = "#3b5063"
        elif name in ("substation", POWER) or name.endswith("-electric-pole"):
            color = "#fdc05c"
        elif name in (FLUID, LOAD):
            color = "#ffffff"
        elif name == "steel-chest":
            color = "#f69a68"
        elif name in ("decider-combinator", "arithmetic-combinator"):
            color = "#fb86cf"
        elif name.endswith("inserter"):
            color = "#f4c25e" if name == "stack-inserter" else "#a1d8b2"
        elif name == "lightning-rod":
            color = "#d8acff"
        elif name in ("heat-interface", "heat-pipe"):
            color = "#ef5841" if name == "heat-interface" else "#ee9137"
        elif "pipe" in name or "valve" in name:
            color = "#62b6e8"
        elif name.startswith("express-"):
            color = "#8095cf"
        elif name.endswith("splitter"):
            color = "#94f7c9"
        else:
            color = "#479386"
        data.append(
            [
                cx,
                cy,
                w,
                h,
                d,
                name,
                recipe,
                color,
                "input" if is_outlet(e) else e.get("type", ""),
                e.get("quality", "normal"),
            ]
        )
    return r - x, b - y, data, links


def body_size(entities):
    from fbg.reports.metrics import INTERFACES

    bounds = [
        (x - w / 2, y - h / 2, x + w / 2, y + h / 2)
        for x, y, w, h, _, name, *_ in entities
        if name not in INTERFACES
    ]
    left, top, right, bottom = zip(*bounds)
    return int(max(right) - min(left)), int(max(bottom) - min(top)), len(bounds)


def spaced(centers, start, end, step):
    """Least-squares displacement with ordered, non-overlapping edge labels."""
    groups = []
    for i, cy in enumerate(centers):
        groups.append((cy - i * step, 1))
        while len(groups) > 1 and groups[-2][0] > groups[-1][0]:
            a, n = groups.pop()
            b, m = groups.pop()
            groups.append(((n * a + m * b) / (n + m), n + m))
    maximum = end - (len(centers) - 1) * step
    return [
        round(max(start, min(y, maximum)) + i * step)
        for i, y in enumerate(y for y, n in groups for _ in range(n))
    ]


def inlet_groups(inputs):
    """Coalesce adjacent identical lanes without obscuring separate feed points."""
    banks = []
    for port in sorted(inputs, key=lambda p: p["position"]["y"]):
        y = port["position"]["y"]
        if port["kind"] == "item":
            items = tuple(dict.fromkeys((port["a"], port["b"])))
        else:
            items = (port["filter"]["name"],)
        if banks and banks[-1][2] == items and banks[-1][1] + 1 == y:
            banks[-1][1] = y
        else:
            banks.append([y, y, items])

    def title(items, n):
        name = " + ".join(LABELS.get(k, k) for k in items)
        return name if n == 1 else f"{name} × {n}"

    return [(a, b, title(items, int(b - a) + 1)) for a, b, items in banks]


def fluids(case, bp):
    from fbg.routing.pipes import complete

    palette = (
        "#5dc6ff",
        "#e18ed5",
        "#8ce2be",
        "#ffc38b",
        "#a3a5ff",
        "#d3e888",
        "#ec9168",
        "#e98b9e",
        "#a1ddea",
    )
    assignments = complete(bp["entities"], case.get("pipe_assignments", []))
    colors = {k: palette[i % len(palette)] for i, k in enumerate(sorted(set(assignments.values())))}
    return assignments, colors


def draw(directory, scale=9):
    from functools import lru_cache

    from PIL import Image, ImageDraw, ImageFont

    @lru_cache
    def font(n, bold=False):
        for name in (
            "msyhbd.ttc" if bold else "msyh.ttc",
            "/System/Library/Fonts/PingFang.ttc",
            "NotoSansCJK-Bold.ttc" if bold else "NotoSansCJK-Regular.ttc",
            "DejaVuSans.ttf",
        ):
            try:
                return ImageFont.truetype(name, n)
            except OSError:
                pass
        return ImageFont.load_default()

    p = Path(directory)
    txt = (p / "blueprint.txt").read_text(encoding="utf-8").strip()
    report = json.loads((p / "validation.json").read_text(encoding="utf-8"))
    case = report["cases"][0]
    width, height, entities, links = marks(txt, case["machines"])
    bp = decode(txt)["blueprint"]
    pos = bp["entities"][0]["position"]
    xmin, ymin = pos["x"] - entities[0][0], pos["y"] - entities[0][1]
    banks = inlet_groups(case["inputs"])
    pipes, colors = fluids(case, bp)
    if len(colors) > 4:
        colors = {}
    s = max(
        scale, round(1300 / width), -(-len(case["outputs"]) * 66 // height), -(-len(banks) * 36 // height)
    )
    left = 104 + max((round(font(21, True).getlength(t)) for _, _, t in banks), default=0)
    top = 158
    right = left + width * s
    floor = top + height * s
    bg = "#0d1721"
    used_colors = {e[7] for e in entities}
    legend = [(t, c) for t, c in LEGEND if c in used_colors]
    if colors:
        legend = [(t, c) for t, c in legend if c != "#62b6e8"]
        legend.extend((LABELS.get(k, k), v) for k, v in colors.items())
    col_width = max([140] + [52 + round(font(21).getlength(t)) for t, c in legend])
    columns = max(1, min(len(legend), width * s // col_width))
    rows = (len(legend) + columns - 1) // columns
    if rows > 1:
        columns = (len(legend) + rows - 1) // rows
    products = {o["name"] for o in case["outputs"]}
    margin = max(232, 96 + max(round(font(23, True).getlength(LABELS.get(k, k))) for k in products))
    im = Image.new("RGB", (right + margin, floor + 58 + 44 * rows), bg)
    d = ImageDraw.Draw(im)

    def label(x, y, t, n, fill="#e7f0f6", anchor="lm", bold=False):
        d.text((x, y), t, font=font(n, bold), anchor=anchor, fill=fill)

    surface = case.get("surface", "nauvis")
    title = "六色科技包" if products == set(PACKS) else "自动化生产线"
    if len(products) == 1:
        product = next(iter(products))
        title = LABELS.get(product, product)
    label(left, 47, f"{SURFACES.get(surface, surface)}   /   {title}", 37, bold=True)
    w, h, n = body_size(entities)
    label(
        left,
        97,
        f"本体 {w} × {h}  ·  {w * h:,} 格  ·  {n:,} 实体  ·  {case['arms']} 机械臂  ·  {case['direct']} 直插  ·  含接口 {width} × {height}",
        22,
        "#adbfce",
    )
    label(right, 53, f"Factorio  {report['version']['base']}", 24, "#adbfce", "rm")
    label(right, 96, f"稳态测量   {report['seconds']:,} 秒", 22, "#8fdfbc", "rm")
    d.rectangle((left, top, right, floor), fill="#12212f", outline="#4b6879", width=2)

    def pt(x, y):
        return round(left + x * s), round(top + y * s)

    for i in range(0, width, 16):
        x, _ = pt(i, 0)
        d.line((x, top, x, floor), fill="#223648", width=1)
        label(x, top - 20, str(i), 16, "#8caabb", "mm")
    for i in range(16, height, 16):
        _, y = pt(0, i)
        d.line((left, y, right, y), fill="#223648", width=1)
        label(left - 8, y - 12, str(i), 15, "#8caabb", "rm")
    for x, y, u, v, ispipe in links:
        ink = colors.get(pipes.get((int(x + xmin), int(y + ymin))), "#2b5873") if ispipe else "#275051"
        d.line([pt(x, y), pt(u, v)], fill=ink, width=max(1, s // 7))
    for x, y, w, h, dir, name, recipe, color, kind, q in entities:
        cx, cy = pt(x, y)
        x1, y1 = pt(x - w / 2, y - h / 2)
        x2, y2 = pt(x + w / 2, y + h / 2)
        rect = (x1 + 1, y1 + 1, x2 - 1, y2 - 1)
        dx, dy = V[dir]
        if name in MACH:
            d.rounded_rectangle(rect, radius=s // 2, fill=color)
            if recipe:
                size = max(10, round(s * (1.47 if recipe in COLORS else 1.1)))
                text = caption(recipe, compact=s < 18)
                if font(12, True).getlength(text) > w * s - 6:
                    text = caption(recipe, compact=True)
                while size > 8 and font(size, True).getlength(text) > w * s - max(4, s // 2):
                    size -= 1
                label(cx, cy - 1, text, size, bg, "mm", True)
        elif name == "roboport":
            d.rounded_rectangle(rect, radius=s // 2, fill=color)
            label(cx, cy, "RP", max(s, 10), fill="#201940", anchor="mm", bold=True)
        elif name == "beacon":
            d.rounded_rectangle(rect, radius=s // 2, fill=color)
            d.ellipse(
                (cx - s * 0.7, cy - s * 0.7, cx + s * 0.7, cy + s * 0.7),
                outline="#678097",
                width=max(1, s // 6),
            )
            d.ellipse((cx - 1, cy - 1, cx + 1, cy + 1), fill="#99adc0")
        elif name.endswith("inserter"):
            d.ellipse(rect, fill=color)
            d.line((cx, cy, cx - dx * s * 0.74, cy - dy * s * 0.74), fill=color, width=max(2, s // 4))
        elif "belt" in name:
            d.rectangle((x1, y1, x2 - 1, y2 - 1), fill=color)
            d.line(
                (
                    cx - dx * s * 0.23 - dy * s * 0.22,
                    cy - dy * s * 0.23 + dx * s * 0.22,
                    cx + dx * s * 0.23,
                    cy + dy * s * 0.23,
                    cx - dx * s * 0.23 + dy * s * 0.22,
                    cy - dy * s * 0.23 - dx * s * 0.22,
                ),
                fill=bg,
                width=max(1, s // 7),
            )
            if "underground" in name:
                d.rectangle(rect, outline="#ccf4e6", width=1)
        elif "pipe" in name or name.endswith("-valve"):
            if name != FLUID:
                color = colors.get(pipes.get((int(x + xmin), int(y + ymin))), color)
            d.ellipse(rect, fill=color)
        else:
            d.rectangle(rect, fill=color)
    outputs = sorted(case["outputs"], key=lambda out: out["position"]["y"])
    ends = sorted(
        pt(x, y)[1] for x, y, w, h, di, n, r, col, kd, q in entities if n in (LOAD, FLUID) and kd == "input"
    )
    if len(outputs) != len(ends):
        raise ValueError("output count differs from measurement")
    mids = [pt(0, (a + b) / 2 - ymin)[1] for a, b, _ in banks]
    targets = spaced(mids, top + 16, floor - 16, 34)
    for (a, b, title), cy, ty in zip(banks, mids, targets, strict=True):
        ink = "#add8ed"
        if a != b:
            d.line((left - 7, pt(0, a - ymin)[1], left - 7, pt(0, b - ymin)[1]), fill=ink, width=2)
        d.line((left - 1, cy, left - 8, cy, left - 45, ty, left - 54, ty), fill=ink, width=2)
        label(left - 64, ty, title, 21, ink, "rm", True)
    levels = spaced(ends, top + 25, floor - 32, 63)
    for out, cy, ty in zip(outputs, ends, levels, strict=True):
        k = out["name"]
        col = COLORS.get(k, "#80dfcf")
        d.line((right - 1, cy, right + 8, cy, right + 46, ty, right + 54, ty), fill=col, width=3)
        label(right + 64, ty - 12, LABELS.get(k, k), 23, col, bold=True)
        label(right + 64, ty + 16, f"{out['rate']:.1f} /s", 20)
    for i, (t, col) in enumerate(legend):
        x = left + i % columns * (width * s // columns)
        y = floor + 44 + i // columns * 44
        d.rectangle((x, y, x + 21, y + 21), fill=col)
        label(x + 32, y + 10, t, 21)
    im.save(p / "layout.png")
    print(p / "layout.png", im.size)


def catalog(dest, folders, report):
    """Keep paths relative so a complete result directory can move between machines."""
    from os.path import relpath
    from urllib.parse import quote

    from fbg.planning.recipes import PACKS

    dest = Path(dest)
    dest.parent.mkdir(parents=True, exist_ok=True)
    published = {c["name"] for c in report["candidates"]}
    routes = {
        p.name: quote(Path(relpath(p, dest.parent)).as_posix())
        for p in map(Path, folders)
        if p.name in published
    }
    from fbg.config import Job
    from fbg.runtime import write_json

    for folder in map(Path, folders):
        if folder.name in published and not (folder / "goals.json").exists():
            source = folder / ("request.json" if (folder / "request.json").exists() else "replay.json")
            if source.exists():
                write_json(folder / "goals.json", Job.read(source).goals())
    titles = dict(zip(PACKS, ("自动化", "物流", "军事", "化工", "生产", "效能")))
    titles.update(
        {
            "processing-unit": "蓝板",
            "low-density-structure": "轻质框架",
            "plastic-bar": "塑料",
            "steel-plate": "钢材",
            "stone": "石头",
            "coal": "煤",
            "molten-iron": "熔融铁",
            "molten-copper": "熔融铜",
            "crude-oil": "原油",
            "water": "水",
        }
    )
    payload = dict(report=report, paths=routes, labels=titles)
    text = json.dumps(payload, ensure_ascii=False, separators=(",", ":")).replace("<", "\\u003c")
    template = Path(__file__).with_name("catalog.html").read_text(encoding="utf-8")
    dest.write_text(template.replace("@DATA@", text), encoding="utf-8")


def viewer(directory):
    p = Path(directory)
    txt = (p / "blueprint.txt").read_text(encoding="utf-8").strip()
    bp = decode(txt)["blueprint"]
    report = json.loads((p / "validation.json").read_text(encoding="utf-8"))
    case = report["cases"][0]
    width, height, entities, links = marks(txt, case["machines"])
    import hashlib

    if case["blueprint_sha256"] != hashlib.sha256(txt.encode()).hexdigest():
        raise ValueError("blueprint and measurement differ")
    from fbg.validation.utilization import table, utilization

    table(p / "machines.csv", case, report["levels"], report["seconds"])
    machines = {(m["position"]["x"], m["position"]["y"]): m for m in case["machines"]}
    coords = {}
    circuits = []
    tower_links = []
    for pt, e in zip(entities, bp["entities"]):
        coords[e["entity_number"]] = pt[:2]
        m = machines.get((e["position"]["x"], e["position"]["y"]))
        if m:
            load = utilization(m, report["levels"], report["seconds"])
            busy = m.get("busy_fraction")
            pt.append(
                [
                    m["beacons"],
                    round(m["speed"], 3),
                    round(100 * m["prod"], 1),
                    None if load is None else round(100 * load, 1),
                    None if busy is None else round(100 * busy, 1),
                    m.get("changes", 0),
                    sorted(m.get("run_ticks", {})),
                    [m["fuel"], round(m["fuel_used"] / report["seconds"], 3)] if m.get("fuel") else None,
                ]
            )
            dx = e["position"]["x"] - pt[0]
            dy = e["position"]["y"] - pt[1]
            for x, y in m.get("towers", []):
                tower_links.append([x - dx, y - dy, pt[0], pt[1]])
    wires = [coords[a] + coords[b] for a, i, b, j in bp.get("wires", []) if i == 5]
    circuits = [coords[a] + coords[b] + [i % 2] for a, i, b, j in bp.get("wires", []) if i != 5]
    surface_name = case.get("surface", "nauvis")
    summary = dict(
        surface=SURFACES.get(surface_name, surface_name),
        arms=case["arms"],
        test=f"Factorio {report['version']['base']} · 预热 {report['warmup']} 秒 · 测量 {report['seconds']} 秒",
    )
    left = bp["entities"][0]["position"]["x"] - entities[0][0]
    top = bp["entities"][0]["position"]["y"] - entities[0][1]
    if observations := case.get("metered"):
        from fbg.solver.metering import probes as regulators

        summary["regulators"] = [
            dict(
                x=t["tile"][0] + 0.5 - left,
                y=t["tile"][1] + 0.5 - top,
                item=t["item"],
                target_s=60 * t["step"] / t["cost"],
                measured_s=sum(row["lanes"]) / report["seconds"],
                items=sum(row["lanes"]),
            )
            for t, row in zip(regulators(bp), observations, strict=True)
        ]
    if protection := case.get("lightning"):
        summary["lightning"] = protection
    if heat := case.get("heating"):
        present = {e[5] for e in entities}
        summary["heating"] = heat | {
            "demand": {k: v for k, v in RULES["heat_watts"].items() if k in present and v}
        }
    summary["passed"] = bool(case["passed"])
    perf = p / "performance.json"
    if perf.is_file():
        from fbg.benchmarks.array import display_result

        measurement = json.loads(perf.read_text(encoding="utf8"))
        summary["performance"] = display_result(measurement, case["blueprint_sha256"], report)
    elif report.get("replicas"):
        from fbg.validation.replicas import measured

        summary["performance"] = measured(report["replicas"], case["blueprint_sha256"])
    from fbg.reports.metrics import INTERFACES

    summary["used"] = int(sum(e[2] * e[3] for e in entities if e[5] not in INTERFACES))
    summary["body"] = body_size(entities)
    summary["direct"] = case.get("direct", 0)
    banks = []
    for inlet in case["inputs"]:
        pos = inlet["position"]
        item = inlet["a"] if inlet["kind"] == "item" else inlet["filter"]["name"]
        banks.append([pos["x"] - left, pos["y"] - top, item])
    probes = [
        [
            v["tile"][0] + 0.5 - left,
            v["tile"][1] + 0.5 - top,
            v["item"],
            round(v["rate"], 2),
            v["samples"],
            v["seen"],
            v["items"],
        ]
        for v in case.get("lanes", [])
    ]
    surface = [[x - left, y - top, a, b, q, r] for x, y, a, b, q, r in case.get("surface_lanes", [])]
    summary["snapshots"] = case.get("snapshots", 0)
    summary["construction"] = case.get("construction")
    from fbg.placement.construction import LOGISTICS, RANGE

    summary.update(logistics=LOGISTICS, build=RANGE)
    hands = []
    if case.get("hands"):
        from fbg.reports.handload import mode
        from fbg.reports.handload import table as arm_table

        arm_table(p / "inserters.csv", case["hands"])
        hands = [
            [
                h["position"]["x"] - left,
                h["position"]["y"] - top,
                round(h["rate"], 2),
                round(100 * h["holding_fraction"], 1),
                mode(h),
                sorted(h["items"]),
                h["peak"],
            ]
            for h in case["hands"]
        ]
    stops = []
    for i, check in enumerate(case.get("buffer_checks", [])):
        x, y = check["consumer"]
        assigned = case["buffer_assignments"][i]
        stops.append(
            [
                x - left,
                y - top,
                check["recipe"],
                check["minimum"],
                check["shortage_ticks"],
                assigned["stock"],
                [[u - left, v - top] for u, v in assigned["bins"]],
            ]
        )
    pipes, colors = fluids(case, bp)
    producers = {}
    for (x, y), machine in machines.items():
        recipes = machine.get("completions") or (machine.get("recipe"),)
        products = {k for recipe in recipes for k in REC.get(recipe, {}).get("outputs", {})}
        for product in products:
            producers.setdefault(product, []).append([x - left, y - top])
    data = dict(
        pipeMap=[[x - left + 0.5, y - top + 0.5, k] for (x, y), k in pipes.items()],
        fluidColors=colors,
        towerLinks=tower_links,
        circuits=circuits,
        stops=stops,
        entities=entities,
        links=links,
        width=width,
        height=height,
        wires=wires,
        summary=summary,
        results=[
            dict(
                item=o["name"],
                color=COLORS.get(o["name"], "#adcecc"),
                rate=round(o["rate"], 2),
                target=o["target"],
                minimum=round(o["minimum"], 3),
                position=[o["position"]["x"] - left, o["position"]["y"] - top],
                producers=producers.get(o["name"], []),
            )
            for o in case["outputs"]
        ],
        blueprint=txt,
        labels=LABELS,
        banks=banks,
        probes=probes,
        surface=surface,
        hands=hands,
    )
    template = Path(__file__).with_name("viewer.html").read_text(encoding="utf-8")
    (p / "view.html").write_text(
        template.replace(
            "@DATA@", json.dumps(data, ensure_ascii=False, separators=(",", ":")).replace("<", "\\u003c")
        ),
        encoding="utf-8",
    )


if __name__ == "__main__":
    import sys

    viewer(sys.argv[1])
    draw(sys.argv[1])
