import { pigment, shortName } from "./materials.js";
import { buildTracks, drawTracks, drawJunction, drawSockets, drawWires } from "./tracks.js";

const directions = [
  [0, -1],
  [1, 0],
  [0, 1],
  [-1, 0],
];
const fullPlan = { grid: false, links: false, wires: false, layer: "all", trace: "" };
const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
const families = {
  assembly: ["生产机器", "#7ccbb4"],
  smelting: ["冶炼", "#e8ab70"],
  refining: ["化工", "#b8a2dc"],
  beacon: ["插件塔", "#849ab8"],
  arm: ["机械臂", "#e59a69"],
  belt: ["传送带", "#a5bbd1"],
  pipe: ["管道", "#238bb8"],
  power: ["电力", "#a5b4c1"],
  heat: ["供热", "#d95b26"],
  tower: ["供热塔", "#e67432"],
  control: ["控制电路", "#b96695"],
};

function family([, , , , , name, recipe]) {
  if (name === "heat-pipe") return "heat";
  if (name === "heating-tower") return "tower";
  if (name === "beacon") return "beacon";
  if (name === "ee-infinity-loader" || name === "ee-infinity-pipe") return "port";
  if (name.endsWith("inserter")) return "arm";
  if (name.includes("belt") || name.endsWith("splitter")) return "belt";
  if (name.includes("pipe") || name.includes("valve") || name === "storage-tank" || name === "pump")
    return "pipe";
  if (
    name === "substation" ||
    name.includes("electric-pole") ||
    name.includes("accumulator") ||
    name === "lightning-rod"
  )
    return "power";
  if (name.includes("combinator")) return "control";
  if (recipe || name.includes("assembling-machine") || name.endsWith("furnace")) return "machine";
  return "other";
}

const layer = {
  all: () => true,
  machines: ({ family: f }) => ["machine", "beacon", "arm", "control"].includes(f),
  belts: ({ family: f, mark }) => ["arm", "belt"].includes(f) || mark[5] === "ee-infinity-loader",
  pipes: ({ family: f, mark }) => f === "pipe" || mark[5] === "ee-infinity-pipe",
  power: ({ family: f }) => f === "power",
  heat: ({ family: f, mark }) => f === "heat" || f === "tower" || mark[5] === "burner-inserter",
};

// Fill and outline match the printable diagrams in tools/paper/figures.rs.
const palette = {
  smelting: ["#f8c795", "#965329"],
  refining: ["#d1c3eb", "#705a97"],
  assembly: ["#bee8d7", "#007667"],
  beacon: ["#d6e0ed", "#7188a4"],
  arm: ["#f4ae82", "#913809"],
  port: ["#173147", "#173147"],
  tower: ["#ffa567", "#a23c13"],
  control: ["#d1c3eb", "#614296"],
  power: ["#f1f3f6", "#8898a6"],
  splitter: ["#a7bfd9", "#244d78"],
  other: ["#c0cfdf", "#7d92a9"],
};

function plateGroup(kind, name) {
  if (name === "foundry" || name.endsWith("furnace")) return "smelting";
  if (name === "chemical-plant" || name === "oil-refinery") return "refining";
  return kind === "machine" ? "assembly" : kind;
}

