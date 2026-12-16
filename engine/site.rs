//! Package a static site and an offline HTML document using the same engine.

use data_encoding::BASE64;
use serde_json::{json, Value};
use std::error::Error;
use std::{fs, path::Path};

#[path = "site/reference.rs"]
mod reference;
#[path = "site/release.rs"]
mod release;

const PAPER_URL: &str = "https://komonad.github.io/factorio-blueprint-generator/paper/";

const ASSETS: &[&str] = &[
    "style.css",
    "equipment.css",
    "icons.svg",
    "favicon.svg",
    "worker.js",
];

// A link-only preview remains addressable by its stable documentation URL.
const EXAMPLES: &[(&str, &str, Option<&str>)] = &[
    (
        "science-legendary",
        "六色科技包 · 传说设备",
        Some("按 10 级增产科技计算各支路需求，在 59 格内安排三条煤带和九条石矿带。"),
    ),
    (
        "science-normal",
        "六色科技包 · 普通设备",
        Some("按 87% 的计划负载分配设备，要求机器人网络连通。"),
    ),
    (
        "iron-smelting",
        "钢炉炼铁 · 普通设备",
        Some("普通品质钢炉每分钟交付 3,600 块铁板。长短臂共用进出带，切换进矿堆叠可比较两排和四排布局。"),
    ),
    (
        "circuits-normal",
        "电路联产 · 普通设备",
        Some("集成电路同时供应处理器和出口，按两路总需求分配设备。"),
    ),
    (
        "rocket-supplies",
        "火箭零件原料联产 · 新地星",
        Some("处理器、轻质框架和火箭燃料各 14,400 件/分。按炼油产物的收支分配两种固体燃料配方。"),
    ),
    (
        "planet-vulcanus",
        "冶金科技包",
        Some("在五条钨矿带和一条煤带的供给下，比较直插和传送带供料的占地。"),
    ),
    (
        "fulgora-scrap",
        "电磁科技包",
        Some("只输入废料和重油。按 10 级废料回收科技计算随机产出，分拣后将余料送回回收机。"),
    ),
    (
        "cryogenic",
        "低温科技包",
        Some("回用氟酮，每座供热塔预装两组固体燃料，升温后由厂内补给。"),
    ),
    ("science-compact", "六色科技包 · 59 格", None),
    ("science-narrow", "六色科技包 · 70 格", None),
    ("science-61", "六色科技包 · 61 格", None),
];

fn config(key: &str) -> Result<Value, Box<dyn Error>> {
    let mut config: Value =
        serde_json::from_str(&fs::read_to_string(format!("examples/{key}.json"))?)?;
    let settings = config.as_object_mut().ok_or("expected an example object")?;
    for k in ["strict", "warmup", "seconds", "copies", "sample", "period"] {
        settings.remove(k);
    }
    settings.entry("seed").or_insert(json!(0));
    Ok(config)
}

fn examples() -> Result<Value, Box<dyn Error>> {
    let mut items = Vec::new();
    for &(id, title, focus) in EXAMPLES {
        let config = config(id)?;
        let result: Value = serde_json::from_str(
            &fbg_core::generate(&config.to_string()).map_err(|e| format!("{id} · {e}"))?,
        )?;
        items.push(json!({
            "id": id, "title": title, "focus": focus.unwrap_or_default(), "hidden": focus.is_none(),
            "config": config, "result": result
        }));
    }
    items.push(reference::entry()?);
    Ok(Value::Array(items))
}

