// Check the built artifacts, including the engine actually loaded by browsers.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync, readdirSync } from "node:fs";

const site = "dist/web/";
const read = (path) => readFileSync(site + path, "utf8");
const manifest = JSON.parse(read("version.json"));
const cargo = readFileSync("Cargo.toml", "utf8");
const version = cargo.match(/^version\s*=\s*"([^"]+)"/m)?.[1];
assert.ok(version);
assert.equal(manifest.version, version);
assert.equal(manifest.releases[0].version, version);
assert.equal(manifest.offline, `Factorio-Blueprint-Generator-${version}.html`);

const wasm = readFileSync(site + "fbg.wasm");
assert.equal(createHash("sha256").update(wasm).digest("hex"), manifest.wasm_sha256);
const { instance } = await WebAssembly.instantiate(wasm, {});
const api = instance.exports;
const n = api.fbg_run(0);
const catalog = JSON.parse(new TextDecoder().decode(new Uint8Array(api.memory.buffer, api.fbg_output(), n)));
assert.equal(catalog.generator_version, version);
assert.equal(catalog.version, manifest.game_version);

const html = read("index.html");
const standalone = read(manifest.offline);
assert.ok(standalone === readFileSync("dist/Factorio-Blueprint-Generator.html", "utf8"));
for (const page of [html, standalone]) {
  assert.ok(page.includes(`data-version="${version}"`));
  assert.ok(!page.includes("__FBG_"));
  for (const release of manifest.releases) {
    assert.ok(page.includes(`v${release.version}</strong>`));
  }
}
assert.ok(html.includes(`href="./${manifest.offline}"`));
assert.ok(!standalone.includes(`href="./${manifest.offline}"`));
const data = standalone.split("<script>globalThis.fbgBundle=")[1].split("</script>")[0];
const bundle = JSON.parse(data);
assert.ok(Buffer.from(bundle.wasm, "base64").equals(wasm));
assert.deepEqual(bundle.network, JSON.parse(read("network.json")));
const examples = JSON.parse(read("examples.json"));
assert.deepEqual(bundle.examples, examples);
assert.equal(new Set(examples.map((e) => e.id)).size, examples.length);
for (const example of examples) {
  if (example.id !== "compact") {
    assert.equal(example.result.generator_version, version, example.id);
  }
}

const files = readdirSync(site);
for (const file of files.filter((f) => f === "index.html" || f.endsWith(".js"))) {
  const refs = read(file).matchAll(/"\.\/([\w.-]+\.(?:json|js|css|wasm|svg))([^"#]*)/g);
  for (const [, path, query] of refs) {
    assert.ok(files.includes(path), `${file} → ${path}`);
    assert.equal(query, "?v=" + version, `${file} → ${path}`);
  }
}
console.log(`v${version} · Factorio ${catalog.version} · ${examples.length} examples · ${manifest.wasm_sha256}`);
