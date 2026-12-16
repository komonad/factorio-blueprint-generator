// The page records decoded lengths. Content-Length can describe a compressed
// response, so it cannot be used to measure progress of the decoded stream.
export async function download(url, size, notify, timeout = 30000) {
  const asset = url.pathname.split("/").pop();
  for (let round = 0; ; round++) {
    const controller = new AbortController();
    let timer, deadline, permanent = false;
    const resetTimeout = () => {
      clearTimeout(timer);
      timer = setTimeout(() => {
        deadline = true;
        controller.abort();
      }, timeout);
    };
    function notifyBytes(bytes) {
      notify?.({ bytes, size, retry: round > 0 });
    }
    try {
      resetTimeout();
      notifyBytes(0);
      const response = await fetch(url, {
        signal: controller.signal,
        cache: round ? "reload" : "default",
      });
      if (!response.ok) {
        permanent = response.status >= 400 && response.status < 500 && response.status !== 408;
        throw new Error("HTTP " + response.status);
      }
      if (!response.body?.getReader) {
        const bytes = new Uint8Array(await response.arrayBuffer());
        if (bytes.length !== size) throw new Error("文件大小不符");
        notifyBytes(size);
        return bytes;
      }
      const reader = response.body.getReader();
      const buffer = new Uint8Array(size);
      let offset = 0;
      while (true) {
        const { done, value } = await reader.read();
        if (done) break;
        resetTimeout();
        if (offset + value.length > size) throw new Error("文件大小不符");
        buffer.set(value, offset);
        offset += value.length;
        notifyBytes(offset);
      }
      if (offset !== size) throw new Error("下载中断");
      return buffer;
    } catch (error) {
      controller.abort();
      if (!round && !permanent && globalThis.navigator?.onLine !== false) continue;
      const why = deadline ? "连接超时" : error instanceof TypeError ? "网络连接中断" : error.message;
      throw new Error(asset + " · " + why + "。请检查网络后重试。");
    } finally {
      clearTimeout(timer);
    }
  }
}

export function exampleLoader(base, fetchBytes = download) {
  const pending = new WeakMap();
  return function load(source, notify) {
    if (source.result) return Promise.resolve(source.result);
    if (pending.has(source)) {
      const task = pending.get(source);
      if (notify) task.notify = notify;
      return task.promise;
    }
    const url = new URL("./examples/" + encodeURIComponent(source.id) + ".json", base);
    url.search = new URL(base).search;
    const task = { notify };
    task.promise = fetchBytes(url, source.preview.bytes, (progress) => task.notify?.(progress))
      .then((bytes) => {
        const value = JSON.parse(new TextDecoder().decode(bytes));
        if (!value?.blueprint || !value.layout?.entities?.length || !value.metrics)
          throw new Error("示例数据不完整，请刷新后重试。");
        source.result = value;
        return value;
      })
      .finally(() => pending.delete(source));
    pending.set(source, task);
    return task.promise;
  };
}