fn inline(
    dir: &Path,
    index: &str,
    modules: &[String],
    wasm: &[u8],
    examples: Value,
) -> Result<String, Box<dyn Error>> {
    let read = |file: &str| fs::read_to_string(dir.join(file));
    let mut imports = serde_json::Map::new();
    for key in modules {
        let mut code = read(&format!("{key}.js"))?.replace("./icons.svg#", "#fbg-icon-");
        for dep in modules {
            code = code.replace(&format!("\"./{dep}.js\""), &format!("\"fbg-{dep}\""));
        }
        imports.insert(
            format!("fbg-{key}"),
            json!(format!(
                "data:text/javascript;base64,{}",
                BASE64.encode(code.as_bytes())
            )),
        );
    }
    let mapping = json!({"imports":imports});
    let network: Value = serde_json::from_str(&read("network.json")?)?;
    let data = json!({"worker":read("worker.js")?,"wasm":BASE64.encode(wasm),"examples":examples,"network":network})
        .to_string()
        .replace('<', "\\u003c");
    let sprite = read("icons.svg")?
        .replace("<svg ", "<svg style=\"display:none\" ")
        .replace(" id=\"", " id=\"fbg-icon-");
    let css = read("style.css")? + "\n" + &read("equipment.css")?;
    let favicon = format!(
        "data:image/svg+xml;base64,{}",
        BASE64.encode(read("favicon.svg")?.as_bytes())
    );
    Ok(index
        .replace("./favicon.svg", &favicon)
        .replace(r#"<link rel="stylesheet" href="./equipment.css" />"#, "")
        .replace("./paper/", PAPER_URL)
        .replace(
            r#"<link rel="stylesheet" href="./style.css" />"#,
            &format!("<style>{css}</style>"),
        )
        .replace(
            r#"<script type="module" src="./app.js"></script>"#,
            &format!(
                r#"<script type="importmap">{mapping}</script>
  <script>globalThis.fbgBundle={data}</script>
  <script type="module">import "fbg-app"</script>"#
            ),
        )
        .replace("<body>", &format!("<body>{sprite}")))
}

fn main() -> Result<(), Box<dyn Error>> {
    let root = Path::new("dist");
    let site = root.join("web");
    let mut path = "target/wasm32-unknown-unknown/release/fbg_core.wasm".to_owned();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--wasm" => path = args.next().ok_or("missing wasm path")?,
            _ => return Err("usage: fbg-web [--wasm FILE]".into()),
        }
    }
    let history = release::history()?;
    let catalog: Value = serde_json::from_str(&fbg_core::catalog())?;
    let game = catalog["version"]
        .as_str()
        .ok_or("missing game data version")?;
    let wasm = fs::read(path)
        .map_err(|e| format!("build wasm32-unknown-unknown --lib --release first · {e}"))?;
    let examples = examples()?;
    fs::create_dir_all(&site)?;
    let mut index = fs::read_to_string("web/index.html")?;
    for file in [
        "factorio-blueprint-generator.pdf",
        "factorio-blueprint-generator-en.pdf",
    ] {
        let source = Path::new("output/pdf").join(file);
        if source.try_exists()? {
            let papers = site.join("paper");
            fs::create_dir_all(&papers)?;
            fs::copy(source, papers.join(file))?;
        } else {
            index = index.replace(&format!("./paper/{file}"), &format!("{PAPER_URL}{file}"));
        }
    }
    for name in ASSETS {
        fs::copy(Path::new("web").join(name), site.join(name))?;
    }
    let mut modules = Vec::new();
    for entry in fs::read_dir("web")? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_file()
            && path.extension().is_some_and(|v| v == "js")
            && entry.file_name() != "worker.js"
        {
            fs::copy(&path, site.join(entry.file_name()))?;
            modules.push(path.file_stem().unwrap().to_string_lossy().into_owned());
        }
    }
    modules.sort();
    fs::write(site.join("fbg.wasm"), &wasm)?;
    fs::write(site.join("examples.json"), serde_json::to_vec(&examples)?)?;
    fs::copy("examples/network.json", site.join("network.json"))?;
    let offline_index = release::page(&index, &history, game, None);
    let doc = inline(&site, &offline_index, &modules, &wasm, examples)?;
    let filename = root.join("Factorio-Blueprint-Generator.html");
    fs::write(&filename, &doc)?;
    let download = format!(
        "Factorio-Blueprint-Generator-{}.html",
        fbg_core::GENERATOR_VERSION
    );
    fs::write(site.join(&download), doc)?;
    let page = release::page(&index, &history, game, Some(&download));
    fs::write(site.join("index.html"), release::cache_keys(page, &modules))?;
    for name in modules
        .iter()
        .map(|s| format!("{s}.js"))
        .chain(["worker.js".to_owned()])
    {
        let path = site.join(name);
        fs::write(
            &path,
            release::cache_keys(fs::read_to_string(&path)?, &modules),
        )?;
    }
    use sha2::{Digest, Sha256};
    let manifest = json!({"version":fbg_core::GENERATOR_VERSION,"game_version":game,"wasm_sha256":format!("{:x}",Sha256::digest(&wasm)),"offline":download,"releases":history});
    fs::write(
        site.join("version.json"),
        serde_json::to_vec_pretty(&manifest)?,
    )?;
    println!("{} · {}", site.display(), filename.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gallery_inputs_are_available_in_the_editor() {
        let catalog: Value = serde_json::from_str(&fbg_core::catalog()).unwrap();
        let items = catalog["items"].as_array().unwrap();
        for &(id, _, _) in EXAMPLES {
            let job = config(id).unwrap();
            if let Some(raw) = job["raw"].as_array() {
                for name in raw {
                    assert!(
                        items.iter().any(|item| item["name"] == *name),
                        "{id} · {name}"
                    );
                }
            }
        }
        let scrap = items.iter().find(|item| item["name"] == "scrap").unwrap();
        assert_eq!(scrap["surfaces"], json!([]));
    }

    #[test]
    fn scrap_recovery_keeps_only_requested_exports() {
        let job = config("fulgora-scrap").unwrap();
        let report = fbg_core::plan(&job.to_string()).unwrap();
        let plan: Value = serde_json::from_str(&report).unwrap();
        let inputs = plan["inputs_s"].as_object().unwrap();
        assert_eq!(inputs.len(), 2);
        assert!(inputs.contains_key("scrap") && inputs.contains_key("heavy-oil"));
        assert_eq!(
            plan["outputs_s"],
            json!({"electromagnetic-science-pack": 480.0})
        );
        assert!(!plan["recycle_s"].as_object().unwrap().is_empty());
        assert_eq!(plan["layout_limitations"], json!([]));
    }

    #[test]
    fn gallery_preserves_the_default_and_documentation_links() {
        let (visible, linked): (Vec<_>, Vec<_>) = EXAMPLES
            .iter()
            .copied()
            .partition(|(_, _, focus)| focus.is_some());
        let visible: Vec<_> = visible.into_iter().map(|v| v.0).collect();
        let linked: Vec<_> = linked.into_iter().map(|v| v.0).collect();
        assert_eq!(
            visible,
            [
                "science-legendary",
                "science-normal",
                "iron-smelting",
                "circuits-normal",
                "rocket-supplies",
                "planet-vulcanus",
                "fulgora-scrap",
                "cryogenic"
            ]
        );
        assert_eq!(linked, ["science-compact", "science-narrow", "science-61"]);
        for &(id, _, _) in EXAMPLES {
            let job = config(id).unwrap();
            assert!(job["seed"].is_u64());
            assert!(job.get("warmup").is_none() && job.get("seconds").is_none());
        }
    }
}
