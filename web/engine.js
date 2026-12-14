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

export function createSearch(config) {
  const client = connection();
  let step = 0;
  let steps = 0;
  let paused = false;
  return {
    close: client.close,
    pause() {
      paused = true;
    },
    get state() {
      return !client.closed && steps > 0 ? { step, steps, paused: step < steps } : null;
    },
    async run(onProgress, signal, extra = 0) {
      paused = false;
      if (!steps || extra) {
        const op = steps ? 9 : 3;
        const input = steps ? { attempts: extra } : config;
        ({ step, steps } = unpack(await client.call(op, input, signal, onProgress)));
      }
      while (step < steps && !paused) {
        onProgress({ label: "布局与布线 · " + (step + 1) + " / " + steps, progress: step / steps });
        const value = await client.call(4, null, signal);
        // A completed batch can have no feasible result. Its trials still count.
        step++;
        if (!Number.isInteger(value.step)) return unpack(value);
        ({ step, steps } = value);
      }
      return unpack(await client.call(10, null, signal));
    },
  };
}
