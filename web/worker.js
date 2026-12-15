const utf8 = new TextDecoder("utf-8", { fatal: true });

async function load(inline) {
  if (inline) return Uint8Array.from(atob(inline), (c) => c.charCodeAt(0));
  const response = await fetch(new URL("./fbg.wasm", self.location.href));
  if (!response.ok) throw new Error("无法载入 fbg.wasm。");
  return response.arrayBuffer();
}

function progress(label, amount) {
  postMessage({ progress: { label, progress: amount } });
}

let engine;
self.onmessage = async ({ data: { operation, input, wasm } }) => {
  try {
    let module;
    if (!engine) {
      progress("载入生成器", 0);
      if (wasm instanceof WebAssembly.Module) {
        engine = (await WebAssembly.instantiate(wasm, {})).exports;
      } else {
        const compiled = await WebAssembly.instantiate(await load(wasm), {});
        engine = compiled.instance.exports;
        module = compiled.module;
      }
    }
    const { memory, fbg_alloc, fbg_run, fbg_output } = engine;
    if (input) {
      const start = fbg_alloc(input.byteLength);
      if (!start) throw new Error(operation === 8 ? "蓝图串过大。" : "配置文件过大。");
      new Uint8Array(memory.buffer, start, input.byteLength).set(input);
    }
    if (operation === 3) progress("计算物料平衡", 0);
    const size = fbg_run(operation);
    const bytes = new Uint8Array(memory.buffer, fbg_output(), size);
    // Solver errors leave the search available. A Wasm exception invalidates the worker.
    const result = JSON.parse(utf8.decode(bytes));
    // Each worker owns its memory. Some browsers cannot clone compiled modules.
    if (module) {
      try {
        postMessage({ result, module });
        return;
      } catch (error) {
        if (error.name !== "DataCloneError") throw error;
      }
    }
    postMessage({ result });
  } catch (error) {
    postMessage({ error: error.message || String(error) });
  }
};
