use super::*;
use super::{measurements::blocks, metrics::observed, paired::contrast};
use crate::{
    board::Board,
    validation::{self, benchmark, replicas, timing},
};
use std::collections::BTreeMap;
fn sample(k: &str, area: usize, width: usize, arms: usize) -> Value {
    json!({"name":k,"metrics":{"area":area,"interface_width":width,"arms":arms,"cost_index":100,
        "underground_pairs":1,"parallel_columns":0,"beacons":1,"across_rows":1}})
}

#[test]
fn one_area_baseline_limits_width_tradeoffs() {
    let data = [
        sample("a", 100, 20, 20),
        sample("b", 104, 18, 18),
        sample("c", 109, 17, 17),
    ];
    assert_eq!(select(&data, vec![0, 1, 2], "area", 0.05).unwrap(), 1);
    assert_eq!(select(&data, vec![0, 1, 2], "area", 0.).unwrap(), 0);
    assert_eq!(select(&data, vec![0, 1, 2], "arms", 0.05).unwrap(), 2);
}

#[test]
fn paired_blocks_do_not_multiply_samples_by_windows_or_copies() {
    let stats = contrast(&[110.; 6], &[100.; 6], 1).unwrap();
    assert_eq!(stats["verdict"], "slower");
    assert!((stats["delta_pct"].as_f64().unwrap() - 10.).abs() < 1e-10);
    let multiple = contrast(&[110.; 6], &[100.; 6], 3).unwrap();
    assert_eq!(multiple["verdict"], "inconclusive");
    assert!(multiple["interval"].is_null());
    let shorter = contrast(&[110.; 3], &[100.; 3], 1).unwrap();
    assert!(shorter["interval"].is_null());
    assert!(contrast(&[100.], &[100., 100.], 1).is_err());
}

#[test]
fn non_dominated_and_explicit_priorities() {
    let data = [
        sample("a", 100, 20, 20),
        sample("b", 104, 18, 18),
        sample("c", 109, 19, 19),
    ];
    assert_eq!(
        pareto(&data, &[0, 1, 2], &["area", "arms"]).unwrap(),
        vec![0, 1]
    );
    let (i, trace) =
        priorities(&data, vec![0, 1, 2], &[json!({"area":0.05}), json!("arms")]).unwrap();
    assert_eq!(i, 1);
    assert_eq!(trace[0]["remaining"], json!(["a", "b"]));
}

#[test]
fn empty_or_unmeasured_data_cannot_enter_ranking() {
    assert!(rank(&[], &json!({})).is_err());
    assert!(rank(
        &[json!({"name":"x","layout":{"verified":true},"measurement":{"passed":true}})],
        &json!({})
    )
    .is_err());
}

#[test]
fn measured_inputs_include_hidden_catalysts_and_count_burners_once() {
    let mut m = json!({});
    let c = json!({"machines":[],"fuel_s":{"solid-fuel":1.03},
         "flows":{"solid-fuel":{"produced":0,"used":20},"barrel":{"used":150,"produced":20}},
         "flow_adjustments":{"barrel":{"used":10,"produced":100}}});
    let rates = inputs(&json!({"solid-fuel":1,"barrel":2})).unwrap();
    observed(&Board::default(), &mut m, &c, 20., &Job::default(), &rates).unwrap();
    assert_eq!(m["observed_inputs_s"]["solid-fuel"], 1.);
    assert_eq!(m["observed_inputs_s"]["barrel"], 2.);
}

