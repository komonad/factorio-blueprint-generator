import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, test } from "node:test";
import { buildTracks, drawJunction, drawSockets, drawTracks } from "../web/tracks.js";

// Record the paths submitted for painting so a reversed chevron is observable
// even if the underlying belt still carries the correct direction.
class Path {
  lines = [];
  arcs = [];
  moveTo(x, y) {
    this.lines.push([[x, y]]);
  }
  lineTo(x, y) {
    this.lines.at(-1).push([x, y]);
  }
  arcTo(x, y, u, v, radius) {
    this.arcs.push({ corner: [x, y], end: [u, v], radius });
  }
  addPath(path) {
    this.lines.push(...path.lines);
    this.arcs.push(...path.arcs);
  }
}

const nativePath = globalThis.Path2D;
globalThis.Path2D = Path;
after(() => {
  if (nativePath) globalThis.Path2D = nativePath;
  else delete globalThis.Path2D;
});

const directions = [
  [0, -1],
  [1, 0],
  [0, 1],
  [-1, 0],
];
const add = ([x, y], [u, v]) => [x + u, y + v];
const scale = ([x, y], n) => [x * n, y * n];
const dot = ([x, y], [u, v]) => x * u + y * v;
const near = (a, b) => assert.ok(Math.abs(a - b) < 1e-8, `${a} != ${b}`);

function belt(direction, end = "") {
  const type = end ? "turbo-underground-belt" : "turbo-transport-belt";
  return { family: "belt", mark: [0, 0, 1, 1, direction * 4, type, "", "", end] };
}

function tracks(tile, incoming = []) {
  const get = (x, y) => {
    const d = incoming.find((i) => dot([x, y], directions[i]) === -1);
    return d === undefined ? null : belt(d);
  };
  return buildTracks({ units: [tile], fluid_ports: [], get });
}

function paint(plan, zoom = 8, overview = false) {
  const strokes = [];
  const ctx = {
    stroke(path) {
      strokes.push({ path, color: this.strokeStyle, width: this.lineWidth, cap: this.lineCap });
    },
  };
  drawTracks(ctx, plan, zoom, { layer: "all", trace: "" }, () => true, overview);
  return strokes;
}

test("the overview distinguishes underground endpoints and omits direction marks", () => {
  const samples = [belt(1), belt(1, "input"), belt(1, "output")];
  const plan = buildTracks({ units: samples, get: () => null });
  const strokes = paint(plan, 20, true).map(({ color, width, path }) => [
    color,
    width,
    path.lines.length,
  ]);
  assert.deepEqual(strokes, [
    ["#bbcde0", 0.74, 1],
    ["#809ab6", 0.74, 2],
  ]);
  const closeUp = paint(plan, 20);
  assert.equal(closeUp.at(-1).path.lines.length, 3);
  assert.notEqual(closeUp[0].color, closeUp.at(-1).color);
});

function arrow([body, ink]) {
  assert.equal(ink.path.lines.length, 1);
  assert.notEqual(ink.color, body.color);
  assert.ok(ink.width < body.width / 4);
  const [a, tip, b] = ink.path.lines[0];
  const tail = scale(add(a, b), 0.5);
  const travel = add(tip, scale(tail, -1));
  return {
    center: scale(add(tip, tail), 0.5),
    direction: scale(travel, 1 / Math.hypot(...travel)),
  };
}

function capCenter(tile) {
  let rotation = 0;
  const blocks = [];
  drawJunction(
    {
      save() {},
      restore() {},
      translate() {},
      rotate(angle) {
        rotation += angle;
      },
      fillRect(x, y, w, h) {
        const c = Math.cos(rotation),
          s = Math.sin(rotation);
        const u = x + w / 2,
          v = y + h / 2;
        blocks.push({ area: w * h, center: [c * u - s * v, s * u + c * v] });
      },
    },
    tile,
    false,
    8,
  );
  return blocks.sort((a, b) => b.area - a.area)[0].center;
}

