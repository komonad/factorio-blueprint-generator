use super::*;
use crate::board::{Board, E, N, P};
use crate::{cell, plan};
use serde_json::{json, Value};

fn fixture(config: Value) -> (Job, Plan, Vec<Cell>) {
    let job = Job::parse(&config.to_string()).unwrap();
    let plan = plan::for_layout(&job).unwrap();
    let mut cells = cell::build(&job, &plan, 0).unwrap();
    coalesce(&job, &plan, &mut cells, 0).unwrap();
    (job, plan, cells)
}

fn balance(plan: &Plan, cells: &[Cell]) {
    let mut net = Map::<f64>::new();
    for c in cells {
        for flow in &c.outputs {
            *net.entry(flow.name.clone()).or_default() += flow.rate;
        }
        for flow in &c.inputs {
            *net.entry(flow.name.clone()).or_default() -= flow.rate;
        }
    }
    for (k, &v) in &plan.inputs_s {
        if !data().is_fluid(k) {
            *net.entry(k.clone()).or_default() += v;
        }
    }
    for (k, &v) in &plan.outputs_s {
        if !data().is_fluid(k) {
            *net.entry(k.clone()).or_default() -= v;
        }
    }
    assert!(net.values().all(|v| v.abs() < EPS), "{net:?}");
}

#[test]
fn two_separate_products_share_one_machine_without_mixing_lanes() {
    let (job, plan, mut cells) = fixture(json!({
        "per_min":{"copper-plate":720,"copper-cable":960},
        "constraints":{"switches":true}
    }));
    assert_eq!(cells.len(), 1);
    let c = &cells[0];
    assert_eq!(c.services.len(), 2);
    assert_eq!(c.services[0].centers, c.services[1].centers);
    assert_eq!(c.outputs.len(), 2);
    assert_ne!(c.outputs[0].pin.p, c.outputs[1].pin.p);
    let switched = c
        .board
        .entities
        .iter()
        .filter(|e| e.attrs["control_behavior"]["set_recipe"] == true)
        .count();
    assert_eq!(switched, 1);
    for e in &c.board.entities {
        if e.name == "decider-combinator" || e.name == "steel-chest" {
            assert!(e.attrs.get("quality").is_none());
        }
        if e.name.ends_with("inserter") {
            assert_eq!(e.attrs["quality"], "legendary");
            assert_eq!(e.attrs["use_filters"], true);
        }
    }
    assert!(guards(&c.board).is_empty());
    balance(&plan, &cells);
    let n = cells[0].board.entities.len();
    coalesce(&job, &plan, &mut cells, 0).unwrap();
    assert_eq!((cells.len(), cells[0].board.entities.len()), (1, n));
}

#[test]
fn circuits_and_buffer_probes_follow_board_translation() {
    let (_, plan, cells) = fixture(json!({
        "per_min":{"inserter":3600},"raw":["molten-iron","electronic-circuit"],
        "constraints":{"switches":true}
    }));
    balance(&plan, &cells);
    assert_eq!(cells.len(), 1);
    let c = &cells[0];
    assert_eq!(c.services.len(), 3);
    assert_eq!(c.inputs.len(), 1);
    let mut board = Board::default();
    board.belt(P(0, 0), E).unwrap();
    board.append(&c.board, P(20, 10)).unwrap();
    let spec = guards(&board);
    assert_eq!(spec.len(), 1);
    assert_eq!(spec[0]["consumer"], json!([20.5, 10.5]));
    assert_eq!(spec[0]["bins"].as_array().unwrap().len(), 3);
    assert_eq!(spec[0]["items"], json!(["iron-gear-wheel", "iron-plate"]));
    let mut requests = 0;
    for &[a, x, b, y] in &board.wires {
        assert!(a > 1 && b > 1);
        let source = &board.entities[a - 1];
        let sink = &board.entities[b - 1];
        let (ax, ay) = source.center();
        let (bx, by) = sink.center();
        assert!((ax - bx).hypot(ay - by) <= 9.);
        if (x, y) == (3, 1) {
            assert_eq!(source.name, "decider-combinator");
            assert_eq!(sink.attrs["control_behavior"]["set_recipe"], true);
            requests += 1;
        }
    }
    assert_eq!(requests, 2);
}

#[test]
fn partial_draw_retains_the_rest_of_each_supply() {
    let (_, plan, cells) = fixture(json!({"per_min":{
        "transport-belt":1800,"iron-gear-wheel":120,"iron-plate":180
    }}));
    balance(&plan, &cells);
    let residual = cells.iter().find(|c| c.outputs.len() == 2).unwrap();
    assert_eq!(residual.outputs.iter().map(|o| o.rate).sum::<f64>(), 5.);
    assert_eq!(
        cells.iter().map(|c| guards(&c.board).len()).sum::<usize>(),
        1
    );
}

#[test]
fn incompatible_inputs_and_excess_demand_do_not_merge() {
    for cfg in [
        json!({"per_min":{"copper-plate":600,"iron-gear-wheel":600}}),
        json!({"per_min":{"iron-plate":600,"iron-gear-wheel":600},"constraints":{"switches":false}}),
        json!({"per_min":{"iron-plate":2100,"iron-gear-wheel":1200}}),
        json!({"per_min":{"iron-plate":600,"iron-gear-wheel":600},"productivity_modules":{"casting-iron":0}}),
    ] {
        let (_, plan, cells) = fixture(cfg);
        assert!(cells.iter().all(|c| c.services.is_empty()));
        balance(&plan, &cells);
    }
}

