import assert from "node:assert/strict";
import { test } from "node:test";
import { surplusLines } from "../web/planner.js";

test("recovered material is listed once alongside the remaining surplus", () => {
  const summary = { surplus_s: { ice: 1.5, stone: 3 } };
  const label = (key) => ({ ice: "冰", stone: "石矿" })[key];
  assert.deepEqual(surplusLines({ summary, recycle_s: { ice: 1.5 } }, label), [
    "每分钟送往回收机 冰 × 90",
    "每分钟剩余 石矿 × 180",
  ]);
  assert.deepEqual(surplusLines({ summary, recycle_s: summary.surplus_s }, label), [
    "每分钟送往回收机 冰 × 90、石矿 × 180",
  ]);
  assert.deepEqual(surplusLines({ summary }, label), ["每分钟剩余 冰 × 90、石矿 × 180"]);
});
