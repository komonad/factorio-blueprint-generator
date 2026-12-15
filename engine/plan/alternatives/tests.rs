use super::*;
use crate::plan::{layout_candidates, solve, EPS};
use serde_json::json;

fn circuits() -> Value {
    json!({
        "per_min":{"electronic-circuit":3600},
        "raw":["iron-plate","copper-cable"],
        "objective":"inputs",
        "equipment":{"electronic-circuit":{
            "electromagnetic-plant":[0,3,5], "assembling-machine-3":[0,4]
        }}
    })
}

fn job(spec: Value) -> Job {
    Job::parse(&spec.to_string()).unwrap()
}

#[test]
fn alternatives_rebalance_materials_and_reproduce_every_setup() {
    let cfg = job(circuits());
    let plans = layout_candidates(&cfg, 10).unwrap();
    assert_eq!(plans.len(), 5);
    let first = for_layout(&cfg).unwrap();
    assert_eq!(first.processes[0].prod, 5);
    assert_eq!(first.processes[0].machine, "electromagnetic-plant");
    assert_eq!(plans[1].processes[0].machine, "assembling-machine-3");
    let prefix = layout_candidates(&cfg, 2).unwrap();
    assert_eq!(json!(prefix), json!(plans[..2]));
    assert_eq!(json!(first), json!(plans[0]));
    let mut seen = BTreeSet::new();
    for plan in plans {
        let [op] = plan.processes.as_slice() else {
            panic!("one operation expected")
        };
        assert!(seen.insert((op.machine.clone(), op.prod)));
        let gain = if op.machine == "electromagnetic-plant" {
            1.5
        } else {
            1.
        };
        let runs = 60. / (gain + 0.25 * op.prod as f64);
        assert!((op.runs_s - runs).abs() < EPS);
        assert!((plan.inputs_s["iron-plate"] - runs).abs() < EPS);
        assert!((plan.inputs_s["copper-cable"] - runs * 3.).abs() < EPS);
        let replay = plan_for(&op.recipe, &op.machine, op.prod);
        assert_eq!(json!(replay.processes), json!(plan.processes));
        assert_eq!(replay.inputs_s, plan.inputs_s);
    }
}

fn plan_for(recipe: &str, machine: &str, prod: usize) -> Plan {
    let mut spec = circuits();
    spec.as_object_mut().unwrap().remove("equipment");
    spec["buildings"] = json!({recipe:machine});
    spec["productivity_modules"] = json!({recipe:prod});
    for_layout(&job(spec)).unwrap()
}

#[test]
fn conditional_input_limits_keep_only_feasible_balances() {
    for mode in ["fixed", "auto", "milp"] {
        let mut spec = circuits();
        spec["planner"] = json!(mode);
        spec["input_limits_s"] = json!({"iron-plate":27});
        let cfg = job(spec);
        let plans = layout_candidates(&cfg, 9).unwrap();
        assert_eq!(plans.len(), 2, "{mode}");
        for plan in plans {
            let op = &plan.processes[0];
            assert_eq!(op.machine, "electromagnetic-plant");
            assert!([3, 5].contains(&op.prod));
            assert!(plan.inputs_s["iron-plate"] <= 27.);
        }
    }
}

#[test]
fn joint_choices_pass_downstream_productivity_to_upstream_flows() {
    let cfg = job(json!({
        "per_min":{"electronic-circuit":3600}, "raw":["iron-plate","copper-plate"],
        "equipment":{
            "electronic-circuit":{"assembling-machine-3":[0,4]},
            "copper-cable":{"assembling-machine-3":[0,4]}
        }
    }));
    let plans = layout_candidates(&cfg, 20).unwrap();
    assert_eq!(plans.len(), 4);
    for p in plans {
        let by_name = |k| p.processes.iter().find(|op| op.recipe == k).unwrap();
        let cable = by_name("copper-cable");
        let board = by_name("electronic-circuit");
        let required = 3. * board.runs_s / cable.outputs["copper-cable"];
        assert!((required - p.inputs_s["copper-plate"]).abs() < EPS);
    }
}

#[test]
fn machine_domains_intersect_with_exact_values() {
    let mut spec = circuits();
    spec["buildings"] = json!({"electronic-circuit":"assembling-machine-3"});
    spec["productivity_modules"] = json!({"electronic-circuit":4});
    let plans = layout_candidates(&job(spec.clone()), 4).unwrap();
    assert_eq!(plans.len(), 1);
    let p = &plans[0].processes[0];
    assert_eq!(p.machine, "assembling-machine-3");
    assert_eq!(p.prod, 4);
    spec["productivity_modules"] = json!({"electronic-circuit":3});
    assert!(Job::parse(&spec.to_string()).is_err());
    spec.as_object_mut().unwrap().remove("equipment");
    assert_eq!(layout_candidates(&job(spec), 16).unwrap().len(), 1);
}

