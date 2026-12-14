use super::*;
use crate::plan::solve;
use serde_json::json;

fn recovery(feed: &str, target: &str, expected: bool) -> Job {
    Job::parse(
        &json!({
            "surface":"fulgora", "per_min":{(target):60}, "raw":[feed],
            "planner":"auto","objective":"inputs","expected":expected,"byproducts":true
        })
        .to_string(),
    )
    .unwrap()
}

#[test]
fn fractional_amounts_contribute_even_with_zero_base_count() {
    for (feed, target, needed) in [
        ("iron-gear-wheel", "iron-plate", 2.0),
        ("advanced-circuit", "plastic-bar", 2.0),
        ("low-density-structure", "plastic-bar", 0.8),
    ] {
        let plan = solve(&recovery(feed, target, true)).unwrap();
        assert!((plan.inputs_s[feed] - needed).abs() < 1e-9);
        assert_eq!(plan.processes.len(), 1);
        assert_eq!(plan.processes[0].machine, "recycler");
        assert!(!plan.layout_limitations.is_empty());
        assert!(solve(&recovery(feed, target, false)).is_err());
    }
}

#[test]
fn recovery_follows_materials_from_the_feed_only() {
    let job = recovery("scrap", "iron-plate", true);
    let rows = recovery_paths(&job, job.rules(), &job.surface);
    assert!(rows.contains("scrap-recycling"));
    assert!(rows.contains("processing-unit-recycling"));
    assert!(rows.contains("electronic-circuit-recycling"));
    assert!(!rows.contains("steel-plate-recycling"));
    assert!(!rows.contains("electromagnetic-science-pack-recycling"));
}

#[test]
fn recovery_research_scales_scrap_draws_and_leaves_other_inputs_unchanged() {
    let rates: Vec<_> = [0, 10, 30]
        .into_iter()
        .map(|level| {
            let job = Job::parse(
                &json!({
                    "surface":"fulgora","per_min":{"electromagnetic-science-pack":600},
                    "raw":["scrap","heavy-oil"],"expected":true,"byproducts":true,
                    "planner":"auto","objective":"inputs","levels":{"scrap-recycling":level}
                })
                .to_string(),
            )
            .unwrap();
            let plan = solve(&job).unwrap();
            assert_eq!(plan.inputs_s.len(), 2);
            let scrap = plan
                .processes
                .iter()
                .find(|op| op.recipe == "scrap-recycling")
                .unwrap();
            let refined: f64 = plan
                .processes
                .iter()
                .map(|op| op.inputs.get("holmium-ore").copied().unwrap_or_default() * op.runs_s)
                .sum();
            assert!((refined - scrap.runs_s * scrap.outputs["holmium-ore"]).abs() < 1e-9);
            (plan.inputs_s["scrap"], plan.inputs_s["heavy-oil"])
        })
        .collect();
    for (k, (feed, oil)) in [1., 2., 4.].into_iter().zip(&rates) {
        assert!((rates[0].0 - k * feed).abs() < 1e-9);
        assert!((rates[0].1 - oil).abs() < 1e-9);
    }
}
