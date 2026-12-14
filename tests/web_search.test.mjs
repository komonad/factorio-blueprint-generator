import assert from "node:assert/strict";
import { after, test } from "node:test";
import { createSearch, threadOptions } from "../web/engine.js";

const nav = Object.getOwnPropertyDescriptor(globalThis, "navigator");
Object.defineProperty(globalThis, "navigator", {
  configurable: true,
  value: { hardwareConcurrency: 8 },
});
after(() => {
  if (nav) Object.defineProperty(globalThis, "navigator", nav);
  else delete globalThis.navigator;
});

test("automatic search uses half the cores, up to four, with at least one thread", () => {
  for (const [cores, expected] of [
    [1, 1],
    [2, 1],
    [3, 1],
    [5, 2],
    [6, 3],
    [8, 4],
    [23, 4],
  ]) {
    assert.equal(threadOptions(cores).auto, expected);
  }
  assert.deepEqual(threadOptions(null), { auto: 2, max: 4 });
  assert.equal(threadOptions(64).max, 16);
});

// The mock commits only a contiguous prefix. A delayed first answer makes
// completion count and ranking progress observable at different times.
function pool({ attempts, failAtStart, failDuring, miss, noWinner, threads = 4 } = {}) {
  const events = {
    issued: [],
    received: [],
    extensions: [],
    recovered: [],
    closed: [],
    reads: [],
    peak: 0,
  };
  const config = { seed: 17 };
  if (attempts) config.attempts = attempts;
  const answered = new Set();
  const payload = '{"seed":12593690847326152453,"rate":1.0}';
  let steps = attempts ?? 4,
    next = 0,
    committed = 0,
    clients = 0,
    active = 0;
  const best = () => (committed && !noWinner ? Math.min(committed - 1, 2) : null);
  const layout = () => ({ search: { trial: best(), solved: committed, attempts: committed } });
  const coordinator = {
    fork() {
      const index = ++clients;
      let cached;
      return {
        close() {
          events.closed.push(index);
        },
        async call(op, value) {
          if (op === 3) {
            if (failAtStart && index === 2) throw new Error("cannot start worker");
            assert.deepEqual(value, config);
            return { steps };
          }
          if (op === 9) {
            events.extensions.push(index);
            return { steps };
          }
          if (op === 14) {
            events.reads.push(op);
            assert.equal(value.id, cached);
            assert.equal(value.trial, best());
            return miss ? { miss: true } : layout();
          }
          assert.equal(op, 13);
          assert.equal(value.payload, payload);
          events.peak = Math.max(++active, events.peak);
          await new Promise((resolve) => setTimeout(resolve, value.trial === 0 ? 18 : 1));
          active--;
          if (failDuring && value.trial === 1) throw new Error("worker crash");
          cached = value.id;
          return { ...value, cached: true };
        },
      };
    },
    close() {
      events.closed.push(0);
    },
    async call(op, input) {
      if (op === 3) return { steps };
      if (op === 9) {
        events.extensions.push(0);
        steps += input.attempts;
        return { steps };
      }
      if (op === 4) return { step: ++committed, best_trial: best(), solved: committed };
      if (op === 10) {
        events.reads.push(op);
        return noWinner ? { error: "未找到可行布局" } : layout();
      }
      if (op === 13) {
        events.recovered.push(input.trial);
        return input;
      }
      assert.equal(op, 12);
      for (const answer of input.answers) {
        assert.equal(answer.payload, payload);
        assert.ok(!answered.has(answer.trial));
        answered.add(answer.trial);
        events.received.push(answer.trial);
      }
      while (answered.has(committed)) committed++;
      const tasks = [];
      while (next < steps && tasks.length < input.slots) {
        events.issued.push(next);
        tasks.push({ trial: next, id: next + 100, payload });
        next++;
      }
      return {
        tasks,
        committed,
        completed: answered.size,
        best_trial: best(),
        best_id: best() == null ? null : best() + 100,
        solved: noWinner ? 0 : committed,
        done: committed === steps,
      };
    },
  };
  const search = createSearch(config, coordinator, threads);
  const progress = [];
  const stop = new AbortController();
  const run = (callback) =>
    search.run((s) => {
      progress.push(s);
      callback?.(s);
    }, stop.signal);
  return { search, events, progress, stop, run };
}

