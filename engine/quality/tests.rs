use super::*;
use crate::{
    catalog::data,
    inserters,
    plan::{for_layout, Job},
    search::Search,
};
use serde_json::{json, Value};

#[test]
fn heat_output_follows_the_installed_tower_grade() {
    let parse = |q| {
        Job::parse(
            &json!({"surface":"aquilo","per_min":{"iron-gear-wheel":60},
        "raw":["iron-plate"], "quality":q})
            .to_string(),
        )
        .unwrap()
    };
    for (grade, mw) in [
        ("normal", 40.),
        ("uncommon", 52.),
        ("rare", 64.),
        ("epic", 76.),
        ("legendary", 100.),
    ] {
        let job = parse(json!({"heating_towers":grade}));
        job.quality.build(job.modules, || {
            let heater =
                crate::board::Entity::new(crate::board::TOWER, Default::default(), 0, json!({}));
            assert_eq!(heater.attrs["quality"], grade);
            assert_eq!(crate::heat::tower_watts(), mw * 1e6);
            let pipe =
                crate::board::Entity::new(crate::board::HEAT, Default::default(), 0, json!({}));
            assert!(pipe.attrs["quality"].is_null());
        });
    }
    let job = parse(json!({"machines":"normal","beacons":"legendary"}));
    assert_eq!(job.quality.heating_towers, Grade::Normal);
    let job = parse(json!({"machines":"normal","heating_towers":"legendary"}));
    assert_eq!(job.quality.heating_towers, Grade::Legendary);
}

#[test]
fn burner_grade_controls_its_entity_and_pickup_rate() {
    let grade = Grade::Normal;
    let q = Quality {
        burner_inserters: Some(grade),
        ..Quality::default()
    };
    let rate = || inserters::throughput("burner-inserter", "feed");
    let nominal = Quality::uniform(grade).build(Modules::default(), rate);
    let fast = rate();
    q.build(Modules::default(), || {
        assert_eq!(q.entity("burner-inserter", data()), Some(grade));
        assert_eq!(q.entity("bulk-inserter", data()), Some(Grade::Legendary));
        assert_eq!(rate(), nominal);
        assert!(rate() < fast);
    });
    assert_eq!(rate(), fast);
}

#[test]
fn quality_is_scoped_to_each_trial() {
    let standard = Quality::default();
    let normal = Quality::uniform(Grade::Normal);
    let speed = || inserters::throughput(crate::board::STACK, "extract");
    assert_eq!(speed(), 80.);
    normal.build(Modules::uniform(Grade::Normal), || {
        assert_eq!(speed(), 34.3333);
        standard.build(Modules::default(), || assert_eq!(speed(), 80.));
        assert_eq!(speed(), 34.3333);
    });
    assert_eq!(speed(), 80.);
}

fn gears(quality: Quality) -> String {
    json!({"per_min":{"iron-gear-wheel":1200},"raw":["iron-plate"],
        "attempts":2,"quality":quality,"buildings":{"iron-gear-wheel":"assembling-machine-3"}})
    .to_string()
}

#[test]
fn production_planning_uses_distinct_quality_effects() {
    let inspect = |quality| for_layout(&Job::parse(&gears(quality)).unwrap()).unwrap();
    let normal = Quality::uniform(Grade::Normal);
    let baseline = inspect(normal);
    let process = |q| inspect(q).processes.remove(0);
    let faster = process(Quality {
        machines: Grade::Legendary,
        ..normal
    });
    let op = &baseline.processes[0];
    assert!((faster.capacity(4) / op.capacity(4) - 2.5).abs() < 1e-7);
    let beacon = process(Quality {
        beacons: Grade::Rare,
        ..normal
    });
    assert_eq!(op.capacity(0), beacon.capacity(0));
    assert!(op.capacity(4) < beacon.capacity(4));
    let better = inspect(Quality {
        modules: Grade::Legendary,
        ..normal
    });
    assert!((baseline.inputs_s["iron-plate"] - 40. / 1.4).abs() < 1e-7);
    assert_eq!(better.inputs_s["iron-plate"], 20.);
    assert_eq!(Grade::Legendary.level(data()), 5.);
}

