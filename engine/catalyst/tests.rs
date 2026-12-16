use super::*;
use crate::board::{square, BEACON};
use crate::plan;
use std::collections::BTreeSet;

fn request(objective: &str) -> Value {
    let mut job: Value = serde_json::from_str(include_str!("../../examples/kovarex.json")).unwrap();
    job["attempts"] = json!(1);
    job["objective"] = json!(objective);
    job
}

fn generate(config: Value) -> Answer<Value> {
    Ok(serde_json::from_str(&crate::generate(&config.to_string())?).unwrap())
}

#[test]
fn every_arm_reaches_the_correct_inventory_or_belt() -> Answer<()> {
    let job = Job::parse(&request("area").to_string())?;
    let plan = plan::for_layout(&job)?;
    let mut lanes = BTreeSet::new();
    for &shape in geometry::layouts() {
        let mut b = Board::default();
        cell(&mut b, &plan.processes[0], P(0, 0), shape)?;
        for p in [shape.supply.outer, shape.release.outer] {
            b.belt(p, E)?;
        }
        let mut transfers = BTreeSet::new();
        for arm in b.entities.iter().filter(|e| e.name == BULK) {
            let from = b.get(arm.pos.step(arm.d, 1)).unwrap();
            let to = b.get(arm.pos.step(arm.d, -1)).unwrap();
            transfers.insert((from.pos, to.pos));
        }
        let a = shape.from.outer;
        let z = shape.to.outer;
        assert_eq!(
            transfers,
            BTreeSet::from([
                (P(0, 0), a),
                (a, z),
                (z, P(0, 0)),
                (shape.supply.outer, P(0, 0)),
                (a, shape.release.outer)
            ])
        );
        lanes.insert((shape.supply.dir, shape.release.dir));
    }
    assert!(lanes.len() > 1);
    Ok(())
}

#[test]
fn beacon_coverage_preserves_the_two_belt_rays() -> Answer<()> {
    let mut shared = false;
    for (n, goal) in [(1, 6), (2, 2)] {
        let rows = designs(n, goal, 0);
        assert!(!rows.is_empty());
        for layout in rows {
            let row = layout.shape.row(n, layout.pitch).unwrap();
            let mut b = Board::default();
            for p in layout.beacons {
                assert!(
                    square(p, 3).all(|q| (q.1 != row.input.1 || q.0 > row.input.0)
                        && (q.1 != row.output.1 || q.0 < row.output.0))
                );
                b.beacon(p)?;
            }
            for &p in &row.centers {
                assert!(crate::towers::coverage_at(&b, p, 3) >= goal);
            }
            shared |= b.entities.iter().filter(|e| e.name == BEACON).count() < n as usize * goal;
        }
    }
    assert!(shared);
    Ok(())
}

#[test]
fn objectives_compare_independent_loops_and_shared_beacons() -> Answer<()> {
    let small = generate(request("area"))?;
    let few = generate(request("machines"))?;
    for solution in [&small, &few] {
        assert_eq!(solution["inputs_s"], json!({FEED:2.}));
        assert_eq!(solution["outputs_s"], json!({PRODUCT:1.}));
        let n = solution["metrics"]["machines"].as_u64().unwrap();
        assert_eq!(solution["initial_stock"]["total"], n * 40);
        let blueprint = crate::exchange::decode(solution["blueprint"].as_str().unwrap())?;
        let doc = &blueprint["blueprint"];
        assert!(doc["description"].as_str().unwrap().contains("每台离心机"));
        let signals = doc["entities"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["control_behavior"]["circuit_enabled"] == true)
            .count();
        assert_eq!(signals, 2 * n as usize);
    }
    assert_eq!(few["metrics"]["machines"], 1);
    assert!(small["metrics"]["area"].as_i64().unwrap() <= few["metrics"]["area"].as_i64().unwrap());
    assert!(small["metrics"]["area"].as_i64().unwrap() <= 72);
    Ok(())
}

#[test]
fn machine_stock_is_not_available_to_other_recipes_or_unrelated_sites() {
    for patch in [
        json!({"inserters":["fast-inserter"]}),
        json!({"surface":"vulcanus"}),
        json!({"per_min":{"uranium-fuel-cell":60},"raw":["iron-plate",FEED]}),
        json!({"raw":["uranium-ore"],"expected":true,"byproducts":true}),
    ] {
        let mut config = request("area");
        config
            .as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        let job = Job::parse(&config.to_string()).unwrap();
        assert!(plan::for_layout(&job).is_err(), "{config}");
    }
}

#[test]
fn an_output_limit_uses_the_unstacked_lane_from_the_bulk_arm() {
    let mut config = request("area");
    config["per_min"][PRODUCT] = json!(480);
    config["belts"] = json!({"allowed":["basic"],"input":{"tier":"basic","stacked":true},"output":{"tier":"basic","stacked":true}});
    assert!(generate(config).unwrap_err().contains("单侧出料"));
}

#[test]
fn extra_trials_keep_the_first_feasible_size_and_replay_with_parallel_workers() -> Answer<()> {
    let mut config = request("area");
    config["constraints"] = json!({"construction":"connected"});
    let first = generate(config.clone())?;
    config["attempts"] = json!(3);
    let serial = generate(config.clone())?;
    let parallel: Value =
        serde_json::from_str(&crate::generate_parallel(&config.to_string(), 2)?).unwrap();
    assert_eq!(serial["blueprint"], parallel["blueprint"]);
    assert!(serial["metrics"]["area"].as_i64() <= first["metrics"]["area"].as_i64());
    Ok(())
}
