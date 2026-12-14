use super::*;
use crate::{
    catalog::data,
    inserters,
    plan::{for_layout, Job},
    search::Search,
};
use serde_json::{json, Value};

#[test]
fn quality_is_scoped_to_each_trial() {
    let standard = Quality::default();
    let normal = Quality::uniform(Grade::Normal);
    let speed = || inserters::throughput(crate::board::STACK, "extract");
    assert_eq!(speed(), 80.);
    normal.build(|| {
        assert_eq!(speed(), 34.3333);
        standard.build(|| assert_eq!(speed(), 80.));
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
        modules: Grade::Uncommon,
        inserters: Grade::Normal,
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
fn unsupported_grades_are_rejected() {
    for s in [
        r#"{"quality":{"inserters":"common"}}"#,
        r#"{"quality":{"belts":"epic"}}"#,
        r#"{"game":"base","quality":{"modules":"legendary"}}"#,
    ] {
        assert!(Job::parse(s).is_err());
    }
}