fn grant(conditions: &Value, inputs: &Map<i64>) -> bool {
    let mut either = false;
    let mut group = true;
    for condition in conditions.as_array().unwrap() {
        let signal = condition["first_signal"]["name"].as_str().unwrap();
        let x = inputs[signal];
        let y = condition["constant"].as_i64().unwrap();
        if condition["compare_type"] == "or" {
            either |= group;
            group = true;
        }
        group &= match condition["comparator"].as_str().unwrap() {
            "<" => x < y,
            ">" => x > y,
            "=" => x == y,
            "≥" => x >= y,
            other => panic!("{other}"),
        };
    }
    either || group
}

#[test]
fn refill_latches_and_emergency_preemption_are_mutually_exclusive() {
    let (_, _, cells) = fixture(json!({"per_min":{"transport-belt":1800}}));
    let gates = cells[0]
        .board
        .entities
        .iter()
        .filter(|e| e.name == "decider-combinator")
        .map(|e| &e.attrs["control_behavior"]["decider_conditions"]["conditions"])
        .collect::<Vec<_>>();
    assert_eq!(gates.len(), 2);
    let select = |a, b, x, y| {
        let signals = Map::from([
            ("iron-plate".into(), a),
            ("iron-gear-wheel".into(), b),
            ("casting-iron".into(), x),
            ("casting-iron-gear-wheel".into(), y),
        ]);
        [grant(gates[0], &signals), grant(gates[1], &signals)]
    };
    for x in [0, 1] {
        for y in [0, 1] {
            for a in [0, 63, 64, 127, 128, 255, 256, 280] {
                for b in [0, 63, 64, 127, 128, 255, 256, 280] {
                    let [left, right] = select(a, b, x, y);
                    assert!(!(left && right));
                    if a < 64 {
                        assert!(left);
                    }
                    if b < 64 && a >= 64 {
                        assert!(right);
                    }
                    if a >= 256 && b >= 256 {
                        assert!(!left && !right);
                    }
                }
            }
        }
    }
    assert_eq!(select(160, 160, 0, 0), [false, false]);
    assert_eq!(select(160, 160, 1, 0), [true, false]);
    assert_eq!(select(160, 63, 1, 0), [false, true]);
    assert_eq!(select(160, 160, 0, 1), [false, true]);
    assert_eq!(select(64, 63, 0, 1), [false, true]);
    assert_eq!(select(63, 63, 0, 1), [true, false]);
}

#[test]
fn unrelated_chests_have_no_consumer_guard() {
    let mut board = Board::default();
    board.add("steel-chest", P(0, 0), N, json!({})).unwrap();
    board.tag(P(0, 0), "iron-plate");
    board.add("bulk-inserter", P(0, 1), N, json!({})).unwrap();
    let id = board
        .add("assembling-machine-3", P(0, 3), N, json!({}))
        .unwrap();
    board.entities[id].recipe = "transport-belt".into();
    assert!(guards(&board).is_empty());
}

#[test]
fn preassigned_services_are_isolated_from_free_flows() {
    let job = Job::parse(&json!({"per_min":{"transport-belt":1800,"iron-plate":180}}).to_string())
        .unwrap();
    let plan = plan::for_layout(&job).unwrap();
    let mut cells = cell::build(&job, &plan, 0).unwrap();
    let row = cells
        .iter_mut()
        .find(|c| c.outputs[0].name == "iron-plate")
        .unwrap();
    let mut assigned = row.clone();
    assigned.outputs[0].rate = 3.;
    assigned.services = assigned.demands();
    row.outputs[0].rate -= 3.;
    cells.insert(0, assigned);
    coalesce(&job, &plan, &mut cells, 0).unwrap();
    assert_eq!(cells.len(), 2);
    assert_eq!(cells[0].outputs[0].rate, 3.);
    assert_eq!(cells[0].services.len(), 1);
    assert_eq!(guards(&cells[1].board).len(), 1);
    balance(&plan, &cells);
}

#[test]
fn input_ports_cannot_be_counted_as_spare_machines() {
    let job = Job::parse(&json!({"per_min":{"transport-belt":1800}}).to_string()).unwrap();
    let mut plan = plan::for_layout(&job).unwrap();
    let mut cells = cell::build(&job, &plan, 0).unwrap();
    let row = cells
        .iter_mut()
        .find(|c| c.outputs[0].name == "iron-plate")
        .unwrap();
    row.outputs[0].rate -= 2.;
    plan.inputs_s.insert("iron-plate".into(), 2.);
    coalesce(&job, &plan, &mut cells, 0).unwrap();
    assert!(cells.iter().all(|c| guards(&c.board).is_empty()));
    balance(&plan, &cells);
}

#[test]
fn a_fast_discharge_can_require_more_refill_capacity_than_the_order() {
    let (_, _, cells) = fixture(json!({
        "per_min":{"inserter":2400},"raw":["molten-iron","electronic-circuit"]
    }));
    let probes = guards(&cells[0].board);
    assert_eq!(probes[0]["bins"].as_array().unwrap().len(), 3);
    let (_, _, slow) = fixture(json!({
        "per_min":{"engine-unit":420},"raw":["molten-iron","pipe"]
    }));
    let pin = slow[0].outputs[0].pin.p;
    let arm = slow[0].board.get(pin.step(N, 1)).unwrap();
    assert_eq!(arm.attrs["override_stack_size"], 4);
}
