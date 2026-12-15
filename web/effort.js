import { number } from "./controls.js";

export const effortNames = {
  first: "首个可行解",
  balanced: "均衡",
  deep: "深入优化",
  continuous: "持续搜索",
};

// A numeric budget without a policy is a fixed-length search in imported jobs.
export function normalizeEffort(config) {
  if (config.attempts == null) delete config.attempts;
  if (config.effort == null) {
    if (config.attempts == null) config.effort = "balanced";
    else delete config.effort;
  } else if (typeof config.effort !== "string" || !Object.hasOwn(effortNames, config.effort)) {
    throw new Error("未知搜索强度 " + config.effort + "。");
  }
}

export function nextEffort(effort) {
  return { first: "balanced", balanced: "deep", deep: "continuous" }[effort];
}

export function effortHint({ effort, attempts }) {
  if (attempts > 0) return (effort ? "最多 " : "共 ") + number.format(attempts) + " 轮";
  return (
    {
      first: "找到即停",
      balanced: "改进放缓时停",
      deep: "延长观察期",
      continuous: "手动停止",
    }[effort] ?? ""
  );
}

export function stopMessage({ stop_reason, completed, stagnant }) {
  if (stop_reason === "first") return "已找到可行布局";
  if (stop_reason === "no_layout")
    return "已尝试 " + number.format(completed) + " 轮，暂未找到可行布局";
  if (stop_reason === "plateau")
    return stagnant
      ? "改进放缓，近 " + number.format(stagnant) + " 轮未找到更优布局"
      : "近期改进放缓";
  return "";
}
