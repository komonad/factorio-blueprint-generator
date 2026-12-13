"""Plot the exact build grid of a serialized exchange string."""

from __future__ import annotations

import json
from pathlib import Path

from fbg.board import FLUID, LOAD, POWER, V, decode, dimensions, footprint, tiles
from fbg.planning.model import MACH
from fbg.planning.recipes import PACKS

COLORS = dict(zip(PACKS, ("#ff686b", "#7cde83", "#ccdae4", "#49b5ff", "#cd89ff", "#ffde60")))
LABELS = dict(zip(PACKS, ("红瓶", "绿瓶", "军用", "蓝瓶", "紫瓶", "黄瓶")))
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
ABBR = dict(zip(PACKS, ("R", "G", "M", "B", "P", "Y"))) | {
    "recipe-switch": "A/B",
    "casting-iron": "Fe",
    "casting-copper": "Cu",
    "casting-steel": "St",
    "casting-copper-cable": "CuW",
    "casting-iron-gear-wheel": "Gr",
    "casting-pipe": "Pi",
    "casting-low-density-structure": "LD",
    "casting-iron-stick": "Rod",
    "electronic-circuit": "EC",
    "advanced-circuit": "AC",
    "processing-unit": "PU",
    "plastic-bar": "Pl",
    "electric-furnace": "Ef",
    "productivity-module": "Pr",
    "stone-brick": "Br",
    "rail": "Ra",
    "battery": "Ba",
    "sulfur": "S",
    "sulfuric-acid": "Ac",
    "engine-unit": "En",
    "electric-engine-unit": "EE",
    "flying-robot-frame": "Fr",
    "inserter": "In",
    "transport-belt": "Tb",
    "grenade": "Gr",
    "stone-wall": "W",
    "piercing-rounds-magazine": "Pm",
    "firearm-magazine": "Fm",
}


