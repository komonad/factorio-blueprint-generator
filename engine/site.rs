//! Package a static site and an offline HTML document using the same engine.

use data_encoding::BASE64;
use serde_json::{json, Value};
use std::error::Error;
use std::{fs, path::Path};

#[path = "site/reference.rs"]
mod reference;

const PAPER_URL: &str = "https://komonad.github.io/factorio-blueprint-generator/paper/";

const ASSETS: &[&str] = &[
    "style.css",
    "equipment.css",
    "icons.svg",
    "favicon.svg",
    "worker.js",
];

fn examples() -> Result<Value, Box<dyn Error>> {
    let mut items = Vec::new();
    for (key, title) in [
        ("science-compact", "六色科技包"),
        ("science-normal", "六色科技包 · 普通品质"),
        ("duo", "红绿科技包"),
        ("duo-normal", "红绿科技包 · 普通品质"),
        ("circuits-normal", "高级电路与处理器 · 普通品质"),
        ("circuit", "电路板"),
        ("steel", "钢"),
        ("planet-vulcanus", "祝融星 · 冶金科技包"),
        ("mixed-supply", "铜缆"),
        ("cryogenic", "低温科技包 · 单条成品带"),
        ("propellants", "推进器燃料与氧化剂"),
        ("science-narrow", "六色科技包 · 70 格"),
        ("science-61", "六色科技包 · 61 格"),
    ] {
        let mut config: Value =
            serde_json::from_str(&fs::read_to_string(format!("examples/{key}.json"))?)?;
        for k in ["strict", "warmup", "seconds", "copies", "sample"] {
            config.as_object_mut().unwrap().remove(k);
        }
        config
            .as_object_mut()
            .unwrap()
            .entry("seed")
            .or_insert(json!(0));
        let result: Value = serde_json::from_str(
            &fbg_core::generate(&config.to_string()).map_err(|e| format!("{key} · {e}"))?,
        )?;
        let focus = match key {
            "science-compact" => "限制接口宽度和进料带数，搜索六条生产链共用的紧凑布局。",
            "science-normal" => "按 87% 的设备负载规划余量，让六条生产链共用连续的原料入口。",
            "duo" => "合计两种科技包的中间品需求，安排齿轮生产和分送。",
            "duo-normal" => "按各排组装机的消耗分配原料，让红绿科技包每分钟各出 3,600 个。",
            "circuits-normal" => "在满足处理器用量后，每分钟还要向厂外供应 1,440 块高级电路。",
            "circuit" => "从熔融金属铸造铜线和铁板，为电路板分配设备和插件。",
            "steel" => "按造价筛选铸造设备和插件组合。",
            "planet-vulcanus" => "将钨矿分给两条加工线，再把钨板和碳化钨送入铸造厂。",
            "mixed-supply" => "铜板每秒限供 20 块，用熔融铜补足差额，分两条车道合流。",
            "propellants" => "融冰供水，连接两种推进剂的独立管网。",
            _ => "",
        };
        items.push(json!({"id":key,"title":title,"focus":focus,"config":config,"result":result}));
    }
    items.push(reference::entry()?);
    Ok(Value::Array(items))
}

fn inline(
    dir: &Path,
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
    Ok(read("index.html")?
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
    let wasm = fs::read(path)
        .map_err(|e| format!("build wasm32-unknown-unknown --lib --release first · {e}"))?;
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
    fs::write(site.join("index.html"), index)?;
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
    let examples = examples()?;
    fs::write(site.join("examples.json"), serde_json::to_vec(&examples)?)?;
    fs::copy("examples/network.json", site.join("network.json"))?;
    let doc = inline(&site, &modules, &wasm, examples)?;
    let filename = root.join("Factorio-Blueprint-Generator.html");
    fs::write(&filename, doc)?;
    println!("{} · {}", site.display(), filename.display());
    Ok(())
}
