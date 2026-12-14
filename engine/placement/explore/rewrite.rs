//! Revise a single geometric decision at the tightest production unit.
//! A revision reuses the original floor and leaves unrelated recipes intact.

use super::{json, Job, Plan, Twister, Value};
use crate::synthesis::Block;

fn kind(block: &Block) -> &'static str {
    if block.kind != "row" {
        return block.kind;
    }
    for (field, kind) in [
        ("opposed", "opposed"),
        ("switch", "switch"),
        ("bridge", "bridge"),
        ("flanks", "flank"),
        ("branches", "multi-output"),
        ("chain", "direct"),
    ] {
        let v = &block.details[field];
        if !v.is_null()
            && v != false
            && v != 0
            && v.as_array().is_none_or(|items| !items.is_empty())
        {
            return kind;
        }
    }
    "row"
}

fn alternatives(job: &Job, plan: &Plan, block: &Block) -> Vec<Value> {
    let mut edits = Vec::new();
    let Some(item) = block.details["item"]
        .as_str()
        .or_else(|| block.cell.outputs.first().map(|f| f.name.as_str()))
    else {
        return edits;
    };
    if plan.inputs_s.contains_key(item)
        || item.contains('|')
        || matches!(block.kind, "goal" | "join" | "fork")
    {
        return edits;
    }
    let cfg = &job.design;
    let mut offer = |key: &str, v: Value| {
        edits.push(if cfg[key] == v {
            json!([])
        } else {
            json!([[item, key, v]])
        });
    };
    let op = kind(block);
    let tracks = block.details["tracks"].as_array().map_or(0, Vec::len);
    if op == "perimeter" || block.kind == "row" && tracks >= 2 {
        for mode in ["forward", "compact", "counter", "perimeter"] {
            if cfg["feed_mode"] != mode {
                offer("feed_mode", json!(mode));
            }
        }
    }
    match op {
        "opposed" => {
            if !block.full.is_empty() {
                offer("independent_feeds", json!(true));
            }
            offer("opposed", json!(0));
        }
        "switch" => offer("switches", json!(false)),
        "island" => offer("islands", json!(false)),
        "fan" => {
            if cfg["serial_feeds"] == true {
                offer("recessed_feeds", json!(cfg["recessed_feeds"] != true));
            }
            offer("fold", json!(false));
        }
        "star" => offer("star", json!(false)),
        "flank" => offer("casters", json!(0)),
        "bridge" => offer("bridge", json!(0)),
        "multi-output" => {
            let n = block.cell.outputs.len();
            if n > 2 {
                let chain = block.details["chain"]
                    .as_array()
                    .is_some_and(|c| !c.is_empty());
                offer(if chain { "outlets" } else { "bulk_outlets" }, json!(n - 1));
            } else {
                offer("pair", json!(false));
            }
        }
        "direct" => offer("direct", json!(false)),
        "row" if cfg["casters"] != 3 && plan.processes[block.cell.step].inputs.len() > 1 => {
            offer("casters", json!(3))
        }
        _ => (),
    }
    let towers = cfg["towers"].as_u64().unwrap_or(0);
    if towers >= 4 && !matches!(op, "fan" | "star" | "island") {
        offer("towers", json!(towers - 2));
    }
    edits
}

pub(super) fn revise(job: &Job, plan: &Plan, block: &Block, rng: &mut Twister) -> Option<Job> {
    let mut edits = alternatives(job, plan, block);
    if edits.is_empty() {
        return None;
    }
    let mut revised = job.clone();
    revised
        .design
        .insert("choices".into(), edits.swap_remove(rng.index(edits.len())));
    Some(revised)
}