def marks(text, machines=()):
    recipes = {(m["position"]["x"], m["position"]["y"]): m.get("recipe") for m in machines}
    entities = decode(text)["blueprint"]["entities"]
    x, y, r, b = footprint({pt for e in entities for pt in tiles(e)})
    data = []
    links = []
    by_tile = {(int(e["position"]["x"]), int(e["position"]["y"])): e for e in entities}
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
        elif name == "substation" or name == POWER:
            color = "#fdc05c"
        elif name in (FLUID, LOAD):
            color = "#ffffff"
        elif name == "steel-chest":
            color = "#f69a68"
        elif name == "decider-combinator":
            color = "#fb86cf"
        elif name.endswith("inserter"):
            color = "#f4c25e" if name == "stack-inserter" else "#a1d8b2"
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
        if (
            (name.endswith("underground-belt") and e["type"] == "input")
            or name == "pipe-to-ground"
            and d in (0, 12)
        ):
            pipe = name == "pipe-to-ground"
            dx, dy = V[(d + 8) % 16 if pipe else d]
            for i in range(2, 12):
                end = by_tile.get((int(cx + x) + i * dx, int(cy + y) + i * dy))
                if end and end["name"] == name and end.get("direction", 0) == ((d + 8) % 16 if pipe else d):
                    links.append([cx, cy, cx + i * dx, cy + i * dy, int(pipe)])
                    break
        data.append([cx, cy, w, h, d, name, recipe, color, e.get("type", ""), e.get("quality", "normal")])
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
    s = max(scale, round(1300 / width), -(-len(case["outputs"]) * 66 // height))
    left, top = 86, 158
    right = left + width * s
    floor = top + height * s
    bg = "#0d1721"
    im = Image.new("RGB", (right + 232, floor + 102), bg)
    d = ImageDraw.Draw(im)

    def label(x, y, t, n, fill="#e7f0f6", anchor="lm", bold=False):
        d.text((x, y), t, font=font(n, bold), anchor=anchor, fill=fill)

    label(
        left,
        47,
        "装配图   /   "
        + ("六色科技包" if {o["name"] for o in case["outputs"]} == set(PACKS) else "自动化生产线"),
        37,
        bold=True,
    )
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
    for i in range(0, height, 16):
        _, y = pt(0, i)
        d.line((left, y, right, y), fill="#223648", width=1)
        label(left - 22, y, str(i), 16, "#8caabb", "rm")
    for x, y, u, v, ispipe in links:
        d.line([pt(x, y), pt(u, v)], fill="#2b5873" if ispipe else "#275051", width=max(1, s // 6))
    for x, y, w, h, dir, name, recipe, color, kind, q in entities:
        cx, cy = pt(x, y)
        x1, y1 = pt(x - w / 2, y - h / 2)
        x2, y2 = pt(x + w / 2, y + h / 2)
        rect = (x1 + 1, y1 + 1, x2 - 1, y2 - 1)
        dx, dy = V[dir]
        if name in MACH:
            d.rounded_rectangle(rect, radius=s // 2, fill=color)
            if recipe in ABBR:
                label(
                    cx,
                    cy - 1,
                    ABBR[recipe],
                    max(10, round(s * (1.47 if recipe in COLORS else 1.1))),
                    bg,
                    "mm",
                    True,
                )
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
        elif "pipe" in name:
            d.ellipse(rect, fill=color)
        else:
            d.rectangle(rect, fill=color)
    outputs = sorted(case["outputs"], key=lambda out: out["position"]["y"])
    ends = sorted(
        pt(x, y)[1] for x, y, w, h, di, n, r, col, kd, q in entities if n == LOAD and kd == "input"
    )
    if len(outputs) != len(ends):
        raise ValueError("output count differs from measurement")
    # Fit the labels in monotone order, reserving enough height for each line of text.
    groups = []
    step = 63
    for i, cy in enumerate(ends):
        groups.append((cy - i * step, 1))
        while len(groups) > 1 and groups[-2][0] > groups[-1][0]:
            a, n = groups.pop()
            b, m = groups.pop()
            groups.append(((n * a + m * b) / (n + m), n + m))
    levels = [
        max(top + 25, min(y, floor - 32 - (len(ends) - 1) * step)) for y, n in groups for _ in range(n)
    ]
    for i, (out, cy, y) in enumerate(zip(outputs, ends, levels, strict=True)):
        k = out["name"]
        ty = round(y + i * step)
        col = COLORS.get(k, "#80dfcf")
        d.line((right - 1, cy, right + 8, cy, right + 46, ty, right + 54, ty), fill=col, width=3)
        label(right + 64, ty - 12, LABELS.get(k, k[:10]), 23, col, bold=True)
        label(right + 64, ty + 16, f"{out['rate']:.1f} /s", 20)
    for i, (t, col) in enumerate(
        [
            ("组装", "#abc2ca"),
            ("铸造", "#d78350"),
            ("电磁", "#5fc6a9"),
            ("低温", "#9cebf6"),
            ("插件塔", "#516d84"),
            ("传送带", "#479386"),
            ("管道", "#62b6e8"),
            ("堆叠爪", "#f4c25e"),
        ]
    ):
        x = left + i * max(131, min(210, width * s // 8))
        d.rectangle((x, floor + 44, x + 21, floor + 65), fill=col)
        label(x + 32, floor + 54, t, 21)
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
                ]
            )
            dx = e["position"]["x"] - pt[0]
            dy = e["position"]["y"] - pt[1]
            for x, y in m.get("towers", []):
                tower_links.append([x - dx, y - dy, pt[0], pt[1]])
    wires = [coords[a] + coords[b] for a, i, b, j in bp.get("wires", []) if i == 5]
    circuits = [coords[a] + coords[b] + [i % 2] for a, i, b, j in bp.get("wires", []) if i != 5]
    labels = (
        LABELS
        | {"recipe-switch": "切配方", "steel-chest": "缓存箱", "decider-combinator": "判断运算器"}
        | dict(
            zip(
                (
                    "casting-iron",
                    "casting-copper",
                    "casting-steel",
                    "casting-copper-cable",
                    "casting-iron-gear-wheel",
                    "casting-pipe",
                    "casting-iron-stick",
                    "casting-low-density-structure",
                    "electronic-circuit",
                    "advanced-circuit",
                    "processing-unit",
                    "plastic-bar",
                    "electric-furnace",
                    "productivity-module",
                    "stone-brick",
                    "rail",
                    "battery",
                    "sulfur",
                    "sulfuric-acid",
                    "engine-unit",
                    "electric-engine-unit",
                    "flying-robot-frame",
                    "inserter",
                    "transport-belt",
                    "grenade",
                    "stone-wall",
                    "piercing-rounds-magazine",
                    "firearm-magazine",
                    "advanced-oil-processing",
                    "heavy-oil-cracking",
                    "light-oil-cracking",
                    "lubricant",
                    "basic-oil-processing",
                    "copper-cable",
                    "iron-stick",
                    "pipe",
                    "low-density-structure",
                ),
                (
                    "铁板",
                    "铜板",
                    "钢材",
                    "铜线",
                    "齿轮",
                    "铸管",
                    "铁棒",
                    "轻质",
                    "绿板",
                    "红板",
                    "蓝板",
                    "塑料",
                    "电炉",
                    "产能",
                    "砖",
                    "轨",
                    "电池",
                    "硫",
                    "硫酸",
                    "引擎",
                    "电机",
                    "框架",
                    "机械臂",
                    "黄带",
                    "手雷",
                    "墙",
                    "红弹",
                    "黄弹",
                    "高炼",
                    "重裂",
                    "轻裂",
                    "润滑",
                    "初炼",
                    "拉丝",
                    "铁棒",
                    "管",
                    "轻质",
                ),
            )
        )
    )
    summary = dict(
        arms=case["arms"],
        test=f"Factorio {report['version']['base']} · 预热 {report['warmup']} 秒 · 测量 {report['seconds']} 秒",
    )
    left = bp["entities"][0]["position"]["x"] - entities[0][0]
    top = bp["entities"][0]["position"]["y"] - entities[0][1]
    labels.update(
        {
            "stone": "石头",
            "coal": "煤",
            "crude-oil": "原油",
            "water": "水",
            "molten-iron": "熔融铁",
            "molten-copper": "熔融铜",
            "iron-plate": "铁板",
            "copper-plate": "铜板",
            "steel-plate": "钢材",
            "iron-gear-wheel": "齿轮",
            "beacon": "插件塔",
            "roboport": "机器人平台",
            "substation": "变电站",
            "medium-electric-pole": "中型电线杆",
            "small-electric-pole": "小型电线杆",
            "big-electric-pole": "大型电线杆",
            "stack-inserter": "堆叠爪",
            "bulk-inserter": "集装爪",
            "ee-infinity-loader": "永续带",
            "ee-infinity-pipe": "永续管",
        }
    )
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
    data = dict(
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
            [o["name"], COLORS.get(o["name"], "#adcecc"), round(o["rate"], 2)] for o in case["outputs"]
        ],
        blueprint=txt,
        labels=labels,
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
