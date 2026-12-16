import assert from "node:assert/strict";
import { test } from "node:test";
import { configStore } from "../web/configs.js";

function memory() {
  const data = new Map();
  return {
    getItem: (key) => data.get(key) ?? null,
    setItem: (key, value) => data.set(key, value),
  };
}

test("saved jobs are independent snapshots and reopening restores the selection", () => {
  const storage = memory();
  const store = configStore(() => storage);
  assert.equal(store.last(), undefined);
  const job = { attempts: 13, seed: 2, levels: { steel: 10 }, optimize: [{ area: 0.02 }, "arms"] };
  const a = store.save(" A ", job);
  job.levels.steel = 1;
  const b = store.save("B", job);
  assert.equal(a.config.levels.steel, 10);
  assert.deepEqual(store.last(), b);
  store.select(a);
  assert.deepEqual(configStore(() => storage).last(), a);
  const renamed = store.save("C", a.config, a);
  assert.equal(store.last().name, "C");
  assert.deepEqual(store.list(), [renamed, b]);
  store.remove(b);
  assert.deepEqual(store.last(), renamed);
  store.remove(renamed);
  assert.deepEqual(store.list(), []);
  assert.equal(store.last(), undefined);
});

test("a stale tab cannot replace or delete another tab's revision", () => {
  const storage = memory();
  const store = configStore(() => storage);
  const old = store.save("line", { seed: 1 });
  const latest = configStore(() => storage).save("line", { seed: 2 }, old);
  assert.throws(() => store.save("line", {}, old), /其他页面/);
  assert.throws(() => store.remove(old), /其他页面/);
  assert.throws(() => store.save(" line ", {}), /名称/);
  assert.throws(() => store.save("  ", {}), /名称/);
  assert.deepEqual(store.list(), [latest]);
});

test("storage denial, corruption and failed writes leave existing records intact", () => {
  const denied = configStore(() => { throw new Error("SecurityError"); });
  assert.throws(() => denied.list(), /权限/);
  const storage = memory();
  const store = configStore(() => storage);
  const item = store.save("line", { seed: 4 });
  storage.setItem = () => { throw new DOMException("quota", "QuotaExceededError"); };
  assert.throws(() => store.save("line", { seed: 5 }, item), /空间/);
  assert.deepEqual(store.last(), item);
  storage.getItem = () => "{";
  assert.throws(() => store.save("C", {}), /损坏/);
});
