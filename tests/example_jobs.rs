//! Exercise the public JSON entry points with the exact shipped inputs.
use serde_json::Value;
use std::{fs, path::Path};

#[test]
fn example_jobs_balance_with_their_declared_material_boundaries() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    let mut jobs = 0;
    let mut closed = 0;
    for path in fs::read_dir(folder).unwrap().map(|p| p.unwrap().path()) {
        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        let source = fs::read_to_string(&path).unwrap();
        let config: Value = serde_json::from_str(&source).unwrap();
        let parsed = if config.get("sites").is_some() {
            fbg_core::network(&source, false)
        } else {
            fbg_core::plan(&source)
        }
        .unwrap_or_else(|msg| panic!("{}: {msg}", path.display()));
        let result: Value = serde_json::from_str(&parsed).unwrap();
        if let Some(items) = config["recycle"].as_array() {
            for item in items {
                let k = item.as_str().unwrap();
                assert!(
                    result["recycle_s"][k].as_f64().is_some_and(|q| q > 0.),
                    "{}: {k}",
                    path.display()
                );
                assert!(result["outputs_s"].get(k).is_none());
                closed += 1;
            }
        }
        jobs += 1;
    }
    assert!(jobs > 0 && closed > 0);
}