for (const [d, travel] of directions.entries()) {
  const name = ["north", "east", "south", "west"][d];
  test(`${name}: straight belts and side loads retain a centered arrow`, () => {
    for (const feeds of [[d], [d, (d + 1) % 4]]) {
      const plan = tracks(belt(d), feeds);
      for (const zoom of [8, 36]) {
        const strokes = paint(plan, zoom);
        assert.equal(strokes[0].path.arcs.length, 0);
        assert.equal(strokes[0].path.lines.length, feeds.length);
        const { center, direction } = arrow(strokes);
        near(Math.hypot(...center), 0);
        near(dot(direction, travel), 1);
      }
    }
  });

  test(`${name}: both turns have an arrow tangent to the arc at its midpoint`, () => {
    for (const from of [(d + 1) % 4, (d + 3) % 4]) {
      const strokes = paint(tracks(belt(d), [from]));
      const { lines, arcs } = strokes[0].path;
      assert.equal(arcs.length, 1);
      const { corner, end, radius } = arcs[0];
      near(Math.hypot(...corner), 0);
      const approach = directions[from];
      near(dot(lines[0][0], approach), -0.5);
      near(dot(end, travel), 0.5);
      const { center, direction } = arrow(strokes);
      const circle = scale(add(travel, scale(approach, -1)), radius);
      const radial = add(center, scale(circle, -1));
      near(Math.hypot(...radial), radius);
      near(dot(direction, radial), 0);
      near(dot(direction, travel), Math.SQRT1_2);
      near(dot(direction, approach), Math.SQRT1_2);
    }
  });

  test(`${name}: underground entrance and exit close on opposite sides`, () => {
    for (const end of ["input", "output"]) {
      const tile = belt(d, end);
      const strokes = paint(tracks(tile, end === "input" ? [d] : [(d + 1) % 4]));
      const { lines, arcs } = strokes[0].path;
      assert.equal(arcs.length, 0);
      const { center, direction } = arrow(strokes);
      const sign = end === "input" ? 1 : -1;
      near(dot(direction, travel), 1);
      assert.ok(sign * dot(capCenter(tile), travel) > 0);
      assert.ok(sign * dot(center, travel) < 0);
      const [start, ...rest] = lines[0];
      const finish = rest.at(-1);
      near(dot(end === "input" ? start : finish, travel), -0.5 * sign);
      assert.ok(Math.abs(dot(end === "input" ? finish : start, travel)) < 0.5);
    }
  });
}

test("zooming back in restores an arrow on each splitter lane", () => {
  const splitter = { family: "belt", mark: [0, 0, 1, 2, 4, "turbo-splitter", "", "", ""] };
  const plan = tracks(splitter);
  assert.equal(paint(plan, 2).length, 1);
  const [, ink] = paint(plan, 12);
  assert.equal(ink.path.lines.length, 2);
  const [upper, lower] = ink.path.lines;
  near(upper[1][1], -0.5);
  near(lower[1][1], 0.5);
  for (const [a, tip, b] of ink.path.lines) assert.ok(tip[0] > Math.max(a[0], b[0]));
});

const rules = JSON.parse(
  readFileSync(new URL("../fbg/resources/rules.json", import.meta.url), "utf8"),
);

function conduit([x, y], name = "pipe", d = 0, item = "water") {
  const heat = name === "heat-pipe";
  return {
    family: heat ? "heat" : "pipe",
    mark: [x, y, 1, 1, d * 4, name],
    flow: heat ? [] : [item],
  };
}

function plumbing(units, fluid_ports = [], heat_ports = []) {
  const get = (x, y) =>
    units.find(({ mark: [cx, cy, w, h] }) => Math.abs(x - cx) < w / 2 && Math.abs(y - cy) < h / 2);
  return buildTracks({ units, get, fluid_ports, heat_ports });
}

test("the overview preserves pipe elbows and separates fluid from heat without arrows", () => {
  const pipes = [
    [0, 0],
    [1, 0],
    [1, 1],
  ].map((p) => conduit(p));
  const heat = [
    [0, 1],
    [0, 2],
    [1, 2],
  ].map((p) => conduit(p, "heat-pipe"));
  const plan = plumbing([...pipes, ...heat]);
  const close = paint(plan, 20);
  const whole = paint(plan, 8, true);
  assert.deepEqual(
    whole.map((s) => s.color),
    ["#238bb8", "#de671a"],
  );
  for (const [i, stroke] of whole.entries()) {
    assert.equal(stroke.cap, "round");
    assert.equal(stroke.path.arcs.length, 1);
    assert.deepEqual(stroke.path, close[i].path);
  }
  assert.deepEqual(paint(plan, 20), close);
});

function socketArrows(plan) {
  const triangles = [];
  let rotation, points;
  const g = {
    save() {},
    restore() {},
    translate() {},
    stroke() {},
    closePath() {},
    rotate(angle) {
      rotation = angle;
    },
    beginPath() {
      points = [];
    },
    moveTo(x, y) {
      this.lineTo(x, y);
    },
    lineTo(x, y) {
      const c = Math.cos(rotation),
        s = Math.sin(rotation);
      points.push([x * c - y * s, x * s + y * c]);
    },
    fill() {
      triangles.push(points);
    },
  };
  drawSockets(g, plan, 20, { trace: "" }, () => true);
  return triangles;
}

