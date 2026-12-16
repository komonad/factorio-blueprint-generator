import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { layoutError } from "../web/layout-search.js";

test("row search accepts the complete public settings of every gallery job", () => {
  const read = (file) => JSON.parse(readFileSync(file, "utf8"));
  for (const { id } of read("web/gallery.json")) {
    const job = read("examples/" + id + ".json");
    assert.equal(layoutError(job.layout_search), undefined, id);
    assert.ok(Number.isSafeInteger(job.attempts) && job.attempts > 0, id);
    assert.equal(job.effort, undefined, id);
  }
});

test("row search rejects incomplete cuts and invalid numeric options", () => {
  for (const options of [
    { crop: [0, 0, 1] }, { crop: [0, -1, 0, 0] }, { rows: 0 }, { seed: 2 ** 32 },
    { rebalance: 1.1 }, { anneal: NaN }, { bend_price: 4.5 }, { other: true },
  ]) assert.ok(layoutError(options));
  assert.equal(layoutError({ seed: 0, rebalance: 0.3, crop: [0, 2, 0, 0] }), undefined);
});
