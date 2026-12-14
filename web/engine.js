// A layout search retains its own Wasm instance across pauses and extensions.
const bundle = globalThis.fbgBundle;
const requestLimit = 1 << 20;
const encoded = new TextEncoder();

function connection() {
  const url = bundle
    ? URL.createObjectURL(new Blob([bundle.worker], { type: "text/javascript" }))
    : new URL("./worker.js", import.meta.url);
  let worker;
  let closed = false;
  function close() {
    if (closed) return;
    closed = true;
    worker?.terminate();
    if (bundle) URL.revokeObjectURL(url);
  }
  async function call(operation, config, signal, onProgress) {
    signal?.throwIfAborted();
    if (closed) throw new Error("搜索已结束。");
    const input = config == null ? null : encoded.encode(JSON.stringify(config));
    if (input?.byteLength > requestLimit)
      throw new Error((operation === 8 ? "蓝图串" : "配置文件") + "请求不能超过 1 MiB。");
    const wasm = worker ? undefined : bundle?.wasm;
    let cancel;
    try {
      worker ??= new Worker(url, { name: "Factorio Blueprint Generator" });
      return await new Promise((resolve, reject) => {
        cancel = () => reject(signal.reason);
        signal?.addEventListener("abort", cancel, { once: true });
        worker.onerror = (event) => reject(new Error(event.message || "无法启动蓝图生成器。"));
        worker.onmessageerror = () => reject(new Error("无法读取生成结果。"));
        worker.onmessage = ({ data }) => {
          if (data.error) reject(new Error(data.error));
          else if (data.progress) onProgress?.(data.progress);
          else resolve(data.result);
        };
        worker.postMessage({ operation, input, wasm }, input ? [input.buffer] : []);
      });
    } catch (error) {
      close();
      throw error;
    } finally {
      if (cancel) signal?.removeEventListener("abort", cancel);
    }
  }
  return {
    call,
    close,
    get closed() {
      return closed;
    },
  };
}

function unpack(value) {
  if (value.error) throw new Error(value.error);
  return value;
}

async function run(operation, config, signal) {
  const client = connection();
  try {
    return unpack(await client.call(operation, config, signal));
  } finally {
    client.close();
  }
}

async function presets() {
  if (bundle) return bundle.examples;
  const response = await fetch(new URL("./examples.json", import.meta.url));
  if (!response.ok) throw new Error("无法读取示例。");
  return response.json();
}

export async function catalog() {
  const [index, examples] = await Promise.all([run(0, {}), presets()]);
  return { ...index, examples };
}

export async function plan(config, signal) {
  return run(1, config, signal);
}

export function equipment(config, signal) {
  return run(11, config, signal);
}

export function inspect(blueprint, signal) {
  return run(8, { blueprint }, signal);
}

export async function networkExample() {
  if (bundle) return structuredClone(bundle.network);
  const response = await fetch(new URL("./network.json", import.meta.url));
  if (!response.ok) throw new Error("无法读取运输网络示例。");
  return response.json();
}

export async function network(config, generate, signal) {
  return run(generate ? 7 : 6, config, signal);
}

export function createSearch(config, client = connection()) {
  const limit = config.attempts ?? null;
  let step = 0;
  let steps = 0;
  let paused = false;
  let trial = null;
  let solved = 0;
  let reason = "";
  const state = () => ({ step, limit, trial, solved, reason, paused });
  return {
    close: client.close,
    pause() {
      paused = true;
    },
    get state() {
      return state();
    },
    async run(onProgress, signal) {
      paused = false;
      const report = (update) => {
        signal.throwIfAborted();
        onProgress({ ...state(), ...update });
      };
      if (!steps) {
        ({ steps } = unpack(await client.call(3, config, signal, report)));
        signal.throwIfAborted();
      }
      report();
      while (!paused && (limit === null || step < limit)) {
        signal.throwIfAborted();
        const started = performance.now();
        // The last step of a batch materializes the winner. Extend before it so
        // an open-ended run only transfers layouts when the winning trial changes.
        if (limit === null && step + 1 >= steps) {
          const extra = { attempts: Math.max(steps, 16) };
          ({ steps } = unpack(await client.call(9, extra, signal)));
          signal.throwIfAborted();
          if (paused) break;
        }
        const response = await client.call(4, null, signal);
        signal.throwIfAborted();
        step++;
        const summary = unpack(response);
        if (!summary.search && !Object.hasOwn(summary, "best_trial"))
          throw new Error("计算模块与网页版本不匹配，请刷新页面。");
        const winner = summary.search?.trial ?? summary.best_trial;
        const next = winner != null && winner !== trial;
        let layout;
        if (next) {
          layout = summary.search ? summary : unpack(await client.call(10, null, signal));
          signal.throwIfAborted();
          trial = winner;
        }
        solved = summary.search?.solved ?? summary.solved;
        reason = summary.reason || "";
        report({ layout });
        // Fast failures must not flood the UI or monopolize a CPU core.
        const wait = 50 - (performance.now() - started);
        if (limit === null && !paused && wait > 0)
          await new Promise((resolve) => setTimeout(resolve, wait));
      }
      signal.throwIfAborted();
      return state();
    },
  };
}
