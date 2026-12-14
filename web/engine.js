import { searchSession } from "./search.js";
export { threadOptions } from "./search.js";

// A layout search retains its own Wasm instance across pauses and extensions.
const bundle = globalThis.fbgBundle;
const requestLimit = 1 << 20;
const encoded = new TextEncoder();
let compiled;

function connection() {
  const url = bundle
    ? URL.createObjectURL(new Blob([bundle.worker], { type: "text/javascript" }))
    : new URL("./worker.js", import.meta.url);
  let worker;
  let rejectPending;
  let closed = false;
  function close() {
    if (closed) return;
    closed = true;
    rejectPending?.(new DOMException("搜索已结束。", "AbortError"));
    worker?.terminate();
    if (bundle) URL.revokeObjectURL(url);
  }
  async function call(operation, config, signal, onProgress) {
    signal?.throwIfAborted();
    if (closed) throw new Error("搜索已结束。");
    const input = config == null ? null : encoded.encode(JSON.stringify(config));
    if (operation !== 12 && operation !== 13 && input?.byteLength > requestLimit)
      throw new Error((operation === 8 ? "蓝图串" : "配置文件") + "请求不能超过 1 MiB。");
    const wasm = worker ? undefined : (compiled ?? bundle?.wasm);
    let cancel;
    try {
      worker ??= new Worker(url, { name: "Factorio Blueprint Generator" });
      return await new Promise((resolve, reject) => {
        rejectPending = reject;
        cancel = () => reject(signal.reason);
        signal?.addEventListener("abort", cancel, { once: true });
        worker.onerror = (event) => reject(new Error(event.message || "无法启动蓝图生成器。"));
        worker.onmessageerror = () => reject(new Error("无法读取生成结果。"));
        worker.onmessage = ({ data }) => {
          if (data.module) compiled = data.module;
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
      rejectPending = undefined;
      if (cancel) signal?.removeEventListener("abort", cancel);
    }
  }
  return {
    call,
    close,
    fork: connection,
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
  const response = await fetch(new URL("./examples.json", import.meta.url), { cache: "no-cache" });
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

export function createSearch(config, client = connection(), threads = 0) {
  return searchSession(config, client, threads);
}
