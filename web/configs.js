import { $, button, element, showDialog } from "./controls.js";

const key = "factorithm.configs.v1";
const unavailable = "浏览器无法访问本地配置。请检查站点存储权限，或从“配置文件”导出 JSON。";

export function configStore(storage = () => localStorage) {
  function read() {
    let raw;
    try {
      raw = storage().getItem(key);
    } catch {
      throw new Error(unavailable);
    }
    if (raw == null) return { entries: [], active: null };
    try {
      const data = JSON.parse(raw);
      if (!Array.isArray(data?.entries)) throw new Error();
      const seen = new Set();
      for (const entry of data.entries) {
        if (typeof entry.name !== "string" || !entry.name.trim() || seen.has(entry.name) ||
            !entry.config || typeof entry.config !== "object" || Array.isArray(entry.config)) throw new Error();
        seen.add(entry.name);
      }
      return data;
    } catch {
      throw new Error("本地配置列表损坏，已停止写入。可通过“配置文件”导出当前配置。");
    }
  }

  function write(data) {
    try {
      storage().setItem(key, JSON.stringify(data));
    } catch (error) {
      if (error.name === "QuotaExceededError")
        throw new Error("浏览器存储空间不足。可先导出 JSON，再清理不需要的配置。");
      throw new Error(unavailable);
    }
  }

  function lookup(data, entry) {
    const index = data.entries.findIndex((e) => e.name === entry.name);
    if (index < 0 || JSON.stringify(data.entries[index].config) !== JSON.stringify(entry.config))
      throw new Error("该配置已在其他页面更改。请重新打开列表，或将当前内容另存为新配置。");
    return index;
  }

  return {
    list: () => read().entries,
    last() {
      const data = read();
      return data.entries.find((entry) => entry.name === data.active);
    },
    select(entry) {
      const data = read();
      lookup(data, entry);
      data.active = entry.name;
      write(data);
    },
    save(name, config, previous = null) {
      name = name.trim();
      if (!name) throw new Error("请填写配置名称。");
      const data = read();
      if (previous) data.entries.splice(lookup(data, previous), 1);
      if (data.entries.some((e) => e.name === name)) throw new Error("这个名称已经用过，请换一个名称。");
      const entry = { name, config: structuredClone(config) };
      data.entries.unshift(entry);
      if (!previous || data.active === previous.name || name === previous.name) data.active = name;
      write(data);
      return entry;
    },
    remove(entry) {
      const data = read();
      data.entries.splice(lookup(data, entry), 1);
      if (data.active === entry.name) data.active = null;
      write(data);
    },
  };
}

export function configEditor({ read, validate, signature, apply, open, saved, toast, describe }) {
  const store = configStore();
  const panel = $("my-configs");
  const field = $("config-name");
  let current, title, baseline, rename;

  function update() {
    const dirty = signature(read()) !== baseline;
    $("config-dirty").hidden = !dirty;
    $("config-title").textContent = title;
    $("switch-config").title = "切换配置 · " + title + (dirty ? "（未保存）" : "");
    $("save-config").disabled = Boolean(current && !dirty);
    $("save-config").title = current ? "保存当前修改，点击配置名称可另存为新配置" : "保存到当前浏览器";
  }

  function attach(source, draft) {
    current = source.entry;
    title = source.title;
    baseline = signature(draft);
    update();
  }

  function confirmSwitch() {
    return !read() || signature(read()) === baseline || confirm("当前配置有未保存的修改。放弃修改并切换？");
  }

  function message(text = "") {
    $("config-error").hidden = !text;
    $("config-error").textContent = text;
  }

  function editName(entry) {
    rename = entry;
    $("config-name-label").textContent = entry ? "重命名配置" : "另存为新配置";
    $("config-submit").textContent = entry ? "重命名" : "另存为";
    $("cancel-rename").hidden = !entry;
    field.value = entry?.name ?? (current ? current.name + " 副本" : title || "");
    message();
  }

  function render() {
    const list = $("config-list");
    list.replaceChildren();
    const entries = store.list();
    if (!entries.length) list.append(element("p", "config-empty", "还没有保存的配置。"));
    for (const entry of entries) {
      const row = element("div", "config-row");
      const load = button("打开 " + entry.name);
      const active = entry.name === current?.name;
      load.setAttribute("aria-current", String(active));
      const summary = describe(entry.config);
      load.title = entry.name + " · " + summary;
      load.append(element("strong", "", entry.name), element("small", "", summary));
      load.onclick = () => {
        try {
          if (!confirmSwitch()) return;
          open(entry);
          panel.close();
          store.select(entry);
        } catch (error) {
          if (panel.open) message(error.message);
          else toast(error.message);
        }
      };
      const change = button("重命名 " + entry.name, null, "改名");
      change.onclick = () => {
        editName(entry);
        field.select();
      };
      const remove = button("删除 " + entry.name, null, "删除");
      remove.onclick = () => {
        if (!confirm("从此浏览器删除配置“" + entry.name + "”？")) return;
        try {
          store.remove(entry);
          if (active) {
            current = null;
            baseline = null;
            saved(null);
            update();
          }
          editName(null);
          render();
        } catch (error) {
          message(error.message);
        }
      };
      row.append(load, change, remove);
      list.append(row);
    }
  }

  function browse(focus) {
    showDialog("my-configs");
    editName(null);
    try {
      render();
    } catch (error) {
      message(error.message);
    }
    if (focus) field.select();
  }

  function saveDraft(previous) {
    const issue = validate(read());
    if (issue) throw new Error(issue);
    const entry = store.save(previous?.name ?? field.value, read(), previous);
    saved(entry);
    attach({ title: entry.name, entry }, read());
    panel.close();
    toast("已保存“" + entry.name + "”");
  }

  $("switch-config").onclick = $("show-configs").onclick = () => browse(false);
  $("save-config").onclick = () => {
    if (!current) return browse(true);
    try {
      saveDraft(current);
    } catch (error) {
      browse(false);
      message(error.message);
    }
  };
  $("cancel-rename").onclick = () => editName(null);
  $("config-name-form").onsubmit = (event) => {
    event.preventDefault();
    try {
      if (!rename) return saveDraft(null);
      const entry = store.save(field.value, rename.config, rename);
      if (rename.name === current?.name) {
        current = entry;
        title = entry.name;
        saved(entry);
        update();
      }
      editName(null);
      render();
    } catch (error) {
      message(error.message);
    }
  };
  $("edit-json").onclick = () => {
    $("config-json").value = JSON.stringify(read(), null, 2);
    $("json-error").hidden = true;
    showDialog("edit-config");
  };
  $("apply-json").onclick = () => {
    try {
      apply(JSON.parse($("config-json").value));
      $("edit-config").close();
    } catch (error) {
      $("json-error").textContent = error instanceof SyntaxError ? "JSON 格式错误 · " + error.message : error.message;
      $("json-error").hidden = false;
    }
  };
  return { attach, update, confirmSwitch, last: store.last };
}
