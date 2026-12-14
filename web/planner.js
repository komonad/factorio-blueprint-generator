import { $, button, displayRate, element, quantity, showDialog, worlds } from "./controls.js";
import { networkEditor } from "./network.js";

const defaults = {
  planner: "fixed",
  towers: 8,
  oil: "crude",
  utilization: 1,
  byproducts: false,
  expected: false,
};
const hints = {
  fixed: "按优先配方平衡产量。塔数用于估计单机产能，实际布局会按空间调整。",
  auto: "在可行配方和设备之间比较连续产能需求，允许多种配方共同供应同一产物。",
  milp: "按整台设备的容量选择配方。大规模任务可能需要更长时间。",
};

export function plannerTitle(config) {
  const method = config.planner === "lp" ? "auto" : (config.planner ?? defaults.planner);
  return [...$("planner").options].find((o) => o.value === method)?.label || method;
}

function table(head, rows) {
  const block = element("div", "plan-table");
  const table = element("table");
  const header = table.createTHead().insertRow();
  for (const name of head) header.append(element("th", "", name));
  const body = table.createTBody();
  for (const row of rows) {
    const tr = body.insertRow();
    for (const value of row) tr.insertCell().textContent = value;
  }
  block.append(table);
  return block;
}

function methodHint() {
  $("method-hint").textContent = hints[$("planner").value];
  $("utilization").disabled = $("planner").value === "fixed";
}

function fillSingle(cfg, label) {
  $("single-goals").textContent =
    worlds[cfg.surface] +
    " · 每分钟 " +
    Object.entries(cfg.per_min)
      .map(([k, n]) => label(k) + " × " + displayRate(quantity(n)))
      .join("、");
  for (const [k, d] of Object.entries(defaults)) {
    const value = cfg[k] ?? d;
    if (typeof d === "boolean") $(k).checked = value;
    else
      $(k).value =
        k === "utilization"
          ? Number((100 * value).toPrecision(12))
          : k === "planner" && value === "lp"
            ? "auto"
            : value;
  }
  methodHint();
}

function singleConfig(current) {
  const config = structuredClone(current);
  for (const [k, d] of Object.entries(defaults)) {
    const field = $(k);
    if (field.disabled) continue;
    const value =
      typeof d === "boolean"
        ? field.checked
        : typeof d === "number"
          ? field.valueAsNumber / (k === "utilization" ? 100 : 1)
          : field.value;
    if (!field.checkValidity() || value === "" || (k === "utilization" && value <= 0)) {
      const details = field.closest("details");
      if (details) details.open = true;
      field.focus();
      throw new Error("请检查" + field.closest("label").firstChild.textContent + "。");
    }
    if (value === d && !(k in current)) delete config[k];
    else config[k] = value;
  }
  return config;
}

function renderSingle(block, plan, label) {
  const { summary: s, solver, lower_bound } = plan;
  const counts = solver.counts;
  const total = counts ? Object.values(counts).reduce((n, t) => n + t, 0) : s.minimum_machines;
  block.append(
    element("h3", "", "工艺计算 · " + worlds[plan.surface]),
    element(
      "p",
      "plan-note",
      `按每台 ${s.towers} 塔估计需要 ${total} 台生产设备` +
        (lower_bound ? "，面积下界 " + lower_bound.area + " 格。" : "。") +
        "实际设备数取决于布局和物流。",
    ),
  );
  if (plan.layout_limitations.length)
    block.append(element("p", "plan-warning", plan.layout_limitations.join(" · ")));
  const rows = Object.entries(s.materials).map(([k, m]) => [
    label(k),
    displayRate(m.rate_s * 60),
    m.minimum_belts ?? "管道",
  ]);
  if (rows.length) block.append(table(["外部输入", "每分钟", "最少传送带"], rows));
  const operations = Object.entries(s.operations).map(([key, op]) => [
    label(key),
    label(op.building),
    op.productivity_modules + " / " + op.speed_modules,
    displayRate(op.crafts_s),
    counts?.[key] ?? op.minimum_machines,
  ]);
  block.append(table(["配方", "设备", "产能 / 速度插件", "合成 / 秒", "台数"], operations));
  if (Object.keys(s.surplus_s).length)
    block.append(
      element(
        "p",
        "plan-note",
        "每分钟剩余 " +
          Object.entries(s.surplus_s)
            .map(([k, v]) => label(k) + " × " + displayRate(v * 60))
            .join("、"),
      ),
    );
}