#[test]
fn alternating_searches_export_the_configured_grades_and_loadouts() {
    let a = Quality {
        machines: Grade::Rare,
        beacons: Grade::Epic,
        heating_towers: Grade::Rare,
        modules: Grade::Uncommon,
        inserters: Grade::Normal,
        burner_inserters: None,
    };
    let mut first = Search::new(&gears(a)).unwrap();
    let mut other = Search::new(&gears(Quality::default())).unwrap();
    for _ in 0..2 {
        first.step();
        other.step();
    }
    for (job, expected) in [(first, a), (other, Quality::default())] {
        let mut job = job;
        let doc: Value = serde_json::from_str(&job.finish().unwrap()).unwrap();
        assert_eq!(doc["quality"], json!(expected));
        let mut modules = 0;
        for e in doc["layout"]["entities"].as_array().unwrap() {
            let name = e[5].as_str().unwrap();
            let grade = expected.entity(name, data()).unwrap_or(Grade::Normal);
            assert_eq!(e[9], grade.name(), "{name}");
            for load in e[11].as_array().into_iter().flatten() {
                assert_eq!(load[1], expected.modules.name());
                modules += load[2].as_u64().unwrap();
            }
        }
        assert!(modules >= 4);
    }
}

#[test]
fn row_and_joint_layouts_keep_unfilled_slots_and_respect_beacon_exclusion() {
    let recipe = "iron-gear-wheel";
    for shared in [true, false] {
        for (prod, speed) in [(0, 0), (1, 1)] {
            let input = json!({"per_min":{recipe:1200},"raw":["iron-plate"],"attempts":3,
                "buildings":{recipe:"assembling-machine-3"},
                "beacons":false, "machine_modules":prod+speed>0,
                "productivity_modules":{recipe:prod},"speed_modules":{recipe:speed},
                "design":{"shared":shared,"choices":[[recipe,"towers",6]]},
                "allocation":{"reserve_margin":0.5}
            });
            let mut search = Search::new(&input.to_string()).unwrap();
            for _ in 0..3 {
                search.step();
            }
            let result: Value = serde_json::from_str(&search.finish().unwrap()).unwrap();
            assert_eq!(result["metrics"]["beacons"], 0);
            let mut count = 0;
            for e in result["layout"]["entities"].as_array().unwrap() {
                assert_ne!(e[5], "beacon");
                if e[5] == "assembling-machine-3" {
                    count += 1;
                    if prod + speed == 0 {
                        assert!(e[11].is_null());
                    } else {
                        assert_eq!(
                            e[11],
                            json!([
                                ["productivity-module-3", "legendary", prod],
                                ["speed-module-3", "legendary", speed]
                            ])
                        );
                    }
                }
            }
            assert!(count > 0);
            let bill = &result["metrics"]["bill"];
            assert_eq!(
                bill["productivity-module-3@legendary"]
                    .as_u64()
                    .unwrap_or(0),
                count * prod
            );
            assert_eq!(
                bill["speed-module-3@legendary"].as_u64().unwrap_or(0),
                count * speed
            );
        }
    }
}

#[test]
fn unsupported_grades_are_rejected() {
    for s in [
        r#"{"quality":{"inserters":"common"}}"#,
        r#"{"quality":{"belts":"epic"}}"#,
        r#"{"game":"base","quality":{"modules":"legendary"}}"#,
    ] {
        assert!(Job::parse(s).is_err());
    }
}