function scene(result, label) {
  const {
    width,
    height,
    entities,
    links = [],
    wires = [],
    fluid_ports = [],
    heat_ports = [],
  } = result.layout;
  const lookup = new Map();
  const ports = (result.ports || []).map((p) => ({
    ...p,
    label: p.item ? label(p.item) : p.role === "output" ? "成品" : "原料",
  }));
  const processes = new Map((result.processes || []).map((r) => [r.recipe, r]));
  const materials = new Map();
  const units = entities.map((mark) => {
    const [x, y, w, h, , name, recipe, , , , items] = mark;
    const kind = family(mark);
    const group = plateGroup(kind, name);
    const color = name.endsWith("splitter") ? "splitter" : name === "roboport" ? "power" : group;
    const [fill, edge] = palette[color] || palette.other;
    const port =
      kind === "port"
        ? ports.find((p) => Math.abs(p.x - x) < 0.51 && Math.abs(p.y - y) < 0.51)
        : null;
    const process = processes.get(recipe);
    const consumes = Object.keys(process?.inputs || {});
    const fallback = port
      ? [port.item]
      : process
        ? Object.keys(process.outputs)
        : recipe
          ? [recipe.replace(/^casting-/, "")]
          : [];
    const flow = (items?.length ? items : fallback).filter(Boolean);
    const primary = flow[0];
    const unit = {
      mark,
      family: kind,
      group,
      name: label(name),
      recipe: recipe && label(recipe),
      port,
      flow,
      consumes,
      primary,
      fill,
      edge,
      title: label(primary || recipe || name),
      code: shortName(primary || recipe || name, label(primary || recipe || name)),
    };
    for (const key of new Set([...flow, ...consumes])) {
      if (!materials.has(key)) materials.set(key, { label: label(key), units: [] });
      materials.get(key).units.push(unit);
    }
    for (let u = x - w / 2; u < x + w / 2; u++)
      for (let v = y - h / 2; v < y + h / 2; v++) lookup.set(v * width + u, unit);
    return unit;
  });
  const get = (x, y) =>
    x < 0 || y < 0 || x >= width || y >= height
      ? null
      : lookup.get(Math.floor(y) * width + Math.floor(x));
  const groups = [];
  const machines = units
    .filter((e) => e.family === "machine" && e.primary)
    .sort((a, b) => a.mark[1] - b.mark[1] || a.mark[0] - b.mark[0]);
  for (const e of machines) {
    const [x, y, w, h] = e.mark;
    const prev = groups.at(-1);
    if (
      prev &&
      prev.y === y &&
      prev.item === e.primary &&
      prev.h === h &&
      x - w / 2 - prev.right <= w * 2
    ) {
      prev.contiguous &&= prev.right === x - w / 2;
      prev.right = x + w / 2;
      prev.count++;
      prev.members.push(e);
    } else
      groups.push({
        item: e.primary,
        left: x - w / 2,
        right: x + w / 2,
        y,
        h,
        count: 1,
        unit: e,
        contiguous: true,
        members: [e],
      });
  }
  for (const p of groups) {
    if (!p.contiguous || p.count < 3) continue;
    for (const e of p.members) e.cluster = true;
  }
  const plan = {
    width,
    height,
    units,
    ports,
    groups,
    links,
    wires,
    get,
    materials,
    fluid_ports,
    heat_ports,
  };
  return Object.assign(plan, buildTracks(plan));
}

function line(g, x1, y1, x2, y2, color, width = 1) {
  g.beginPath();
  g.moveTo(x1, y1);
  g.lineTo(x2, y2);
  g.strokeStyle = color;
  g.lineWidth = width;
  g.stroke();
}

function rect(g, x, y, w, h, fill, radius = 0) {
  g.fillStyle = fill;
  if (radius) {
    g.beginPath();
    g.roundRect(x, y, w, h, radius);
    g.fill();
  } else g.fillRect(x, y, w, h);
}

function arrow(g, x, y, dx, dy, color, width) {
  g.beginPath();
  g.moveTo(x - dx * 0.68 - dy, y - dy * 0.68 + dx);
  g.lineTo(x + dx * 0.68, y + dy * 0.68);
  g.lineTo(x - dx * 0.68 + dy, y - dy * 0.68 - dx);
  g.strokeStyle = color;
  g.lineWidth = width;
  g.stroke();
}

function text(g, label, x, y, size, color, max) {
  g.fillStyle = color;
  g.font = "600 " + size + 'px "Segoe UI","Microsoft YaHei",sans-serif';
  if (g.measureText(label).width > max) {
    while (label.length && g.measureText(label + "…").width > max) label = label.slice(0, -1);
    label += "…";
  }
  g.fillText(label, x, y);
}

function compactLabel(item, full, characters) {
  const name = full.replace(/（.[瓶箱]）$/u, "");
  return name.length <= characters ? name : shortName(item, full);
}

const classTags = { beacon: "塔", power: "电", control: "控", tower: "热", other: "" };

function lettering(g, label, x, y, px, z, available, ink) {
  if (!label || px < 11 || available < 11) return;
  g.font = "600 " + px + 'px "Segoe UI","Microsoft YaHei",sans-serif';
  const measured = g.measureText(label).width;
  if (measured > available) {
    px = Math.floor((px * available) / measured);
    if (px < 11) return;
    g.font = "600 " + px + 'px "Segoe UI","Microsoft YaHei",sans-serif';
  }
  g.save();
  g.translate(x, y);
  g.scale(1 / z, 1 / z);
  g.fillStyle = ink;
  g.fillText(label, 0, 0);
  g.restore();
}

