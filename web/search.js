export function threadOptions(cores = globalThis.navigator?.hardwareConcurrency) {
  const max = Number.isInteger(cores) && cores > 0 ? Math.min(cores, 16) : 4;
  const auto = Math.max(1, Math.min(4, Math.floor(max / 2)));
  return { auto, max };
}

async function call(client, op, input, signal, progress) {
  signal.throwIfAborted();
  const value = await client.call(op, input, signal, progress);
  signal.throwIfAborted();
  if (value.error) throw new Error(value.error);
  return value;
}

// Throttle open-ended runs whose trials fail before doing expensive geometry work.
async function throttle(started, threads = 1) {
  const interval = Math.max(1000 / 60, 50 / threads);
  const remaining = interval - (performance.now() - started);
  if (remaining > 0) await new Promise((resolve) => setTimeout(resolve, remaining));
}

export function searchSession(config, coordinator, requested) {
  const limit = config.attempts ?? null;
  const { auto, max } = threadOptions();
  const count = Number.isInteger(requested) && requested > 0 ? requested : auto;
  // The latest successful ticket stays in its worker's Wasm memory until replaced.
  const workers = new Map();
  const clients = () => [...workers.keys()];
  let threads = coordinator.fork ? Math.min(count, max, limit ?? Infinity) : 1;
  let parallel = false;
  let fallback = false;
  let step = 0;
  let completed = 0;
  let steps = 0;
  let paused = false;
  let running = false;
  let trial = null;
  let solved = 0;
  let reason = "";
  let unique = 0;
  let improvements = 0;
  let last_improvement = null;
  let best_metrics = null;
  let exploring = 0;
  let refining = 0;
  let failures = [];
  const active = new Map();
  const state = () => ({
    step,
    completed,
    limit,
    trial,
    solved,
    reason,
    paused,
    threads: Math.max(threads, active.size),
    fallback,
    unique,
    improvements,
    last_improvement,
    best_metrics,
    exploring,
    refining,
    failures,
    active: active.size,
    active_refining: parallel ? [...active.values()].filter(Boolean).length : null,
  });

  // Track work actually in flight. Queued replies and idle workers are not computing trials.
  async function compute(worker, signal, task) {
    active.set(worker, task?.refinement);
    try {
      return await call(worker, task ? 13 : 4, task ?? null, signal);
    } finally {
      active.delete(worker);
    }
  }

  function retire(worker) {
    worker.close?.();
    workers.delete(worker);
    threads = Math.max(workers.size, 1);
    fallback = true;
  }

  async function start(signal, report) {
    const init = await call(coordinator, 3, config, signal, report);
    steps = init.steps;
    // Rust bounds the number of independent branches across the whole search.
    if (Number.isSafeInteger(init.parallelism) && init.parallelism > 0)
      threads = Math.min(threads, init.parallelism);
    parallel = threads > 1;
    if (!parallel) return;
    try {
      for (let i = 0; i < threads; i++) workers.set(coordinator.fork(), null);
      await Promise.all(clients().map((worker) => call(worker, 3, config, signal)));
    } catch {
      signal.throwIfAborted();
      // No tasks have been issued yet. The coordinator can use its serial cursor.
      for (const worker of workers.keys()) retire(worker);
      threads = 1;
      fallback = true;
      parallel = false;
    }
  }

  async function extend(signal) {
    const extra = { attempts: Math.max(steps, 16) };
    ({ steps } = await call(coordinator, 9, extra, signal));
    await Promise.all(
      clients().map(async (worker) => {
        try {
          await call(worker, 9, extra, signal);
        } catch {
          signal.throwIfAborted();
          retire(worker);
        }
      }),
    );
  }

  async function publish(summary, signal, report, owner) {
    if (!summary.search && !Object.hasOwn(summary, "best_trial"))
      throw new Error("计算模块与网页版本不匹配，请刷新页面。");
    const winner = summary.search?.trial ?? summary.best_trial;
    const changed = winner != null && winner !== trial;
    let layout;
    if (changed) {
      if (owner) {
        try {
          const hit = await call(
            owner,
            14,
            {
              id: summary.best_id,
              trial: winner,
              committed: step,
              solved: summary.solved,
            },
            signal,
          );
          if (hit.search?.trial === winner) layout = hit;
        } catch {
          signal.throwIfAborted();
        }
      }
      if (!layout) layout = summary.search ? summary : await call(coordinator, 10, null, signal);
    }
    const stats = summary.search ?? summary;
    solved = stats.solved;
    unique = stats.unique ?? (solved <= 1 ? solved : null);
    improvements = stats.improvements ?? improvements + Number(changed && trial != null);
    last_improvement = stats.last_improvement ?? (changed ? completed : last_improvement);
    best_metrics = stats.best_metrics ?? summary.metrics ?? layout?.metrics ?? best_metrics;
    exploring = stats.exploring ?? null;
    refining = stats.refining ?? null;
    failures = stats.failures ?? [];
    reason = summary.reason || "";
    trial = winner;
    report({ layout });
  }

  async function serial(signal, report) {
    while (!paused && (limit === null || step < limit)) {
      const started = performance.now();
      if (limit === null && step + 1 >= steps) {
        await extend(signal);
        if (paused) break;
      }
      const summary = await compute(coordinator, signal);
      completed = ++step;
      await publish(summary, signal, report);
      if (step === limit && trial === null) await call(coordinator, 10, null, signal);
      if (limit === null && !paused) await throttle(started);
    }
  }

  async function dispatch(signal, report) {
    const pending = new Set();
    const ready = [];
    let wake;
    let answers = [];

    // Each worker holds at most one ticket. Queue its answer once, even when
    // the same long-running branch overlaps many short independent trials.
    function evaluate(worker, task) {
      pending.add(worker);
      const finish = (event) => {
        ready.push({ worker, ...event });
        wake?.();
      };
      compute(worker, signal, task).then(
        (answer) => finish({ answer }),
        () => finish({ task }),
      );
    }

    while (!paused || pending.size || answers.length) {
      const started = performance.now();
      if (step === steps && !pending.size && !answers.length) {
        if (limit !== null) return;
        await extend(signal);
        if (paused) return;
      }
      const idle = clients().filter((worker) => !pending.has(worker));
      // Draining issued tickets preserves the branch frontier across pauses.
      const slots = paused ? 0 : workers.size ? idle.length : 1;
      const status = await call(coordinator, 12, { slots, answers }, signal);
      if (status.tasks.length > slots) throw new Error("并行搜索返回了过多任务。");
      // A winner read occupies one compute slot even if Rust must replay it.
      const winner = status.best_trial != null && status.best_trial !== trial;
      const owner =
        winner && status.best_id != null
          ? idle.find((worker) => workers.get(worker) === status.best_id)
          : null;
      const reserved = winner ? idle.indexOf(owner || idle[0]) : -1;
      for (const [i, task] of status.tasks.entries()) {
        if (i !== reserved && idle[i]) evaluate(idle[i], task);
      }
      if (answers.length) {
        step = status.committed;
        completed = status.completed;
        await publish(status, signal, report, owner);
      }
      if (reserved >= 0 && status.tasks[reserved]) evaluate(idle[reserved], status.tasks[reserved]);
      answers = [];
      if (status.done && limit !== null) {
        // Ask Rust for the full diagnostic when the finite budget has no feasible winner.
        if (trial === null) await call(coordinator, 10, null, signal);
        return;
      }
      if (limit === null && !paused && status.completed) await throttle(started, threads);
      if (status.done) continue;
      if (!workers.size && status.tasks.length) {
        answers.push(await compute(coordinator, signal, status.tasks[0]));
      } else if (pending.size) {
        if (!ready.length)
          await new Promise((resolve) => {
            wake = resolve;
          });
        wake = undefined;
        signal.throwIfAborted();
        const { worker, answer, task } = ready.shift();
        pending.delete(worker);
        if (task) {
          // Evaluations are pure. Recompute only the lost ticket, then commit its ID once.
          retire(worker);
          answers.push(await compute(coordinator, signal, task));
        } else {
          if (answer.cached) workers.set(worker, answer.id);
          answers.push(answer);
        }
      } else if (!paused) {
        throw new Error("并行搜索未能分配下一轮任务。");
      }
    }
  }

  function close() {
    active.clear();
    coordinator.close?.();
    for (const worker of workers.keys()) worker.close?.();
    workers.clear();
  }

  return {
    close,
    pause() {
      paused = true;
    },
    get state() {
      return state();
    },
    async run(onProgress, signal) {
      if (running) throw new Error("搜索正在运行。");
      running = true;
      paused = false;
      const report = (update) => {
        signal.throwIfAborted();
        onProgress({ ...state(), ...update });
      };
      try {
        if (!steps) await start(signal, report);
        report();
        await (parallel ? dispatch : serial)(signal, report);
        signal.throwIfAborted();
        return state();
      } catch (error) {
        close();
        throw error;
      } finally {
        running = false;
      }
    },
  };
}
