//! Opposite machines may share both pickup tiles and discharge tiles. Check
//! the encoded contacts as well as the dimensions selected by the search.

use fbg_core::{exchange, generate};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

fn line(stacked: bool) -> Value {
    let mut cfg: Value =
        serde_json::from_str(include_str!("../examples/iron-smelting.json")).unwrap();
    cfg["belts"]["input"]["stacked"] = json!(stacked);
    cfg["attempts"] = json!(16);
    cfg
}

fn layout(cfg: &Value) -> Value {
    serde_json::from_str(&generate(&cfg.to_string()).unwrap()).unwrap()
}

#[test]
fn facing_hands_share_tracks_and_leave_space_for_poles() {
    for (stacked, width, height, turns) in [(false, 52, 16, 4), (true, 97, 8, 2)] {
        let mut cfg = line(stacked);
        let result = layout(&cfg);
        let metrics = &result["metrics"];
        assert_eq!(metrics["width"], width);
        assert_eq!(metrics["height"], height);
        assert_eq!(metrics["area"], width * height);
        assert_eq!(metrics["turns"], turns);
        assert_eq!(metrics["output_arm_pairs"], 48);
        assert_eq!(metrics["unpaired_output_arms"], 0);
        assert_eq!(metrics["input_belts"], 2);
        assert_eq!(metrics["machines"], 96);
        assert_eq!(metrics["counts"]["long-handed-inserter"], 96);
        assert_eq!(metrics["counts"]["bulk-inserter"], 96);
        assert!(metrics["used_fraction"].as_f64().unwrap() > 0.94);
        assert_eq!(result["ports"].as_array().unwrap().len(), 3);
        let ore = result["ports"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["item"] == "iron-ore")
            .unwrap();
        assert_eq!(ore["stack_limit"], if stacked { 2 } else { 1 });
        let doc = exchange::decode(result["blueprint"].as_str().unwrap()).unwrap();
        let entities = doc["blueprint"]["entities"].as_array().unwrap();
        let mut floors = BTreeSet::new();
        let mut belts = BTreeSet::new();
        let mut loads = BTreeMap::new();
        let mut hands = Vec::new();
        let mut reach = BTreeSet::new();
        for e in entities {
            let x = e["position"]["x"].as_f64().unwrap().floor() as i32;
            let y = e["position"]["y"].as_f64().unwrap().floor() as i32;
            match e["name"].as_str().unwrap() {
                "steel-furnace" => {
                    for dx in [-1, 0] {
                        for dy in [-1, 0] {
                            floors.insert((x + dx, y + dy));
                        }
                    }
                }
                "ee-infinity-loader" if e["type"] == "output" => {
                    let item = e["filters"][0]["name"].as_str().unwrap();
                    assert_eq!(
                        e["belt_stack_size_override"],
                        if stacked && item == "iron-ore" { 2 } else { 1 }
                    );
                }
                "turbo-transport-belt" | "turbo-underground-belt" => {
                    belts.insert((x, y));
                }
                name if name.ends_with("inserter") => {
                    let r = if name == "long-handed-inserter" { 2 } else { 1 };
                    let dy = match e["direction"].as_u64().unwrap_or(0) {
                        0 => -r,
                        8 => r,
                        d => panic!("unexpected direction {d}"),
                    };
                    hands.push(((x, y + dy), (x, y - dy), r));
                }
                _ => {}
            }
        }
        for (pickup, drop, r) in hands {
            let feed = floors.contains(&drop);
            let (track, machine) = if feed { (pickup, drop) } else { (drop, pickup) };
            assert!(floors.contains(&machine));
            assert!(belts.contains(&track));
            reach.insert((feed, r));
            let row = loads.entry(track.1).or_insert((feed, 0));
            assert_eq!(row.0, feed);
            row.1 += 1;
        }
        assert_eq!(reach.len(), 4);
        assert_eq!(loads.len(), if stacked { 2 } else { 4 });
        assert!(loads.values().all(|v| v.1 == if stacked { 96 } else { 48 }));
        let replay = &result["search"]["replay"];
        assert_eq!(replay["floor"]["contacts"], true);
        cfg.as_object_mut()
            .unwrap()
            .extend(replay.as_object().unwrap().clone());
        assert!(layout(&cfg)["blueprint"] == result["blueprint"]);
    }
}

#[test]
fn contacts_reject_illegal_counts_and_missing_arms() {
    for floor in [
        json!({"contacts":"on"}),
        json!({"contacts":true,"row_counts":[24,24]}),
        json!({"contacts":true,"row_counts":[23]}),
    ] {
        let mut cfg = line(false);
        cfg["floor"] = floor;
        assert!(generate(&cfg.to_string()).is_err());
    }
    let mut cfg = line(false);
    cfg["inserters"] = json!(["bulk-inserter"]);
    let ordinary = layout(&cfg);
    assert!(ordinary["search"]["replay"]["floor"]["contacts"] != true);
    assert!(ordinary["metrics"]["counts"]["long-handed-inserter"].is_null());
    cfg["floor"] = json!({"contacts":true});
    assert!(generate(&cfg.to_string()).is_err());
}

#[test]
fn two_slow_outlets_share_one_ore_and_one_fuel_supply() {
    let mut cfg = line(false);
    cfg["per_min"] = json!({"iron-plate":1800});
    cfg["belts"]["input"]["tier"] = json!("fast");
    cfg["belts"]["output"]["tier"] = json!("basic");
    let result = layout(&cfg);
    assert_eq!(result["metrics"]["input_belts"], 2);
    assert_eq!(
        result["ports"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["role"] == "output")
            .count(),
        2
    );
    assert_eq!(result["metrics"]["machines"], 48);
    assert!(result["metrics"]["area"].as_u64().unwrap() <= 432);
}

#[test]
fn three_tile_machines_use_the_same_reach_constraints() {
    let mut cfg = line(false);
    cfg["raw"] = json!(["iron-plate"]);
    cfg["per_min"] = json!({"iron-gear-wheel":600});
    cfg["equipment"] = json!({"iron-gear-wheel":{"assembling-machine-3":[0]}});
    cfg["floor"] = json!({"contacts":true});
    let result = layout(&cfg);
    assert_eq!(result["metrics"]["machines"], 6);
    assert_eq!(result["metrics"]["height"], 10);
    assert_eq!(result["metrics"]["input_belts"], 1);
    assert_eq!(result["metrics"]["counts"]["long-handed-inserter"], 6);
    cfg["floor"]["row_counts"] = json!([2]);
    let small = layout(&cfg);
    assert_eq!(small["metrics"]["machines"], 8);
    assert_eq!(small["metrics"]["height"], 20);
    cfg["floor"]["row_counts"] = json!([1]);
    assert!(generate(&cfg.to_string()).is_err());
}