function device(g, e, z, selected, overview) {
  const [x, y, w, h, d, name] = e.mark;
  if (overview) {
    if (
      (e.family === "belt" && !name.endsWith("splitter")) ||
      (e.family === "pipe" && w === 1 && h === 1) ||
      e.family === "heat"
    )
      return;
    const pad = Math.min(0.065, 0.25 / z);
    const box = [x - w / 2 + pad, y - h / 2 + pad, w - 2 * pad, h - 2 * pad];
    g.fillStyle = e.fill;
    g.fillRect(...box);
    g.strokeStyle = e.edge;
    g.lineWidth = Math.min(0.15, Math.max(0.045, 0.65 / z));
    g.strokeRect(...box);
    return;
  }
  if (e.family === "pipe" || e.family === "heat" || e.family === "belt") {
    drawJunction(g, e, selected, z);
    return;
  }
  if (e.family === "port") {
    rect(g, x - 0.5, y - 0.5, 1, 1, selected ? "#194dd2" : e.fill);
    if (z >= 6) arrow(g, x, y, 0.24, 0, "#fff", 0.13);
    return;
  }
  if (e.family === "arm") {
    const [dx, dy] = directions[d / 4];
    const ink = selected ? "#204ab0" : "#b77b17";
    const width = clamp(1.4 / z, 0.072, 0.21);
    line(g, x + 0.36 * dx, y + 0.36 * dy, x - 0.27 * dx, y - 0.27 * dy, ink, width);
    arrow(g, x - 0.14 * dx, y - 0.14 * dy, -dx * 0.26, -dy * 0.26, ink, width);
    return;
  }
  const machine = e.family === "machine";
  const px = Math.min(w, h) * z;
  const stroke = clamp((machine ? 1.16 : 0.95) / z, 0.023, 0.21);
  const inset = stroke / 2 + clamp(0.52 / z, 0.015, 0.11);
  const box = [x - w / 2 + inset, y - h / 2 + inset, w - 2 * inset, h - 2 * inset];
  rect(g, ...box, selected ? "#a8c3ff" : e.fill);
  g.strokeStyle = selected ? "#254fc2" : e.edge;
  g.lineWidth = stroke;
  g.strokeRect(...box);
  if (machine && e.cluster && px < 43) return;
  const ink = selected ? "#11368c" : machine ? "#15243a" : "#40536c";
  const code = machine ? e.code : classTags[e.family];
  const full = machine ? e.title : e.name;
  if (machine || px >= 34) {
    const wide = px >= 80 && machine;
    const font = clamp(Math.floor(px * 0.36), 11, wide ? 17 : 14);
    const capacity = Math.floor((w * z - 7) / font);
    let caption = code;
    if (px >= 58 && full.length <= capacity) caption = full;
    else if (px >= 58 && machine) caption = compactLabel(e.primary, full, capacity);
    lettering(g, caption, x, y - (wide ? 9 / z : 0), font, z, w * z - 2, ink);
    if (wide) lettering(g, e.name, x, y + 12 / z, 12, z, w * z - 5, "#324057");
  }
}

function groupedLabels(g, plan, z, options, active) {
  if (options.layer !== "machines" && options.layer !== "all") return;
  for (const p of plan.groups) {
    const e = p.unit;
    if (!e.cluster || !active(e) || p.h * z >= 43 || p.h * z < 12) continue;
    const x = (p.left + p.right) / 2;
    const ink = options.trace ? "#123e95" : "#283648";
    const code = e.code + " ×" + p.count;
    const font = p.h * z >= 18 ? 13 : 11;
    const w = Math.min((p.right - p.left) * z - 4, font * (e.code.length + 2.4) + 8);
    rect(
      g,
      x - w / 2 / z,
      p.y - (font + 3) / 2 / z,
      w / z,
      (font + 3) / z,
      options.trace ? "#a8c3ff" : e.fill,
    );
    lettering(g, code, x, p.y, font, z, w, ink);
  }
}

function guides(g, frame, plan, grid) {
  const { width, height, x, y, z } = frame;
  rect(g, 0, 0, width, height, "#ffffff");
  const w = plan.width * z,
    h = plan.height * z;
  if (grid) {
    const step = z * (z < 5 ? 10 : z < 18 ? 5 : 1);
    for (let i = Math.floor(-x / step); x + i * step < width; i++) {
      const u = Math.round(x + i * step) + 0.5;
      line(g, u, 0, u, height, i % 5 ? "#dde4ef60" : "#d7deea96");
    }
    for (let i = Math.floor(-y / step); y + i * step < height; i++) {
      const v = Math.round(y + i * step) + 0.5;
      line(g, 0, v, width, v, i % 5 ? "#dde4ef60" : "#d7deea96");
    }
  }
  g.strokeStyle = "#8fa5b1";
  g.lineWidth = 1;
  g.strokeRect(x, y, w, h);
}

