import { $, button, element, quantity, save, worlds } from "./controls.js";

function choice(title, entries, selected, change) {
  const select = element("select");
  select.setAttribute("aria-label", title);
  for (const name of entries) select.add(new Option(worlds[name], name));
  select.value = selected;
  select.onchange = () => change(select.value);
  return select;
}

function amount(title, target, key, change, optional = false) {
  const input = element("input");
  input.type = "number";
  input.inputMode = "decimal";
  input.min = "0";
  input.step = "any";
  input.required = !optional;
  input.setAttribute("aria-label", title);
  if (optional) input.placeholder = "不限";
  input.value = target[key] == null ? (optional ? "" : 0) : quantity(target[key]);
  input.oninput = () => {
    if (optional && !input.value) delete target[key];
    else target[key] = input.valueAsNumber;
    change();
  };
  return input;
}

function action(caption, click, symbol) {
  const b = button(caption, symbol, caption);
  b.className = "plan-action";
  b.onclick = click;
  return b;
}

function remove(title, click) {
  const b = button(title, "close");
  b.className = "plan-remove";
  b.onclick = click;
  return b;
}

function validate(value, surfaces) {
  const object = (x) => x && typeof x === "object" && !Array.isArray(x);
  const names = (x) => Array.isArray(x) && x.every((k) => typeof k === "string");
  if (!object(value?.sites) || !Object.keys(value.sites).length)
    throw new Error("运输配置中需包含 sites。");
  for (const [site, spec] of Object.entries(value.sites)) {
    if (!surfaces.includes(site) || !object(spec)) throw new Error("无效的生产地点 " + site);
    if (spec.raw != null && !names(spec.raw)) throw new Error("外部输入 raw 需为物料名称数组。");
    if (spec.per_min != null && !object(spec.per_min))
      throw new Error("产量 per_min 需为物料数量表。");
  }
  if (
    value.routes != null &&
    (!Array.isArray(value.routes) ||
      value.routes.some(
        (r) =>
          !object(r) ||
          !Object.hasOwn(value.sites, r.from) ||
          !Object.hasOwn(value.sites, r.to) ||
          r.from === r.to ||
          (r.items != null && r.items !== "auto" && !names(r.items)),
      ))
  )
    throw new Error("请检查 routes 的起点、终点和物品清单。");
}