test("workers share a finite budget and only the ordered coordinator chooses the winner", async () => {
  const { search, events, progress, run } = pool({ attempts: 11 });
  const result = await run();
  assert.equal(events.peak, 4);
  assert.deepEqual(
    events.issued,
    Array.from({ length: 11 }, (_, i) => i),
  );
  assert.equal(events.received.length, 11);
  assert.ok(progress.some((s) => s.step === 0 && s.completed > 0 && !s.layout));
  assert.equal(result.trial, 2);
  assert.equal(result.step, 11);
  assert.deepEqual(
    progress.filter((s) => s.layout).map((s) => s.layout.search.trial),
    [2],
  );
  search.close();
  assert.equal(events.closed.length, 5);
});

test("a live winner comes from its worker with replay only on a cache miss", async () => {
  for (const miss of [false, true]) {
    const { run, events, search } = pool({ attempts: 3, miss });
    const result = await run();
    assert.equal(result.threads, 3);
    assert.equal(events.peak, 3);
    assert.deepEqual(events.reads, miss ? [14, 10] : [14]);
    search.close();
  }
});

test("pausing drains issued work and resuming extends the shared continuous budget", async () => {
  const { search, events, run, progress } = pool();
  const paused = await run((s) => {
    if (s.completed === 1) search.pause();
  });
  assert.ok(paused.paused);
  assert.equal(paused.step, 4);
  assert.deepEqual(events.issued, [0, 1, 2, 3]);
  assert.deepEqual(events.extensions, []);
  const snapshots = progress.filter((s) => s.layout);
  assert.equal(snapshots.at(-1).trial, 2);
  assert.equal(new Set(snapshots.map((s) => s.trial)).size, snapshots.length);
  const resumed = await run((s) => {
    if (s.step >= 6) search.pause();
  });
  assert.ok(resumed.paused);
  assert.ok(resumed.step >= 6);
  assert.deepEqual(events.extensions, [0, 1, 2, 3, 4]);
  assert.equal(events.issued.length, resumed.step);
  assert.equal(events.received.length, resumed.step);
  assert.deepEqual(
    progress.filter((s) => s.layout),
    snapshots,
  );
  search.close();
});

test("startup failure falls back to serial and a later crash retries only the lost ticket", async () => {
  const startup = pool({ attempts: 5, failAtStart: true });
  const first = await startup.run();
  assert.equal(first.threads, 1);
  assert.ok(first.fallback);
  assert.equal(first.step, 5);
  assert.deepEqual(startup.events.issued, []);
  startup.search.close();
  const crash = pool({ attempts: 7, failDuring: true });
  const second = await crash.run();
  assert.equal(second.threads, 3);
  assert.ok(second.fallback);
  assert.equal(second.step, 7);
  assert.deepEqual(crash.events.recovered, [1]);
  assert.equal(crash.events.received.length, 7);
  crash.search.close();
});

test("a failed finite search returns the coordinator diagnostic", async () => {
  const { run, events } = pool({ attempts: 4, noWinner: true });
  await assert.rejects(run(), /未找到可行布局/);
  assert.deepEqual(events.reads, [10]);
  assert.equal(events.closed.length, 5);
});

test("aborting parallel evaluation closes every worker and suppresses stale winners", async () => {
  const { stop, run, events, progress } = pool({ attempts: 8 });
  await assert.rejects(
    run((s) => {
      if (s.completed) stop.abort();
    }),
    { name: "AbortError" },
  );
  assert.equal(events.closed.length, 5);
  assert.equal(progress.filter((s) => s.layout).length, 0);
});