function annotate(g, frame, plan, options) {
  const { width, height, x, y, z, margin } = frame;
  const boxes = [];
  const trace = options.trace;
  const selected = (e) => !trace || e.flow.includes(trace) || e.consumes.includes(trace);
  const add = (e, cx, cy, w) => boxes.push({ e, cx, cy, w });
  if (options.layer === "all" || options.layer === "machines") {
    for (const top of [true, false]) {
      const sign = top ? -1 : 1;
      const edge = y + (top ? 0 : plan.height * z);
      const lineY = edge + sign * 19;
      const cy = edge + sign * 34;
      const inset = frame.exporting ? 10 : width < 550 ? 60 : 72;
      if (cy < inset || cy > height - inset) continue;
      const groups = plan.groups.filter(
        (p) =>
          p.y <= plan.height / 2 === top &&
          selected(p.unit) &&
          (p.h * z < 23 || p.unit.code.length * 11 + 3 > p.h * z),
      );
      const ordered = groups
        .map((p) => {
          const title = compactLabel(p.item, plan.materials.get(p.item).label, width < 620 ? 3 : 9);
          const text = title + (p.count > 1 ? " ×" + p.count : "");
          g.font = '500 12px "Segoe UI","Microsoft YaHei",sans-serif';
          const span = Math.min(135, g.measureText(text).width + 8);
          return { p, text, span, cx: x + (z * (p.left + p.right)) / 2 };
        })
        .sort((a, b) => b.p.count - a.p.count || a.cx - b.cx);
      for (const { p, text: title, span, cx } of ordered) {
        if (
          cx - span / 2 < 6 ||
          cx + span / 2 > width - 6 ||
          boxes.some((b) => b.cy === cy && Math.abs(b.cx - cx) < (span + b.w) / 2 + 9)
        )
          continue;
        const accent = trace ? "#255ce3" : "#627895";
        line(g, cx, edge, cx, lineY, "#96a9be", 1);
        const extent = ((p.right - p.left) * z) / 2;
        line(g, cx - extent, edge, cx + extent, edge, trace ? "#255ce3" : pigment(p.item), 2.8);
        text(g, title, cx, cy, 12, accent, span);
        add(p.unit, cx, cy, span + 6);
      }
    }
  }
  if (margin < 76) return boxes;
  for (const inlet of [true, false]) {
    const items = plan.ports
      .filter((p) => (p.role === "input") === inlet && (!trace || trace === p.item))
      .sort((a, b) => a.y - b.y);
    const groups = [];
    for (const item of items) {
      const last = groups.at(-1);
      if (last && last.item === item.item && last.end + 1 === item.y) {
        last.end = item.y;
        last.count++;
      } else groups.push({ ...item, end: item.y, count: 1 });
    }
    if (!groups.length || groups.length * 30 > height - 120) continue;
    const edge = inlet ? x : x + plan.width * z;
    const sign = inlet ? -1 : 1;
    if (edge < 0 || edge > width) continue;
    let prev = 43;
    const entries = groups.map((p) => ({ p, base: y + ((p.y + p.end) * z) / 2 }));
    for (const [i, { p, base }] of entries.entries()) {
      if (base < 0 || base > height) continue;
      const mid = clamp(base, prev + 36, height - 68 - (groups.length - 1 - i) * 36);
      prev = mid;
      const c = trace ? "#2252e7" : pigment(p.item);
      const side = edge + 27 * sign;
      const count = p.count > 1 ? " ×" + p.count : "";
      const title =
        compactLabel(p.item, p.label, Math.floor((margin - 41) / 12) - count.length) + count;
      line(g, edge, base, edge + 6 * sign, base, c, 1.5);
      line(g, edge + 6 * sign, base, edge + 18 * sign, mid, c, 1.5);
      line(g, edge + 18 * sign, mid, side, mid, c, 1.5);
      arrow(g, inlet ? edge - 4 : side, mid === base || !inlet ? mid : base, 3.7, 0, c, 1.6);
      g.textAlign = inlet ? "right" : "left";
      text(g, title, side + 6 * sign, mid, 12, trace ? "#244ed0" : "#40516b", margin - 41);
      g.textAlign = "center";
      const e = plan.get(p.x, p.y);
      if (e) add(e, side + (sign * (margin - 30)) / 2, mid, margin - 26);
    }
  }
  return boxes;
}