#[test]
fn block_replay_checks_rollup_counters_and_outlet_seconds() {
    let cfg = replicas::Settings {
        cols: 1,
        rows: 1,
        dx: 384,
        dy: 224,
        rounds: 1,
        timed: 60,
        check: 120,
        diagnose: true,
        strict: true,
        period: Value::Null,
        consecutive_s: 2,
    };
    let (version, levels, dependencies) = (json!({"base":"x"}), json!({}), json!({}));
    let spec = Spec {
        raw: json!({"width":8,"height":10,"entities":1,"modules":0,"surface":"nauvis",
        "sinks":[{"name":"iron-plate","rate":240}]}),
        checksum: "a".into(),
        startup: 0,
        equipment: Value::Null,
        counts: Value::Null,
        belts: BTreeSet::new(),
        observed: BTreeMap::new(),
    };
    let control = validation::digest(validation::supply::control([&spec.raw]).as_bytes());
    let counters = ["wholeUpdate", "entityUpdate", "transportLinesUpdate"];
    let mut window = json!({});
    for k in counters {
        window[k] = json!({"mean_us":24.,"median_us":21.,"p95_us":32.});
    }
    let mut r = json!({"id":"one","block":1,"order":1,"sequence":1,"version":version,"control_sha256":control,
        "elapsed":120,"windows":[window],"timing":timing::summary(&[window.clone()],&counters).unwrap(),
        "plots":[{"x":0,"y":0,"entities":1,"modules":0,"outputs":[{"item":"iron-plate","target":240,"samples":[240,240]}]}]});
    r["validation"] = replicas::evaluate(&r, &cfg, Some(&spec), 90).unwrap();
    r["strict_validation"] = r["validation"].clone();
    let mut a = json!({"blueprints":{"one":"a"},"baseline":false,"surface":"nauvis","targets":[["iron-plate",240]],
        "warmup":90,"repeats":1,"blocks":[["one"]],"control_sha256":control,"levels":levels,"dependencies":dependencies,
        "seed":0,"ranked":["one"],"passed":true,"strict_passed":true,
        "summary":{"one":benchmark::summarize(&[&r],&[],1,false).unwrap()},"runs":[r]});
    let env = json!({"targets_s":{"iron-plate":240},"surface":"nauvis","version":version,"levels":levels,"dependencies":dependencies});
    let entries = [Entry {
        row: json!({"name":"folder"}),
        spec,
    }];
    assert!(blocks(&entries, &a, &env, &cfg, false).is_ok());
    a["summary"]["one"]["tick_us"] = json!(12.);
    assert!(blocks(&entries, &a, &env, &cfg, false).is_err());
    a["summary"]["one"]["tick_us"] = json!(24.);
    a["runs"][0]["plots"][0]["outputs"][0]["samples"][1] = json!(236);
    assert!(blocks(&entries, &a, &env, &cfg, false).is_err());
}

#[test]
fn coverage_components_explain_beacon_count() {
    let mut data = [json!({"metrics":{"beacons":20,"machines":12,"contacts":24}})];
    let mut reference = json!({"metrics":{"beacons":18,"machines":9,"contacts":27}});
    compare_reference(&mut reference, &mut data, &Value::Null).unwrap();
    let delta = data[0]["beacon_delta"]
        .as_object()
        .unwrap()
        .values()
        .map(|x| num(x).unwrap())
        .sum::<f64>();
    assert!((delta - 2.).abs() < 1e-8);
}

#[test]
fn reference_accounts_for_the_factory_body_and_full_import_separately() {
    let doc = json!({"blueprint":{"entities":[
        {"entity_number":1,"name":crate::board::LOAD,"position":{"x":0.5,"y":0.5},"type":"output",
            "filters":[{"name":"iron-plate","index":1}]},
        {"entity_number":2,"name":crate::board::TURBO,"position":{"x":1.5,"y":0.5}},
        {"entity_number":3,"name":crate::board::LOAD,"position":{"x":2.5,"y":0.5},"type":"input"}
    ]}});
    let mut reference = json!(crate::exchange::encode(&doc));
    let env = json!({"build_prices":{"turbo-transport-belt":42}});
    compare_reference(&mut reference, &mut [], &env).unwrap();
    let m = &reference["metrics"];
    assert_eq!(m["area"], 1);
    assert_eq!(m["frame"]["area"], 3);
    assert_eq!(m["inlets"]["iron-plate"], 1);
    assert_eq!(m["cost_index"], 42.);
    assert_eq!(reference["scope"], "geometry");
    let mut unbound = json!({"metrics":{"tick_us":1,"passed":true},"array":{},"verified":true});
    compare_reference(&mut unbound, &mut [], &env).unwrap();
    assert!(unbound.get("array").is_none());
    assert!(unbound["metrics"].get("tick_us").is_none());
}
