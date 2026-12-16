import { $, element } from "./controls.js";

const fields = [
  ["rows", "生产排数", 1, 1024],
  ["seed", "排布种子", 0, 4294967295],
  ["gap", "组间距", 0, 120000],
  ["aisle", "排间距", 0, 120000],
  ["border", "外围边距", 0, 120000],
  ["trim", "进深压缩量", 0, 120000],
  ["anneal", "退火轮数", 0, 10000000],
  ["rebalance", "负荷调节比例", 0, 1],
  ["bend_price", "转弯代价", 0, 1000000],
];
const crop = ["左裁边", "上裁边", "右裁边", "下裁边"].map((label, i) => ["crop-" + i, label, 0, 120000]);

export function layoutError(settings) {
  if (settings === undefined) return;
  if (!settings || typeof settings !== "object" || Array.isArray(settings))
    return "分排搜索参数应为 JSON 对象。";
  for (const [key, n] of Object.entries(settings)) {
    if (key === "crop") {
      if (!Array.isArray(n) || n.length !== 4 || !n.every((v) => Number.isInteger(v) && v >= 0 && v <= 120000))
        return "裁边按左、上、右、下填写四个非负整数。";
      continue;
    }
    const field = fields.find(([k]) => k === key);
    if (!field) return "未知分排参数 " + key;
    const [, label, min, max] = field;
    if (!Number.isFinite(n) || n < min || n > max || (key !== "rebalance" && !Number.isInteger(n)))
      return label + "需要 " + min + " 到 " + max + (key === "rebalance" ? " 之间的数。" : " 之间的整数。");
  }
}

function summary(settings) {
  const n = Object.keys(settings).length;
  $("layout-count").textContent = n ? "已设置 " + n + " 项" : "自动";
  $("layout-clear").disabled = !n;
}

export function renderLayoutSearch(settings = {}) {
  for (const [key] of fields.concat(crop)) {
    const input = $("layout-" + key);
    const value = key.startsWith("crop-") ? settings.crop?.[key.at(-1)] : settings[key];
    input.value = value ?? "";
    input.setAttribute("aria-invalid", "false");
  }
  summary(settings);
}

export function setupLayoutSearch(change) {
  function update() {
    const settings = {};
    const read = ([key]) => {
      const input = $("layout-" + key);
      input.setAttribute("aria-invalid", String(!input.validity.valid));
      return input.value === "" && !input.validity.badInput ? undefined : input.valueAsNumber;
    };
    for (const field of fields) {
      const value = read(field);
      if (value !== undefined) settings[field[0]] = value;
    }
    const edges = crop.map(read);
    if (edges.some((v) => v !== undefined)) settings.crop = edges.map((v) => v ?? 0);
    summary(settings);
    change(Object.keys(settings).length ? settings : undefined);
  }
  for (const [key, label, min, max] of fields.concat(crop)) {
    const group = element("div");
    const title = element("label", "", label);
    const holder = element("div", "field");
    const input = element("input");
    title.htmlFor = input.id = "layout-" + key;
    input.type = "number";
    input.min = min;
    input.max = max;
    input.step = key === "rebalance" ? "any" : "1";
    input.placeholder = "自动";
    input.oninput = update;
    holder.append(input);
    group.append(title, holder);
    $(key.startsWith("crop-") ? "layout-crop" : "layout-fields").append(group);
  }
  $("layout-clear").onclick = () => {
    renderLayoutSearch();
    change(undefined);
  };
}
