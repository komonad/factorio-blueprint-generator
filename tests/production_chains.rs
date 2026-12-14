//! Reproduce the seven multi-product factories with the row layout engine.
//! The game test runs with `cargo test --release --test production_chains -- --ignored --nocapture`.

#![cfg(not(target_arch = "wasm32"))]

use fbg_core::validation;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const CASES: [&str; 7] = ["q01", "q02", "q03", "q04", "q05", "q06", "q07"];

fn fixture(id: &str) -> String {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/production_chains");
    fs::read_to_string(dir.join(format!("{id}.json"))).unwrap()
}

#[test]
fn material_plans_match_the_factory_orders() {
    let mut ports = 0;
    for id in CASES {
        let source = fixture(id);
        let order: Value = serde_json::from_str(&source).unwrap();
        assert_eq!(order["attempts"], 128);
        assert_eq!(order["objective"], "area");
        assert_eq!(order["design"]["shared"], false);
        let plan: Value = serde_json::from_str(&fbg_core::plan(&source).unwrap()).unwrap();
        let targets = order["per_min"].as_object().unwrap();
        assert_eq!(plan["outputs_s"].as_object().unwrap().len(), targets.len());
        for (item, rate) in targets {
            let planned = plan["outputs_s"][item].as_f64().unwrap();
            assert!(
                (planned * 60. - rate.as_f64().unwrap()).abs() < 1e-6,
                "{id} {item}"
            );
        }
        for item in plan["inputs_s"].as_object().unwrap().keys() {
            assert!(
                order["raw"].as_array().unwrap().iter().any(|v| v == item),
                "{id} {item}"
            );
        }
        ports += targets.len();
    }
    assert_eq!(ports, 19);
}

fn save(dir: &Path, name: &str, value: &Value) -> Result<(), String> {
    fs::write(dir.join(name), value.to_string()).map_err(|e| e.to_string())
}

fn run(id: &str, dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    // The first-ranked layout is fixed before any in-game observation.
    let layout: Value =
        serde_json::from_str(&fbg_core::generate(&fixture(id))?).map_err(|e| e.to_string())?;
    save(dir, "layout.json", &layout)?;
    let options = json!({
        "native":true, "copies":1, "warmup":120, "seconds":120, "period":1,
        "arm_activity":true, "job":format!("chain-{}-{id}",std::process::id())
    });
    save(dir, "options.json", &options)?;
    let report = validation::validate(&layout, &options)?;
    save(dir, "report.json", &report)?;
    let audit = validation::audit(std::slice::from_ref(&layout), &report, &options)?;
    save(dir, "audit.json", &audit)?;
    let delivery = &report["cases"][0]["delivery"];
    if delivery["period_s"] != 1 || delivery["cycles"] != 120 {
        return Err("incomplete delivery window".into());
    }
    let metrics = &layout["metrics"];
    println!(
        "{id}  trial {}  {}×{}  {} machines  {} outputs",
        layout["search"]["trial"],
        metrics["width"],
        metrics["height"],
        metrics["machines"],
        delivery["ports"]
    );
    Ok(())
}

#[test]
#[ignore = "Requires Factorio, Editor Extensions and flib"]
fn every_factory_delivers_to_a_rate_limited_receiver() {
    validation::locate().unwrap();
    let root = PathBuf::from(std::env::var_os("FBG_HOME").unwrap_or_else(|| ".".into()))
        .join(".work/production-chains")
        .join(std::process::id().to_string());
    println!("Evidence in {}", root.display());
    let mut failed = Vec::new();
    for id in CASES {
        if let Err(reason) = run(id, &root.join(id)) {
            failed.push(format!("{id} {reason}"));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}
