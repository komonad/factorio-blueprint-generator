import assert from "node:assert/strict";
import { test } from "node:test";
import { blueprintLimit, inspect, plan } from "../web/engine.js";

test("preview budgets the exchange string independently of configuration and JSON framing", async (t) => {
  const worker = globalThis.Worker;
  t.after(() => {
    if (worker) globalThis.Worker = worker;
    else delete globalThis.Worker;
  });
  const calls = [];
  globalThis.Worker = class {
    postMessage({ operation, input }) {
      const message = JSON.parse(new TextDecoder().decode(input));
      calls.push([operation, message.blueprint.length]);
      this.onmessage({ data: { result: { source: "import" } } });
    }
    terminate() {}
  };
  assert.equal(blueprintLimit, 10 * 1024 * 1024);
  const text = "0" + "A".repeat(blueprintLimit - 1);
  assert.equal((await inspect(text)).source, "import");
  await assert.rejects(inspect(text + "A"), /10 MiB/);
  await assert.rejects(plan({ data: text.slice(0, 1 << 20) }), /1 MiB/);
  assert.deepEqual(calls, [[8, blueprintLimit]]);
});