function viewBox(width, height, plan, zoom = 1, pan = [0, 0], exporting = false) {
  const margin = width < 620 || !plan.ports.length ? 30 : clamp(width * 0.109, 108, 135);
  const padding = exporting ? 16 : width < 620 ? 14 : 26;
  const availableHeight = height - (exporting ? 32 : 150);
  const scale = Math.min(
    (width - padding * 2) / plan.width,
    Math.max(exporting ? 1 : 54, availableHeight) / plan.height,
  );
  const z = Math.max(0.03, scale) * zoom;
  return {
    width,
    height,
    z,
    overview: zoom <= 1.001 || z < 12,
    margin,
    exporting,
    x: (width - plan.width * z) / 2 + pan[0],
    y: (height - plan.height * z) / 2 + pan[1] + (exporting ? 0 : 5),
  };
}

function drawLinks(g, plan, z, options, active) {
  if (!options.links) return;
  const traced = Boolean(options.trace);
  for (const [a, b, c, d, fluid] of plan.links) {
    if (!["all", fluid ? "pipes" : "belts"].includes(options.layer)) continue;
    const start = plan.get(a, b),
      end = plan.get(c, d);
    if (traced && !(start && end && active(start) && active(end))) continue;
    const color = traced ? "#3062e6" : fluid ? "#69a3d6" : "#78879fbf";
    const u = 0.42 * Math.sign(c - a),
      v = 0.42 * Math.sign(d - b);
    const segment = [a + u, b + v, c - u, d - v];
    if (traced) line(g, ...segment, "#f8f9fbe8", Math.max(0.42, 3.5 / z));
    const distance = Math.hypot(c - a, d - b) - 0.84;
    const stride = Math.max(7 / z, traced ? 1.15 : 0.7);
    const gaps = Math.max(1, Math.round(distance / stride - 0.6));
    const period = distance / (gaps + 0.6);
    g.setLineDash([0.6 * period, 0.4 * period]);
    line(g, ...segment, color, traced ? Math.max(0.15, 1.6 / z) : Math.max(0.069, 0.9 / z));
    g.setLineDash([]);
  }
}

function paint(g, frame, plan, options, hot) {
  const { z, x, y, width, height } = frame;
  const trace = options.trace;
  const overview = frame.overview && !trace;
  const active = trace
    ? (e) => e.flow.includes(trace) || e.consumes.includes(trace)
    : layer[options.layer];
  g.save();
  g.textBaseline = "middle";
  g.textAlign = "center";
  guides(g, frame, plan, options.grid);
  g.save();
  g.translate(x, y);
  g.scale(z, z);
  g.lineJoin = "round";
  if (!trace) drawLinks(g, plan, z, options, active);
  drawTracks(g, plan, z, options, active, overview);
  for (const e of plan.units) {
    const [a, b, w, h] = e.mark;
    if (
      x + (a + w / 2) * z < 0 ||
      x + (a - w / 2) * z > width ||
      y + (b + h / 2) * z < 0 ||
      y + (b - h / 2) * z > height
    )
      continue;
    const on = active(e);
    g.globalAlpha = on || e === hot ? 1 : 0.16;
    device(g, e, z, trace && on, overview);
  }
  g.globalAlpha = 1;
  if (!overview) {
    groupedLabels(g, plan, z, options, active);
    drawSockets(g, plan, z, options, active);
  }
  if (trace) drawLinks(g, plan, z, options, active);
  if (options.wires) drawWires(g, plan.wires, z);
  if (hot) {
    const [a, b, w, h] = hot.mark;
    g.strokeStyle = "#154ad5";
    g.lineWidth = 1.8 / z;
    g.strokeRect(a - w / 2, b - h / 2, w, h);
  }
  g.restore();
  frame.boxes = overview ? [] : annotate(g, frame, plan, options);
  g.restore();
}

