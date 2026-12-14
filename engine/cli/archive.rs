//! File adapters for single blueprints and measured archives.
use super::{files, json, status, validation, Args, Result, Value, ACCEPTED};
use std::path::Path;

fn input(path: &Path) -> Result<Value> {
    let raw = files::read(path)?;
    let raw = raw.trim_start_matches('\u{feff}').trim();
    if raw.starts_with('0') {
        Ok(json!(raw))
    } else {
        files::parse(raw)
    }
}

fn folder(path: &Path) -> Option<&Path> {
    if path.is_dir() {
        Some(path)
    } else {
        path.parent()
            .filter(|_| path.file_name().is_some_and(|s| s == "layout.json"))
    }
}

fn sibling(path: &Path, key: &str) -> Result<Option<Value>> {
    folder(path)
        .map(|p| p.join(format!("{key}.json")))
        .filter(|p| p.is_file())
        .map(|p| files::file(&p))
        .transpose()
}

fn source(path: &Path) -> Result<Value> {
    if path.is_dir() {
        if let Some(layout) = sibling(path, "layout")? {
            return Ok(layout);
        }
        if path.join("validation.json").is_file() {
            return files::archived_layout(path);
        }
        return input(&path.join("blueprint.txt"));
    }
    input(path)
}

fn load(path: &Path, timing: bool) -> Result<Value> {
    let mut layout = source(path)?;
    if layout["layout"]["blueprint"].is_string() && layout["measurement"].is_object() {
        return Ok(layout);
    }
    if !layout["blueprint"].is_string() {
        return Err("需要含测量与布局的归档".into());
    }
    if let Some(p) = folder(path)
        .map(|p| p.join("blueprint.txt"))
        .filter(|p| p.is_file())
    {
        if files::read(&p)?.trim() != layout["blueprint"].as_str().unwrap().trim() {
            return Err("blueprint.txt 与 layout.json 交换串不同".into());
        }
    }
    let name = folder(path)
        .and_then(Path::file_name)
        .and_then(|n| n.to_str())
        .or_else(|| layout["id"].as_str())
        .or_else(|| path.file_stem().and_then(|n| n.to_str()))
        .unwrap_or("layout")
        .to_owned();
    let mut a = json!({"name":name});
    for key in ["measurement", "options", "job"] {
        if layout[key].is_object() {
            a[key] = layout[key].take();
        } else if let Some(v) = sibling(path, key)? {
            a[key] = v;
        }
    }
    if !a["measurement"].is_object() && !timing {
        if layout["source"] == "archive" {
            return Err(
                "历史探针记录可恢复出口目标，排序和打包需要通过当前版本的 validate 复验".into(),
            );
        }
        return Err("缺少 measurement.json 或内嵌的实测报告".into());
    }
    a["layout"] = layout;
    Ok(a)
}

fn archives(args: &Args) -> Result<Vec<Value>> {
    if args.paths.is_empty() {
        return Err("至少提供一个实测归档目录或内嵌实测的布局文件".into());
    }
    let timing = args.op == "rank" && args.config["timing"].is_string();
    args.paths
        .iter()
        .map(|p| load(p, timing).map_err(|e| format!("{} · {e}", p.display())))
        .collect()
}