#[test]
fn incompatible_products_offer_no_productivity_modules() {
    let mut spec = json!({
        "per_min":{"inserter":600},"raw":["electronic-circuit","iron-gear-wheel","iron-plate"],
        "equipment":{"inserter":["assembling-machine-2","assembling-machine-3"]}
    });
    let plans = layout_candidates(&job(spec.clone()), 12).unwrap();
    assert_eq!(plans.len(), 2);
    assert!(plans.iter().all(|p| p.processes[0].prod == 0));
    for entry in [
        json!([]),
        json!(["unknown"]),
        json!(["chemical-plant"]),
        json!(["assembling-machine-2", "assembling-machine-2"]),
        json!({"assembling-machine-3":[1]}),
        json!({"assembling-machine-3":[]}),
        json!({"assembling-machine-3":[-1]}),
        json!({"assembling-machine-3":[0,0]}),
    ] {
        spec["equipment"]["inserter"] = entry;
        assert!(Job::parse(&spec.to_string()).is_err(), "{spec}");
    }
}

#[test]
fn fuel_is_an_option_specific_material_balance() {
    let mut spec = json!({
        "per_min":{"light-oil":1200}, "raw":["heavy-oil","water","nutrients"],
        "equipment":{"heavy-oil-cracking":{"chemical-plant":[3],"biochamber":[4]}},
        "objective":"inputs"
    });
    let p = solve(&job(spec.clone())).unwrap();
    assert_eq!(p.processes[0].machine, "biochamber");
    assert!(p.inputs_s["nutrients"] > 0.);
    spec["raw"] = json!(["heavy-oil", "water"]);
    let p = solve(&job(spec)).unwrap();
    assert_eq!(p.processes[0].machine, "chemical-plant");
    assert!(!p.inputs_s.contains_key("nutrients"));
}

#[test]
fn entire_belt_limits_are_checked_before_selecting_a_setup() {
    let spec = json!({
        "per_min":{"automation-science-pack":18000},
        "raw":["iron-gear-wheel","copper-plate"],
        "equipment":{"automation-science-pack":{"assembling-machine-3":"all"}},
        "towers":0, "objective":"machines"
    });
    let unconstrained = solve(&job(spec.clone())).unwrap();
    assert_eq!(unconstrained.processes[0].prod, 0);
    for (field, value) in [
        ("floor", json!({"inlets":{"iron-gear-wheel":1}})),
        ("constraints", json!({"max_input_belts":2})),
    ] {
        let mut restricted = spec.clone();
        restricted[field] = value;
        let plans = layout_candidates(&job(restricted), 9).unwrap();
        assert_eq!(plans.len(), 4);
        for p in plans {
            assert!(p.processes[0].prod > 0);
            assert!(p.inputs_s.values().all(|q| *q <= 240.));
        }
    }
}

#[test]
fn shipping_replay_uses_the_selected_machine_and_module_count() {
    let mut local = circuits();
    local.as_object_mut().unwrap().remove("objective");
    let graph = json!({"sites":{"nauvis":local},"routes":[],"objective":"inputs"});
    let result: Value =
        serde_json::from_str(&crate::plan::network(&graph.to_string(), false).unwrap()).unwrap();
    let site = &result["sites"]["nauvis"];
    let recipe = "electronic-circuit";
    let spec = &site["job"];
    assert_eq!(spec["buildings"][recipe], "electromagnetic-plant");
    assert_eq!(spec["productivity_modules"][recipe], 5);
    let replay = solve(&job(spec.clone())).unwrap();
    assert_eq!(site["production"]["materials"], replay.summary["materials"]);
}

#[test]
fn profile_quality_and_catalyst_returns_are_applied_per_setup() {
    let base = job(json!({
        "game":"base","per_min":{"electronic-circuit":60},"raw":["iron-plate","copper-cable"],
        "objective":"inputs","equipment":{"electronic-circuit":["assembling-machine-3"]}
    }));
    let p = solve(&base).unwrap();
    assert_eq!(p.processes[0].prod, 4);
    assert!((p.inputs_s["iron-plate"] - 1. / 1.4).abs() < EPS);
    for n in 0..=2 {
        let cfg = job(json!({
            "per_min":{"uranium-235":60},"raw":["uranium-238"],
            "equipment":{"kovarex-enrichment-process":{"centrifuge":[n]}}
        }));
        let p = solve(&cfg).unwrap();
        let op = &p.processes[0];
        let net = 1. + n as f64 * 0.25;
        assert_eq!(op.inputs["uranium-235"], 40.);
        assert_eq!(op.outputs["uranium-235"], 40. + net);
        assert!((op.runs_s - 1. / net).abs() < EPS);
    }
}

#[test]
fn alternative_plastic_setups_recompute_the_entire_factory() {
    let mut config: Value =
        serde_json::from_str(include_str!("../../../examples/science.json")).unwrap();
    config["levels"] = json!(crate::plan::job::standard_levels());
    let original = for_layout(&job(config.clone())).unwrap();
    config["objective"] = json!("inputs");
    config["equipment"] = json!({"plastic-bar":{"chemical-plant":[3],"cryogenic-plant":[8]}});
    let plans = layout_candidates(&job(config), 4).unwrap();
    assert_eq!(plans.len(), 2);
    assert_eq!(plans[0].inputs_s, original.inputs_s);
    assert_eq!(plans[0].outputs_s, plans[1].outputs_s);
    assert!(plans[1].inputs_s["crude-oil"] > plans[0].inputs_s["crude-oil"]);
    let coal = |p: &Plan| (p.inputs_s["coal"] / 240.).ceil() as usize;
    assert_eq!((coal(&plans[0]), coal(&plans[1])), (3, 4));
}