function description(e, label) {
  const [x, y, w, h, , name, , , , quality] = e.mark;
  const title = document.createElement("strong");
  title.textContent = e.recipe || e.name;
  const info = document.createElement("small");
  const items = [];
  if (e.recipe) items.push(e.name);
  if (e.port) items.push(e.port.role === "input" ? "输入" : "输出");
  if (!e.recipe && e.flow.length) items.push(e.flow.map(label).join("、"));
  if (quality && quality !== "normal") items.push(label(quality));
  items.push(w + " × " + h + " 格", "(" + x + ", " + y + ")");
  info.textContent = items.join(" · ");
  title.title = name;
  if (!e.flow.length) return [title, info];
  const tip = document.createElement("small");
  tip.textContent = e.flow.length > 1 ? "点击依次追踪带上的物料" : "点击追踪" + label(e.primary);
  return [title, info, tip];
}

export function makePreview(root, label) {
  const canvas = root.querySelector("canvas");
  const tooltip = root.querySelector("#tooltip");
  const legend = root.querySelector("#legend");
  const scaleLabel = root.querySelector("#scale");
  const context = canvas.getContext("2d");
  const options = { ...fullPlan };
  let linksBeforeTrace = false;
  let plan,
    frame,
    zoom = 1,
    pan = [0, 0],
    hot = null,
    pending = false;
  const pointers = new Map();

  function paintNext() {
    if (pending) return;
    pending = true;
    requestAnimationFrame(() => {
      pending = false;
      if (!plan) return;
      const { width, height } = canvas.getBoundingClientRect();
      if (width < 1 || height < 1) return;
      const ratio = Math.min(devicePixelRatio || 1, 3);
      const w = Math.round(width * ratio),
        h = Math.round(height * ratio);
      if (w !== canvas.width || h !== canvas.height) {
        canvas.width = w;
        canvas.height = h;
      }
      context.setTransform(ratio, 0, 0, ratio, 0, 0);
      frame = viewBox(width, height, plan, zoom, pan);
      paint(context, frame, plan, options, hot);
      scaleLabel.textContent = Math.round(zoom * 100) + "%";
    });
  }

  function cancelHint() {
    canvas.style.cursor = "";
    if (!hot) return;
    tooltip.hidden = true;
    hot = null;
    paintNext();
  }

  function hit(x, y) {
    if (!frame || !plan) return null;
    const box = frame.boxes.find((b) => Math.abs(b.cx - x) <= b.w / 2 && Math.abs(b.cy - y) < 14);
    return box?.e || plan.get((x - frame.x) / frame.z, (y - frame.y) / frame.z);
  }

  function showHint(x, y) {
    const e = hit(x, y);
    canvas.style.cursor = e?.flow.length ? "pointer" : "";
    if (!e) return cancelHint();
    if (e !== hot) {
      hot = e;
      tooltip.replaceChildren(...description(hot, label));
      tooltip.hidden = false;
      paintNext();
    }
    const right = x + 15 + tooltip.offsetWidth < frame.width;
    const bottom = y + 14 + tooltip.offsetHeight < frame.height - 45;
    tooltip.style.left = Math.max(5, right ? x + 15 : x - 15 - tooltip.offsetWidth) + "px";
    tooltip.style.top = Math.max(5, bottom ? y + 14 : y - 14 - tooltip.offsetHeight) + "px";
  }

  function clipPan() {
    if (!plan) return;
    const { width, height } = canvas.getBoundingClientRect();
    const { z } = viewBox(width, height, plan, zoom);
    const maxX = (width + plan.width * z) / 2 - Math.min(60, plan.width * z);
    const maxY = (height + plan.height * z) / 2 - Math.min(60, plan.height * z);
    pan = [clamp(pan[0], -maxX, maxX), clamp(pan[1], -maxY, maxY)];
  }

  function resize(factor, at) {
    if (!frame) return;
    const next = clamp(zoom * factor, 0.35, Math.max(12, Math.min(96, (64 * zoom) / frame.z)));
    const pivot = at ? [at[0] - frame.width / 2, at[1] - frame.height / 2 - 5] : [0, 0];
    pan = pan.map((p, i) => pivot[i] + ((p - pivot[i]) * next) / zoom);
    zoom = next;
    clipPan();
    cancelHint();
    paintNext();
  }

  function fit() {
    zoom = 1;
    pan = [0, 0];
    cancelHint();
    paintNext();
  }

  const local = (event) => {
    const bounds = canvas.getBoundingClientRect();
    return [event.clientX - bounds.left, event.clientY - bounds.top];
  };
  const pinch = () => {
    const [[x, y], [u, v]] = [...pointers.values()].map((p) => p.at);
    return { center: [(x + u) / 2, (y + v) / 2], distance: Math.hypot(x - u, y - v) };
  };
  canvas.addEventListener(
    "wheel",
    (event) => {
      if (!plan) return;
      event.preventDefault();
      resize(
        Math.exp(-clamp(event.deltaY * (event.deltaMode ? 22 : 1), -150, 150) * 0.0019),
        local(event),
      );
    },
    { passive: false },
  );
  canvas.addEventListener("pointerdown", (event) => {
    if (event.button !== 0 || !plan) return;
    cancelHint();
    canvas.setPointerCapture(event.pointerId);
    const at = local(event);
    pointers.set(event.pointerId, { at, start: at, moved: false });
    canvas.classList.add("dragging");
  });
  canvas.addEventListener("pointermove", (event) => {
    const now = local(event),
      pointer = pointers.get(event.pointerId);
    if (!pointer) {
      if (event.pointerType !== "touch") showHint(...now);
      return;
    }
    if (pointers.size > 1) {
      const old = pinch();
      pointer.at = now;
      const next = pinch();
      if (old.distance > 0) resize(next.distance / old.distance, old.center);
      for (const p of pointers.values()) p.moved = true;
      pan = pan.map((u, i) => u + next.center[i] - old.center[i]);
    } else {
      const moved = Math.hypot(now[0] - pointer.start[0], now[1] - pointer.start[1]);
      if (!pointer.moved && moved < 4) return;
      pan = pan.map((v, i) => v + now[i] - pointer.at[i]);
      pointer.at = now;
      pointer.moved = true;
    }
    clipPan();
    paintNext();
  });
  const release = (event) => {
    const pointer = pointers.get(event.pointerId);
    if (pointer && !pointer.moved && event.type === "pointerup") {
      const point = local(event);
      const target = hit(...point);
      if (target?.flow.length) activate(target);
      else if (target) showHint(...point);
      else if (options.trace) trace("");
    }
    pointers.delete(event.pointerId);
    if (!pointers.size) canvas.classList.remove("dragging");
  };
  for (const type of ["pointerup", "pointercancel", "lostpointercapture"])
    canvas.addEventListener(type, release);
  canvas.addEventListener("pointerleave", (event) => {
    if (event.pointerType !== "touch") cancelHint();
  });
  canvas.addEventListener("dblclick", (event) => {
    if (!frame) return;
    if (frame.overview) resize(Math.max(2, 15 / frame.z), local(event));
    else fit();
  });
  canvas.addEventListener("keydown", (event) => {
    const arrowKeys = {
      ArrowLeft: [24, 0],
      ArrowRight: [-24, 0],
      ArrowUp: [0, 24],
      ArrowDown: [0, -24],
    };
    if (Object.hasOwn(arrowKeys, event.key)) {
      event.preventDefault();
      pan = pan.map((p, i) => p + arrowKeys[event.key][i]);
      clipPan();
      cancelHint();
      paintNext();
    } else if (event.key === "+" || event.key === "=") resize(1.25);
    else if (event.key === "-") resize(0.8);
    else if (event.key === "0") trace("");
    else if (event.key === "Escape") cancelHint();
  });
  root.querySelector("#plus").onclick = () => resize(1.25);
  root.querySelector("#minus").onclick = () => resize(0.8);
  root.querySelector("#fit").onclick = () => trace("");
  root.querySelector("#scale").onclick = fit;
  for (const key of ["links", "grid", "wires"]) {
    const toggle = root.querySelector("#" + key);
    toggle.onclick = () => {
      options[key] = !options[key];
      toggle.setAttribute("aria-pressed", String(options[key]));
      paintNext();
    };
  }

  const layers = root.querySelector("#layer");
  const track = root.querySelector("#material");
  const summary = root.querySelector("#tracking");
  const untie = root.querySelector("#untrack");

  function trace(key) {
    const focus = key && plan?.materials.get(key);
    if (key && !focus) return false;
    if (!options.trace && focus) linksBeforeTrace = options.links;
    if (options.trace && !focus) {
      options.links = linksBeforeTrace;
      root.querySelector("#links").setAttribute("aria-pressed", String(options.links));
    }
    options.trace = key || "";
    track.value = options.trace;
    summary.hidden = !focus;
    root.dataset.tracing = String(Boolean(focus));
    if (!focus) {
      selectLayer();
      fit();
    } else {
      layers.value = "all";
      options.links = true;
      root.querySelector("#links").setAttribute("aria-pressed", "true");
      selectLayer();
      summary.querySelector("span").textContent = focus.label;
      const { width, height } = canvas.getBoundingClientRect();
      let left = Infinity,
        top = Infinity,
        right = -Infinity,
        bottom = -Infinity;
      for (const {
        mark: [x, y, w, h],
      } of focus.units) {
        left = Math.min(left, x - w / 2);
        top = Math.min(top, y - h / 2);
        right = Math.max(right, x + w / 2);
        bottom = Math.max(bottom, y + h / 2);
      }
      const base = viewBox(width, height, plan);
      const focusScale = Math.min(
        (width - 2 * (focus.units.some((e) => e.port) ? base.margin : 40)) / (right - left + 2),
        Math.max(80, height - 160) / (bottom - top + 4),
        36,
      );
      zoom = clamp(focusScale / base.z, 1, 9);
      pan =
        zoom <= 1.15
          ? [0, 0]
          : [
              ((plan.width - left - right) * base.z * zoom) / 2,
              ((plan.height - top - bottom) * base.z * zoom) / 2,
            ];
      if (zoom <= 1.15) zoom = 1;
      clipPan();
      cancelHint();
      paintNext();
    }
    root.dispatchEvent(new CustomEvent("trace", { detail: options.trace }));
    return true;
  }

  function activate(e) {
    if (!e?.flow.length) return;
    const i = e.flow.indexOf(options.trace);
    trace(e.flow[i + 1] || "");
  }

  track.onchange = () => trace(track.value);
  untie.onclick = () => trace("");
  document.addEventListener("keydown", (event) => {
    if (
      !event.defaultPrevented &&
      event.key === "Escape" &&
      options.trace &&
      !document.querySelector("dialog[open],:popover-open")
    ) {
      event.preventDefault();
      trace("");
    }
  });

  function selectLayer() {
    options.layer = layers.value;
    root.querySelector("#layer-text").textContent = layers.selectedOptions[0].label;
    legend.replaceChildren();
    if (!plan) return;
    const kinds = new Set(plan.units.filter(layer[options.layer]).map((e) => e.group));
    for (const [family, [title, color]] of Object.entries(families)) {
      if (!kinds.has(family)) continue;
      const key = document.createElement("span");
      key.style.setProperty("--swatch", color);
      key.textContent = title;
      legend.append(key);
    }
    cancelHint();
    paintNext();
  }
  layers.onchange = () => trace("");
  new ResizeObserver(() => {
    clipPan();
    cancelHint();
    paintNext();
  }).observe(canvas);

  return {
    trace,
    set(result) {
      plan = result && scene(result, label);
      track.replaceChildren(new Option("全部物料", ""));
      if (plan) for (const [key, item] of plan.materials) track.add(new Option(item.label, key));
      frame = null;
      tooltip.hidden = true;
      canvas.hidden = !plan;
      root.querySelector("#empty").hidden = Boolean(plan);
      for (const el of root.querySelectorAll("button,select")) el.disabled = !plan;
      if (!plan) {
        context.clearRect(0, 0, canvas.width, canvas.height);
        scaleLabel.textContent = "100%";
        canvas.setAttribute("aria-label", "暂无蓝图");
      } else {
        canvas.setAttribute(
          "aria-label",
          "工厂平面图，含接口 " +
            plan.width +
            " × " +
            plan.height +
            " 格。全图按设备类型着色，放大可查看物料和方向。方向键平移，加减号缩放，0 复位。",
        );
      }
      for (const option of layers.options) {
        option.hidden = option.value !== "all" && (!plan || !plan.units.some(layer[option.value]));
      }
      layers.value = "all";
      root.querySelector("#links").disabled = !plan?.links.length;
      root.querySelector("#wires").disabled = !plan?.wires.length;
      trace("");
    },
    image() {
      if (!plan) return Promise.reject(new Error("没有可保存的蓝图"));
      const output = document.createElement("canvas");
      const side = Math.max(plan.width, plan.height);
      const scale = clamp(38 * side, 1568, 4064) / side;
      output.width = Math.round(plan.width * scale) + 32;
      output.height = Math.round(plan.height * scale) + 32;
      const frame = viewBox(output.width, output.height, plan, 1, [0, 0], true);
      paint(output.getContext("2d"), frame, plan, fullPlan, null);
      return new Promise((resolve, reject) =>
        output.toBlob((b) => (b ? resolve(b) : reject(new Error("图片编码失败")))),
      );
    },
  };
}