pub(super) fn regularize(args: &Args) -> Result<u8> {
    let path = args.at_most_one()?.unwrap_or_else(|| Path::new("-"));
    let raw = source(path)?;
    let radius =
        usize::try_from(args.config["radius"].as_u64().unwrap_or(3)).map_err(|_| "规整半径过大")?;
    let mut layout = fbg_core::normalize::regularize(&raw, radius)?;
    let changed = layout["normalization"]["moved"] != 0;
    let destination = files::directory(args);
    if changed
        && destination.is_some_and(|dir| {
            ["verification.json", "validation.json"]
                .iter()
                .any(|name| dir.join(name).is_file())
        })
    {
        return Err("输出目录已有其他测量记录，请另选目录保留原始证据".into());
    }
    let job = match sibling(path, "job")? {
        Some(job) => job,
        None if raw["source"] == "archive" => sibling(path, "replay")?.unwrap_or(Value::Null),
        None => Value::Null,
    };
    let settings = || -> Result<Value> {
        if raw["options"].is_object() {
            Ok(raw["options"].clone())
        } else {
            Ok(sibling(path, "options")?.unwrap_or_else(|| json!({})))
        }
    };
    let prior = if !args.verify && !changed {
        if raw["measurement"].is_object() {
            Some(raw["measurement"].clone())
        } else {
            sibling(path, "measurement")?
        }
    } else {
        None
    };
    files::bind_measurement(&mut layout, None);
    let check = if args.verify {
        if !layout["sinks"].is_array() && !layout["outputs_s"].is_object() {
            return Err("交换串中没有产量目标，--verify 需要带出口声明的布局".into());
        }
        let mut base = settings()?;
        files::merge(&mut base, &json!({"job":"regularize"}))?;
        let options = files::options(args, base)?;
        let report = validation::validate(&layout, &options)?;
        Some((report, options))
    } else if let Some(report) = prior {
        let options = settings()?;
        match validation::audit(std::slice::from_ref(&layout), &report, &options) {
            Ok(_) => Some((report, options)),
            Err(reason) => {
                layout["normalization"]["evidence_error"] = json!(reason);
                None
            }
        }
    } else {
        None
    };
    if check.is_none() && destination.is_some_and(|dir| dir.join("measurement.json").is_file()) {
        return Err("输出目录包含无法沿用的实测记录，请另选目录".into());
    }
    let code = check.as_ref().map_or(ACCEPTED, |(r, _)| status(r));
    files::generated(args, layout, &job, check)?;
    Ok(code)
}

pub(super) fn rank(args: &Args) -> Result<u8> {
    let entries = archives(args)?;
    let mut settings = args.config.clone();
    for (key, file) in [
        ("policy", "job.json"),
        ("timing", "benchmark.json"),
        ("repetitions", "benchmark.json"),
        ("reference", "layout.json"),
    ] {
        if let Some(v) = args.config[key].as_str() {
            let p = Path::new(v);
            let data = if key == "reference" {
                source(p)?
            } else {
                files::source(Some(p), file, false)?
            };
            settings[key] = if key == "repetitions" && data.is_object() {
                json!([data])
            } else {
                data
            };
        }
    }
    let table = fbg_core::ranking::rank(&entries, &settings)?;
    if let Some(v) = args.config["catalog"].as_str() {
        let path = Path::new(v);
        if args.output.as_deref() == Some(path) || v == "-" {
            return Err("对比网页需要单独的 HTML 文件".into());
        }
        files::write(path, &catalog(&table))?;
    }
    files::result(args, "ranking.json", &table)?;
    Ok(ACCEPTED)
}

pub(super) fn catalog(table: &Value) -> String {
    let data = table
        .to_string()
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026");
    include_str!("ranking.html").replace("__TABLE__", &data)
}

pub(super) fn book(args: &Args) -> Result<u8> {
    let entries = archives(args)?;
    let options = files::options(args, json!({}))?;
    let mut report = validation::book(&entries, &options)?;
    if args
        .output
        .as_deref()
        .and_then(Path::extension)
        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
    {
        files::result(args, "book.json", &report)?;
    } else {
        let text = report["book"].take();
        report.as_object_mut().unwrap().remove("book");
        files::plain(args, "book.txt", text.as_str().ok_or("缺少蓝图书交换串")?)?;
        if let Some(dir) = files::directory(args) {
            files::document(&dir.join("book.json"), &report)?;
        } else if let Some(file) = &args.output {
            files::document(&file.with_extension("json"), &report)?;
        }
    }
    Ok(ACCEPTED)
}