test("rotated cryogenic plant ports meet each occupied tile and indicate fluid travel", () => {
  const kind = "cryogenic-plant";
  const plant = rules.machines[kind];
  const recipe = rules.recipes["fluoroketone-cooling"];
  const machine = {
    family: "machine",
    mark: [0.5, 0.5, plant.size, plant.size, 0, kind],
    flow: Object.keys(recipe.outputs),
    consumes: Object.keys(recipe.inputs),
  };
  for (let rotation = 0; rotation < 4; rotation++) {
    for (const [stream, dir, ax, ay] of plant.fluid_ports) {
      const inlet = stream === "input";
      const item = inlet ? machine.consumes[0] : machine.flow[0];
      let offset = [ax, ay];
      for (let turn = 0; turn < rotation; turn++) offset = [-offset[1], offset[0]];
      machine.mark[4] = rotation * 4;
      const d = (dir / 4 + rotation) % 4;
      const outward = directions[d];
      const tile = add(add([0.5, 0.5], offset), outward);
      const face = [...tile, d * 4, item, inlet];
      const boundary = add(tile, scale(outward, -0.5));
      for (const name of ["pipe", "pipe-to-ground"]) {
        const e = conduit(tile, name, (d + 2) % 4, item);
        const plan = plumbing([machine, e], [face]);
        const [s] = plan.sockets;
        assert.equal(plan.sockets.length, 1);
        assert.deepEqual([s.px, s.py], boundary);
        assert.deepEqual(paint(plan)[0].path.lines, [[tile, boundary]]);
        const [[tip, a, b]] = socketArrows(plan);
        const arrow = add(tip, scale(add(a, b), -0.5));
        assert.ok(dot(arrow, outward) * (inlet ? -1 : 1) > 0);
        if (name === "pipe-to-ground") {
          assert.ok(dot(capCenter(e), outward) > 0);
          e.mark[4] = d * 4;
          assert.equal(plumbing([machine, e], [face]).sockets.length, 0);
        }
      }
      assert.equal(plumbing([machine, conduit(tile)], [face]).sockets.length, 0);
      assert.equal(plumbing([machine], [face]).sockets.length, 0);
    }
  }
});

test("a circulating fluid has distinct inlet and outlet arrows on the same machine", () => {
  const machine = {
    family: "machine",
    mark: [0, 0, 3, 3, 0, "chemical-plant"],
    consumes: ["heavy-oil"],
    flow: ["heavy-oil"],
  };
  const ports = [
    [-1, -2, 0, "heavy-oil", true],
    [1, -2, 0, "heavy-oil", false],
  ];
  const plan = plumbing([machine, ...ports.map((p) => conduit(p, "pipe", 0, "heavy-oil"))], ports);
  const [[inlet], [outlet]] = socketArrows(plan);
  assert.ok(inlet[1] > 0 && outlet[1] < 0);
});

test("thermal contacts use the heating tower's sockets and exclude adjacent corners", () => {
  const tower = { family: "tower", mark: [0.5, 0.5, 3, 3, 0, "heating-tower"] };
  const ports = rules.thermal.ports.map(([dx, dy, d]) => [
    ...add([dx + 0.5, dy + 0.5], directions[d / 4]),
    d,
  ]);
  const pipes = ports.map((p) => conduit(p, "heat-pipe"));
  const side = conduit([1.5, -1.5], "heat-pipe");
  const plan = plumbing([tower, ...pipes, side], [], ports);
  assert.equal(plan.sockets.length, ports.length);
  assert.equal(socketArrows(plan).length, 0);
  assert.ok(!plan.sockets.some((s) => s.e === side));
  for (const s of plan.sockets) {
    const path = plan.tracks.find((t) => t.e === s.e).p;
    const boundary = [s.px, s.py];
    assert.ok(path.lines.flat().some(([x, y]) => x === boundary[0] && y === boundary[1]));
    near(Math.hypot(...boundary.map((v) => v - 0.5)), 1.5);
  }
});

for (const name of ["pipe", "heat-pipe"]) {
  test(`${name}: elbows meet adjacent strokes at both tile edges without node markers`, () => {
    const center = conduit([0, 0], name);
    drawJunction({}, center, false, 28);
    for (const [i, a] of directions.entries()) {
      const b = directions[(i + 1) % 4];
      const plan = plumbing([center, conduit(a, name), conduit(b, name)]);
      const [{ path }] = paint(plan, 26);
      assert.equal(path.arcs.length, 1);
      const [arc] = path.arcs;
      assert.deepEqual(arc.corner, [0, 0]);
      assert.ok(arc.radius > 0 && arc.radius < 0.5);
      for (const v of [a, b]) {
        const edge = add([0, 0], scale(v, 0.5));
        assert.equal(
          path.lines.flat().filter(([x, y]) => x === edge[0] && y === edge[1]).length,
          2,
        );
      }
    }
  });
}

test("a buried pipe has one open side and does not connect across its tunnel", () => {
  for (const [d, v] of directions.entries()) {
    const tile = conduit([0, 0], "pipe-to-ground", d);
    const adjacent = directions.map((a) => conduit(a));
    const plan = plumbing([tile, ...adjacent]);
    const [{ path }] = paint(plan);
    const edges = path.lines.flat().filter(([x, y]) => Math.hypot(x, y) === 0.5);
    assert.equal(edges.length, 2);
    for (const edge of edges) near(dot(edge, v), 0.5);
  }
});

test("thermal lines are narrower than fluid pipes at both scales", () => {
  for (const overview of [true, false]) {
    const widths = (name) => {
      const plan = plumbing([conduit([0, 0], name), conduit([0, 1], name)]);
      return paint(plan, 16, overview)[0].width;
    };
    assert.ok(widths("heat-pipe") < widths("pipe"));
  }
});
