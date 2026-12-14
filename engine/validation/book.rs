//! Pack audited layouts in their input order. The optional import checks each
//! slot's entity inventory and label with the same game installation.
use super::{digest, Lab, Result};
use crate::{catalog::data, exchange, ranking};
use serde_json::{json, Value};
use std::collections::BTreeSet;

const CONTROL: &str = include_str!("lua/book.lua");

fn assemble(entries: Vec<Value>, label: &str) -> Result<String> {
    let first = entries.first().ok_or("蓝图书至少需要一个条目")?;
    let mut doc = json!({"item":"blueprint-book","label":label,"active_index":0,
        "version":first["blueprint"]["version"]});
    if let Some(icons) = first["blueprint"].get("icons") {
        doc["icons"] = icons.clone();
    }
    doc["blueprints"] = Value::Array(entries);
    let root = json!({"blueprint_book":doc});
    let encoded = exchange::encode(&root);
    if exchange::decode(&encoded)? != root {
        return Err("蓝图书编码校验失败".into());
    }
    Ok(encoded)
}

/// Audit every entry independently so a book can contain different target
/// products, surfaces and sampling windows.
pub fn book(archives: &[Value], options: &Value) -> Result<Value> {
    for key in ["fresh", "offline"] {
        if options.get(key).is_some_and(|v| !v.is_boolean()) {
            return Err(format!("{key} 需要布尔值"));
        }
    }
    let label = options
        .get("label")
        .map(super::text)
        .transpose()?
        .unwrap_or("Factorio Blueprint Generator");
    if label.trim().is_empty() {
        return Err("蓝图书名称不能为空".into());
    }
    let mut entries = Vec::new();
    let mut specs = Vec::new();
    let mut seen = BTreeSet::new();
    for (i, a) in archives.iter().enumerate() {
        let table = ranking::rank(std::slice::from_ref(a), &json!({}))?;
        let row = &table["candidates"][0];
        let name = super::text(&row["name"])?;
        let checksum = super::text(&row["sha256"])?;
        if !seen.insert(checksum.to_string()) {
            return Err(format!("蓝图重复 · {name}"));
        }
        let m = &row["metrics"];
        let title = format!(
            "{name} · {}×{} · {} arms",
            m["depth"], m["interface_width"], m["arms"]
        );
        let mut raw = exchange::decode(super::text(&a["layout"]["blueprint"])?)?;
        raw["blueprint"]["label"] = json!(title);
        raw["index"] = json!(i);
        entries.push(raw);
        specs.push(
            json!({"source":name,"label":title,"sha256":checksum,"counts":m["frame"]["counts"]}),
        );
    }
    let encoded = assemble(entries, label)?;
    let mut out = json!({"book":encoded,"sha256":digest(encoded.as_bytes()),"label":label,"entries":specs,"verified":false});
    if options["offline"] != true {
        let job = options
            .get("job")
            .map(super::text)
            .transpose()?
            .unwrap_or("book");
        let lab = Lab::new(job)?;
        let actual = lab.benchmark(
            CONTROL,
            &json!({"text":encoded,"entries":specs}),
            3,
            options["fresh"] == true,
        )?;
        if actual["entries"] != archives.len() || actual["version"]["base"] != data().version {
            return Err("蓝图书导入数量或游戏版本不符".into());
        }
        out["version"] = actual["version"].clone();
        out["dependencies"] = json!(lab.dependencies);
        out["control_sha256"] = json!(digest(CONTROL.as_bytes()));
        out["verified"] = json!(true);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn book_preserves_labels_and_slot_order() {
        let entries = ["z", "a"]
            .into_iter()
            .enumerate()
            .map(|(i, k)| json!({"index":i,"blueprint":{"label":k,"version":10}}))
            .collect::<Vec<_>>();
        let raw = exchange::decode(&assemble(entries.clone(), "example").unwrap()).unwrap();
        assert_eq!(raw["blueprint_book"]["blueprints"], json!(entries));
        assert_eq!(raw["blueprint_book"]["active_index"], 0);
    }
    #[test]
    fn offline_book_still_requires_evidence() {
        assert!(book(&[], &json!({"offline":true})).is_err());
        assert!(book(
            &[json!({"name":"one","layout":{"verified":true}})],
            &json!({"offline":true})
        )
        .is_err());
    }
}