#[test]
fn module_inheritance_is_per_field_and_base_accepts_all_normal_tiers() {
    let j = Job::parse(r#"{"quality":{"modules":"rare"},"modules":{"productivity":{"tier":1},"speed":{"quality":"normal"}}}"#).unwrap();
    assert_eq!(
        json!(j.modules),
        json!({
            "productivity":{"tier":1,"quality":"rare"},
            "speed":{"tier":3,"quality":"normal"},
            "beacon":{"tier":3,"quality":"rare"}
        })
    );
    let base =
        Job::parse(r#"{"game":"base","modules":{"speed":{"tier":2},"productivity":{"tier":1}}}"#)
            .unwrap();
    assert_eq!(base.modules.speed_bonus(base.rules()), 0.3);
    assert_eq!(base.modules.productivity_bonus(base.rules()), 0.04);
    for input in [
        r#"{"modules":{"productivity":{"tier":0}}}"#,
        r#"{"modules":{"beacon":{"tier":4}}}"#,
        r#"{"modules":{"speed":{"tier":1.5}}}"#,
        r#"{"modules":{"speed":{"quality":"common"}}}"#,
        r#"{"modules":{"speed":{"grade":"rare"}}}"#,
        r#"{"modules":{"tower":{}}}"#,
        r#"{"modules":{"beacon":[]}}"#,
        r#"{"modules":[]}"#,
        r#"{"game":"base","modules":{"beacon":{"quality":"rare"}}}"#,
    ] {
        assert!(Job::parse(input).is_err(), "{input}");
    }
}

fn mixed_modules() -> Value {
    json!({
        "per_min":{"iron-gear-wheel":1200}, "raw":["iron-plate"],
        "buildings":{"iron-gear-wheel":"assembling-machine-3"},
        "productivity_modules":{"iron-gear-wheel":2},
        "quality":{"modules":"uncommon"},
        "modules":{
            "productivity":{"tier":2,"quality":"rare"},
            "speed":{"tier":1,"quality":"normal"},
            "beacon":{"tier":3,"quality":"epic"}
        },
        "towers":1,"attempts":3,"seed":4
    })
}

#[test]
fn module_bonuses_retain_fractional_percentages_with_separate_beacon_speed() {
    for (tier, grade, factor) in [
        (1, "uncommon", 1.104),
        (2, "rare", 1.192),
        (2, "epic", 1.228),
    ] {
        let mut input = mixed_modules();
        input["modules"]["productivity"] = json!({"tier":tier,"quality":grade});
        let job = Job::parse(&input.to_string()).unwrap();
        let plan = crate::plan::solve(&job).unwrap();
        let op = &plan.processes[0];
        let exact = &plan.summary["operations"]["iron-gear-wheel"];
        assert_eq!(exact["factor"], factor);
        assert!((plan.inputs_s["iron-plate"] - 40. / factor).abs() < 1e-10);
        assert!((exact["nominal_crafts_s"].as_f64().unwrap() - op.capacity(1)).abs() < 1e-10);
        if tier == 2 {
            assert!((op.capacity(0) - 7.5).abs() < 1e-10);
            assert_eq!(op.capacity(1), 37.1875);
        }
    }
}

#[test]
fn recipe_research_adds_to_module_productivity_before_the_cap() {
    let mut cfg = json!({
        "per_min":{"steel-plate":1200}, "raw":["iron-plate"],
        "buildings":{"steel-plate":"electric-furnace"},
        "recipes":{"steel-plate":"steel-plate"},
        "modules":{"productivity":{"tier":2,"quality":"rare"}}
    });
    for (levels, factor) in [(6, 1.792), (30, 4.0)] {
        cfg["levels"] = json!({"steel-plate":levels});
        let job = Job::parse(&cfg.to_string()).unwrap();
        let plan = crate::plan::solve(&job).unwrap();
        assert_eq!(plan.summary["operations"]["steel-plate"]["factor"], factor);
        assert!((plan.inputs_s["iron-plate"] - 100. / factor).abs() < 1e-10);
    }
}

#[test]
fn burner_demand_scales_with_tier_penalties_and_effective_speed() {
    let mut cfg = json!({
        "surface":"gleba","per_min":{"bioflux":1200},"raw":["yumako-mash","jelly","nutrients"],
        "buildings":{"bioflux":"biochamber"},"productivity_modules":{"bioflux":2},"towers":1
    });
    cfg["modules"] = mixed_modules()["modules"].clone();
    let job = Job::parse(&cfg.to_string()).unwrap();
    let plan = crate::plan::solve(&job).unwrap();
    let op = &plan.processes[0];
    // 500 kW per biochamber, 2 MJ per nutrient, five effective beacon slots.
    let power = 1. + 2. * 0.6 + 2. * 0.5 + 5. * 0.7;
    let expected = 0.25 * power / op.capacity(1);
    assert!((op.inputs["nutrients"] - expected).abs() < 1e-10);
    assert!((op.outputs["bioflux"] - 4. * 1.692).abs() < 1e-10);
}

#[test]
fn module_bill_and_layout_distinguish_local_and_transmitted_speed() {
    let mut input = mixed_modules();
    input["build_prices"] =
        json!({"productivity-module-2@rare":1,"speed-module":2,"speed-module-3@epic":3});
    let mut search = Search::new(&input.to_string()).unwrap();
    for _ in 0..3 {
        search.step();
    }
    let result: Value = serde_json::from_str(&search.finish().unwrap()).unwrap();
    assert_eq!(result["modules"], input["modules"]);
    let bill = &result["metrics"]["bill"];
    assert_eq!(bill["productivity-module-2@rare"], 2);
    assert_eq!(bill["speed-module@normal"], 2);
    let beacons = bill["beacon@legendary"].as_u64().unwrap();
    assert_eq!(bill["speed-module-3@epic"], 2 * beacons);
    assert_eq!(
        result["metrics"]["cost_breakdown"]["modules"].as_f64(),
        Some((6 + 6 * beacons) as f64)
    );
    for entity in result["layout"]["entities"].as_array().unwrap() {
        if entity[5] == "beacon" {
            assert_eq!(entity[11], json!([["speed-module-3", "epic", 2]]));
        }
    }
}