function renderNetwork(block, report, label, onSite) {
  block.append(
    element("h3", "", "运输计划 · 每分钟发射 " + displayRate(report.launches_per_min) + " 次"),
  );
  if (report.shipments.length)
    block.append(
      table(
        ["路线", "货物", "每分钟", "发射 / 分"],
        report.shipments.map((s) => [
          worlds[s.origin] + " → " + worlds[s.destination],
          label(s.item),
          displayRate(s.per_min),
          s.per_launch ? displayRate(s.launches_per_min) : "空投",
        ]),
      ),
    );
  else block.append(element("p", "plan-note", "各地可独立满足目标，无需跨地表运输。"));
  for (const [site, record] of Object.entries(report.sites)) {
    const blockTitle = element("div", "network-title");
    blockTitle.append(element("strong", "", worlds[site]));
    if (record.result) {
      const open = button("查看" + worlds[site] + "蓝图", "", "查看蓝图");
      open.className = "plan-action";
      open.onclick = () => onSite(site, record);
      blockTitle.append(open);
    }
    block.append(blockTitle);
    const requirements = Object.entries(record.purchased_s).map(
      ([k, q]) => label(k) + " × " + displayRate(60 * q),
    );
    block.append(element("p", "plan-note", "每分钟外供 " + (requirements.join("、") || "无")));
    for (const [recipe, inputs] of Object.entries(report.startup_blocked?.[site] || {})) {
      const need = Object.entries(inputs)
        .map(([k, q]) => label(k) + " × " + displayRate(q))
        .join("、");
      block.append(element("p", "plan-warning", label(recipe) + " 首次启动需要 " + need));
    }
    const problem = record.layout_error || record.layout_limitations.join(" · ");
    if (problem) block.append(element("p", "plan-warning", problem));
  }
}

export function configurePlanner({ engine, data, label, pick, read, apply, openSite }) {
  const dialog = $("planning"),
    output = $("plan-output"),
    status = $("plan-status");
  let network = false,
    controller,
    lastNetwork;
  const settings = $("plan-fields"),
    compute = $("compute"),
    primary = $("apply-plan");
  function note(message = "") {
    $("plan-error").textContent = message;
    $("plan-error").hidden = !message;
    if (message) $("plan-error").scrollIntoView({ block: "nearest" });
  }
  function clear() {
    note();
    if (network) lastNetwork = null;
    status.textContent = "";
    output.replaceChildren();
    output.hidden = true;
  }
  const editor = networkEditor({ data, label, pick, changed: clear, error: note });
  function pending(task) {
    controller = task;
    settings.disabled =
      $("single-mode").disabled =
      $("network-mode").disabled =
      primary.disabled =
        !!task;
    compute.textContent = task ? "停止" : network ? "计算运输" : "计算工艺";
    primary.textContent = network ? "生成各地蓝图" : "应用设置";
    status.textContent = task ? (network ? "正在计算运输网络…" : "正在计算物料平衡…") : "";
    dialog.setAttribute("aria-busy", String(Boolean(task)));
  }
  function present(value) {
    output.replaceChildren();
    if (network) {
      lastNetwork = value;
      renderNetwork(output, value, label, (name, record) => {
        try {
          openSite(name, record);
          dialog.close();
        } catch (err) {
          note(err.message);
        }
      });
    } else renderSingle(output, value, label);
    output.hidden = false;
    status.textContent = "计算完成";
    $("plan-body").scrollTop = 0;
  }
  async function open(multi = false) {
    network = multi;
    $("single-settings").hidden = network;
    $("network-settings").hidden = !network;
    $("single-mode").setAttribute("aria-pressed", String(!network));
    $("network-mode").setAttribute("aria-pressed", String(network));
    output.hidden = true;
    note();
    pending(null);
    if (!dialog.open) fillSingle(read(), label);
    showDialog("planning");
    $("plan-body").scrollTop = 0;
    if (!network) return;
    if (lastNetwork) {
      present(lastNetwork);
      return;
    }
    if (!editor.value) {
      const task = new AbortController();
      pending(task);
      try {
        const preset = await engine.networkExample();
        if (task === controller) editor.load(preset);
      } catch (err) {
        if (task === controller) note(err.message);
      } finally {
        if (task === controller) pending(null);
      }
    }
  }
  function stop() {
    controller?.abort();
    pending(null);
  }
  async function solve(generate) {
    if (controller) {
      stop();
      return;
    }
    clear();
    const task = new AbortController();
    try {
      const config = network ? editor.value : singleConfig(read());
      if (!config) throw new Error("请先导入运输网络。");
      if (network && !editor.valid()) return;
      pending(task);
      const value = network
        ? await engine.network(config, generate, task.signal)
        : await engine.plan(config, task.signal);
      if (task !== controller) return;
      pending(null);
      present(value);
    } catch (err) {
      if (task.signal.aborted) return;
      pending(null);
      note(err.message);
    }
  }

  $("open-plan").onclick = () => open(false);
  $("single-mode").onclick = () => {
    if (network) open(false);
  };
  $("network-mode").onclick = () => {
    if (!network) open(true);
  };
  $("open-network").onclick = () => open(true);
  $("single-settings").oninput = clear;
  $("plan-body").addEventListener("focusin", (event) => {
    if (!output.hidden && settings.contains(event.target))
      event.target.scrollIntoView({ block: "nearest" });
  });
  $("planner").onchange = methodHint;
  dialog.addEventListener("close", stop);
  compute.onclick = () => solve(false);
  primary.onclick = () => {
    if (network) return solve(true);
    try {
      apply(singleConfig(read()));
      dialog.close();
    } catch (err) {
      note(err.message);
    }
  };
  return {
    importNetwork(config) {
      editor.load(config);
      lastNetwork = null;
      open(true);
    },
  };
}
