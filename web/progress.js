import { $, element, elapsedTime, number, searchStatus } from "./controls.js";

const metrics = {
  area: ["area", "面积", " 格"],
  occupancy: ["occupancy", "地面利用率", "%"],
  used_fraction: ["used_fraction", "地面利用率", "%"],
  arms: ["arms", "机械臂", " 个"],
  machines: ["machines", "机器", " 台"],
  entities: ["entities", "实体", " 个"],
  underground: ["underground_pairs", "地下带", " 对"],
  wiring: ["routing_tiles", "走线", " 格"],
  belts: ["belt_tiles", "传送带", " 格"],
  pipes: ["pipe_tiles", "管道", " 格"],
  cost: ["cost_index", "造价指数", ""],
  inputs: ["input_index", "输入指数", ""],
  interface_width: ["interface_width", "接口宽度", " 格"],
  depth: ["depth", "长度", " 格"],
};

export function bestMetric(config, values) {
  if (!values) return null;
  const first = config.optimize?.[0] ?? config.objective;
  const key = typeof first === "string" ? first : Object.keys(first ?? {})[0];
  const spec = Object.hasOwn(metrics, key) ? metrics[key] : null;
  const [field, label, unit] = spec && Number.isFinite(values[spec[0]]) ? spec : metrics.area;
  if (!Number.isFinite(values[field])) return null;
  const value = values[field];
  const text = unit === "%" ? number.format(Math.round(value * 10000) / 100) : number.format(value);
  return { label, value, text: text + unit };
}

// The horizontal axis counts completed trials. A parallel worker may return a
// better layout with a lower candidate ID than the current winner.
export function recordBest(points, completed, value) {
  if (!completed || !Number.isFinite(value) || points.at(-1)?.step >= completed) return;
  points.push({ step: completed, value });
  // Preserve the first point and the most recent changes in unbounded runs.
  if (points.length > 192)
    points.splice(0, 128, ...points.slice(0, 128).filter((_, i) => i % 2 === 0));
}

export function bestCurve(points, completed) {
  const from = points[0].step;
  const values = points.map((p) => p.value);
  const low = Math.min(...values);
  const high = Math.max(...values);
  const x = (step) => 4 + Math.round((248 * (step - from)) / Math.max(1, completed - from));
  const y = (v) => (high === low ? 24 : 44 - Math.round((40 * (v - low)) / (high - low)));
  let path = "M4 " + y(values[0]);
  for (const point of points.slice(1)) path += "H" + x(point.step) + "V" + y(point.value);
  return { path: path + "H" + x(completed), x: x(completed), y: y(values.at(-1)) };
}

function write(id, text) {
  const node = $(id);
  if (node.textContent !== text) node.textContent = text;
}

function describe(id, text) {
  const node = $(id);
  node.hidden = !text;
  write(id, text);
}

export function searchPanel() {
  const points = [];
  const log = $("search-log");
  const toggle = $("search-toggle");
  let config, state, best, initial, lastFailures;

  function drawDetails() {
    if (!state || log.hidden) return;
    $("search-trend").hidden = !best;
    if (best) {
      const { path, x, y } = bestCurve(points, state.completed);
      const from = points[0].step;
      write("search-initial", "首解 " + initial);
      write(
        "search-improvements",
        number.format(state.improvements) + " 次改进 · 候选 #" + state.trial,
      );
      write("search-from", "第 " + number.format(from) + " 轮");
      write(
        "search-to",
        state.completed > from ? "第 " + number.format(state.completed) + " 轮" : "",
      );
      $("search-chart").setAttribute(
        "aria-label",
        "最优图" + best.label + "，首解 " + initial + "，当前 " + best.text,
      );
      $("search-line").setAttribute("d", path);
      $("search-point").setAttribute("cx", x);
      $("search-point").setAttribute("cy", y);
    }
    const fmt = (value) => (value == null ? "—" : number.format(value));
    write("search-exploring", "探索 " + fmt(state.exploring));
    write("search-refining", "局部改进 " + fmt(state.refining));
    const rejected = state.completed - state.solved;
    $("search-failures").hidden = rejected <= 0;
    write("search-rejected", number.format(rejected) + " 轮");
    const failures = state.failures.length
      ? state.failures
      : state.reason
        ? [{ reason: state.reason }]
        : [];
    const key = JSON.stringify(failures);
    if (key !== lastFailures) {
      lastFailures = key;
      $("search-reasons").replaceChildren(
        ...failures.map(({ reason, count }) => {
          const row = element("li");
          row.append(
            element("span", "", reason),
            element("span", "", count == null ? "" : number.format(count)),
          );
          return row;
        }),
      );
    }
  }

  toggle.onclick = () => {
    log.hidden = !log.hidden;
    toggle.setAttribute("aria-expanded", String(!log.hidden));
    drawDetails();
  };

  return {
    reset(job) {
      config = job;
      points.length = 0;
      state = best = initial = null;
      log.scrollTop = 0;
    },
    update(next, phase, running) {
      state = next;
      const status = searchStatus(state, phase);
      $("search-state").hidden = false;
      write("search-phase", status.title);
      write("search-rounds", status.rounds);
      write("search-solved", number.format(state.solved));
      write("search-unique", state.unique == null ? "—" : number.format(state.unique));
      best = bestMetric(config, state.best_metrics);
      $("search-best").hidden = !best;
      if (best) {
        recordBest(points, state.last_improvement || state.completed, best.value);
        initial ??= best.text;
        write("search-metric", "最优图" + best.label + " " + best.text);
        write("search-last", status.winner);
      }
      describe("search-note", status.note);
      $("search-note").title = status.note;
      const bar = $("progress");
      bar.hidden = !running;
      if (state.limit) {
        bar.setAttribute("aria-valuemax", state.limit);
        bar.setAttribute("aria-valuenow", state.completed);
        bar.style.setProperty("--fraction", state.completed / state.limit);
      } else {
        bar.removeAttribute("aria-valuenow");
        bar.removeAttribute("aria-valuemax");
      }
      drawDetails();
    },
    clock(current, elapsed, running) {
      write(
        "search-time",
        !running && elapsed > 0 && elapsed < 1000
          ? Math.max(1, Math.round(elapsed)) + " 毫秒"
          : elapsedTime(elapsed),
      );
      const busy = running ? current.active : 0;
      write("search-workers", "线程 " + busy + "/" + current.threads);
      const speed = elapsed > 0 ? (current.completed * 1000) / elapsed : 0;
      write("search-rate", number.format(Number(speed.toPrecision(3))) + " 轮/秒");
      const locally = current.active_refining;
      describe(
        "search-active",
        !busy || locally == null
          ? ""
          : "进行中 · 探索 " + (busy - locally) + " · 局部改进 " + locally,
      );
    },
  };
}