export function networkEditor({ data, label, pick, changed, error }) {
  let config, initial;
  const sites = $("network-sites"),
    routes = $("network-routes");
  function update() {
    changed();
    render();
  }
  function load(source) {
    validate(source, data.surfaces);
    initial = structuredClone(source);
    config = structuredClone(source);
    render();
  }
  function siteBlock(id, site) {
    const block = element("section", "network-site");
    const name = worlds[id];
    const title = element("div", "network-title");
    const drop = remove("移除" + name + "及关联路线", () => {
      delete config.sites[id];
      if (config.routes) config.routes = config.routes.filter((r) => r.from !== id && r.to !== id);
      update();
    });
    drop.disabled = Object.keys(config.sites).length === 1;
    title.append(element("strong", "", name), drop);
    block.append(title);
    for (const key of Object.keys(site.per_min || {})) {
      const goal = element("div", "network-goal");
      const rate = amount(name + label(key) + "每分钟产量", site.per_min, key, changed);
      goal.append(
        element("span", "", label(key)),
        rate,
        element("small", "", "/ 分"),
        remove("移除" + label(key), () => {
          delete site.per_min[key];
          update();
        }),
      );
      block.append(goal);
    }
    const add = action(
      "添加产物",
      () =>
        pick({
          title: name + " · 添加产物",
          multiple: false,
          accept: (item) => !Object.hasOwn(site.per_min || {}, item.name),
          apply: (key) => {
            site.per_min ??= {};
            site.per_min[key] = 60;
            update();
          },
        }),
      "add",
    );
    const inputs = action("外部输入", () =>
      pick({
        title: name + " · 外部输入",
        multiple: true,
        selection: site.raw,
        accept: () => true,
        apply: (items) => {
          site.raw = items;
          update();
        },
      }),
    );
    inputs.setAttribute("aria-label", name + "外部输入");
    add.setAttribute("aria-label", name + "添加产物");
    const summary = element("p", "plan-note", "外供  " + (site.raw?.map(label).join("、") || "无"));
    block.append(summary, add, inputs);
    return block;
  }

  function routeBlock(route, idx) {
    const block = element("section", "network-route");
    const sites = Object.keys(config.sites);
    const number = idx + 1;
    const from = choice("路线 " + number + " 起点", sites, route.from, (k) => {
      if (route.to === k) route.to = route.from;
      route.from = k;
      if (k === "space-platform") delete route.launches_per_min;
      update();
    });
    const to = choice(
      "路线 " + number + " 终点",
      sites.filter((k) => k !== route.from),
      route.to,
      (k) => {
        route.to = k;
        update();
      },
    );
    const drop = remove("移除路线 " + number, () => {
      config.routes.splice(idx, 1);
      update();
    });
    const endpoints = element("div", "network-pair");
    endpoints.append(from, element("span", "", "→"), to, drop);
    const details = element("div", "plan-row");
    const duration = element("label", "", "运输时间（秒）");
    duration.append(amount("路线 " + number + " 运输时间", route, "travel_s", changed));
    details.append(duration);
    if (route.from !== "space-platform") {
      const limit = element("label", "", "每分钟发射上限");
      limit.append(
        amount("路线 " + number + " 发射上限", route, "launches_per_min", changed, true),
      );
      details.append(limit);
    }
    const restricted = Array.isArray(route.items);
    const summary = restricted ? route.items.map(label).join("、") : "自动选货";
    const cargo = action("货物 · " + summary, () =>
      pick({
        title: "允许运输的货物 · 留空自动选择",
        multiple: true,
        selection: restricted ? route.items : [],
        accept: (item) => !item.fluid,
        apply: (items) => {
          route.items = items.length ? items : "auto";
          update();
        },
      }),
    );
    block.append(endpoints, details, cargo);
    return block;
  }

  function render() {
    $("network-objective").value = config.objective ?? "launches";
    const current = Object.keys(config.sites);
    sites.replaceChildren(...current.map((id) => siteBlock(id, config.sites[id])));
    const unused = data.surfaces.filter((name) => !current.includes(name));
    const selector = $("add-site");
    selector.replaceChildren(new Option(unused.length ? "添加地表…" : "已添加全部地表", ""));
    for (const site of unused) selector.add(new Option(worlds[site], site));
    selector.disabled = !unused.length;
    routes.replaceChildren(...(config.routes || []).map(routeBlock));
    $("add-route").disabled = (config.routes?.length || 0) >= current.length * (current.length - 1);
  }

  $("add-site").onchange = () => {
    const site = $("add-site").value;
    if (!site) return;
    config.sites[site] = { raw: [] };
    update();
  };
  $("add-route").onclick = () => {
    config.routes ??= [];
    for (const from in config.sites)
      for (const to in config.sites) {
        if (from === to || config.routes.some((r) => r.from === from && r.to === to)) continue;
        config.routes.push({ from, to, travel_s: 0 });
        update();
        routes.lastElementChild.querySelector("select").focus();
        return;
      }
  };
  $("network-objective").onchange = () => {
    config.objective = $("network-objective").value;
    changed();
  };
  $("reset-network").onclick = () => {
    config = structuredClone(initial);
    update();
  };
  $("network-import").onclick = () => $("network-file").click();
  $("network-file").onchange = async (e) => {
    const file = e.target.files[0];
    e.target.value = "";
    if (!file) return;
    try {
      if (file.size > 1 << 20) throw new Error("请选择小于 1 MiB 的配置文件。");
      const next = JSON.parse(await file.text());
      if (!$("planning").open || $("plan-fields").disabled || $("network-settings").hidden) return;
      load(next);
      changed();
    } catch (err) {
      error(err instanceof SyntaxError ? "无法解析 JSON 文件。" : err.message);
    }
  };
  const valid = () =>
    [...$("network-settings").querySelectorAll("input,select")].every((e) => e.reportValidity());
  $("network-export").onclick = () => {
    if (!valid()) return;
    save(
      new Blob([JSON.stringify(config, null, 2) + "\n"], { type: "application/json" }),
      "factorithm-network.json",
    );
  };
  return {
    load,
    valid,
    get value() {
      return config;
    },
  };
}
