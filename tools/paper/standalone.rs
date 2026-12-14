//! Standalone layout plates use the same paths, port geometry and palette as the paper.

use super::*;
use std::sync::OnceLock;

fn names() -> &'static Value {
    static NAMES: OnceLock<Value> = OnceLock::new();
    NAMES.get_or_init(|| {
        serde_json::from_str(include_str!("../../fbg/resources/labels.json")).unwrap()
    })
}

pub(super) fn caption(e: &Value) -> &str {
    let name = e["name"].as_str().unwrap_or_default();
    let recipe = e["recipe"].as_str().unwrap_or_default();
    if e["control_behavior"]["set_recipe"] == true {
        return "切配方";
    }
    if recipe.is_empty() {
        return match name {
            "beacon" => "塔",
            "substation" => "变电",
            "roboport" => "机器人站",
            "electric-furnace" => "电炉",
            "heating-tower" => "供热",
            "ee-infinity-accumulator-primary-output" => "电源",
            _ => "",
        };
    }
    match recipe {
        "electronic-circuit" => "绿板",
        "advanced-circuit" => "红板",
        "processing-unit" => "蓝板",
        "casting-iron" => "铁板",
        "casting-copper" => "铜板",
        "casting-steel" => "钢材",
        "transport-belt" => "黄带",
        "inserter" => "机械臂",
        "iron-gear-wheel" => "齿轮",
        _ => {
            let label = names()[recipe].as_str().unwrap_or(recipe);
            if let Some((_, short)) = label.split_once('（') {
                if let Some(short) = short.strip_suffix('）').filter(|v| v.chars().count() <= 3) {
                    return short;
                }
            }
            label.strip_prefix("浇铸").unwrap_or(label)
        }
    }
}

pub(super) fn extent(bp: &Value) -> Result<[f64; 4], String> {
    let entities = bp["blueprint"]["entities"]
        .as_array()
        .filter(|es| !es.is_empty())
        .ok_or("expected one nonempty blueprint")?;
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for e in entities {
        let name = e["name"].as_str().ok_or("entity name missing")?;
        let (w, h) = geometry::footprint(name, dir(e));
        for (axis, (key, span)) in [("x", w), ("y", h)].into_iter().enumerate() {
            let pos = e["position"][key]
                .as_f64()
                .ok_or("entity position missing")?;
            lo[axis] = lo[axis].min(pos - span as f64 / 2.);
            hi[axis] = hi[axis].max(pos + span as f64 / 2.);
        }
    }
    Ok([lo[0], lo[1], hi[0] - lo[0], hi[1] - lo[1]])
}

fn render(bp: &Value, overview: bool) -> Result<String, String> {
    let bounds = extent(bp)?;
    let tile = if overview { 4.8 } else { 28. };
    let edge = tile * 0.72;
    let w = bounds[2] * tile + 2. * edge;
    let h = bounds[3] * tile + 2. * edge;
    let scale = if overview { 4.0 } else { 1.0 };
    let width = (w * scale).round() as usize;
    let height = (h * scale).round() as usize;
    let mut f = DiagramSvg {
        svg: format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w:.2} {h:.2}" width="{width}" height="{height}" font-family="Microsoft YaHei, Noto Sans CJK SC, Source Han Sans SC, PingFang SC, Arial, sans-serif"><title>工厂布局 · {:.0} × {:.0}</title><rect width="100%" height="100%" fill="white"/>"#,
            bounds[2], bounds[3]
        ),
        panels: 0,
    };
    f.draw_panel(bp, [edge, edge], tile, bounds, true);
    Ok(f.finish())
}

pub(super) fn run(args: &[std::ffi::OsString]) -> Result<(), String> {
    if args.len() < 2 || args.len() > 3 || args.get(2).is_some_and(|flag| flag != "--overview") {
        return Err("usage: paper-figures INPUT.txt OUTPUT.svg [--overview]".into());
    }
    let path = Path::new(&args[1]);
    if path.extension().is_none_or(|ext| ext != "svg") {
        return Err("output must end in .svg".into());
    }
    let raw = fs::read_to_string(&args[0]).map_err(|e| e.to_string())?;
    let bp = exchange::decode(&raw)?;
    let svg = render(&bp, args.len() == 3)?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    fs::write(path, svg).map_err(|e| e.to_string())?;
    println!("{}", path.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn translated_extent_and_labels() {
        let bp = serde_json::json!({"blueprint":{"entities":[
            {"name":"substation","position":{"x":-1,"y":2}},
            {"name":"assembling-machine-3","recipe":"automation-science-pack","position":{"x":1.5,"y":2.5}}
        ]}});
        assert_eq!(extent(&bp).unwrap(), [-2., 1., 5., 3.]);
        assert!(render(&bp, false).unwrap().contains("红瓶"));
        assert!(!render(&bp, true).unwrap().contains("红瓶"));
    }
}
