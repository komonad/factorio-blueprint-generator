use super::*;
use std::path::Path;

fn parse(line: &str) -> Result<Args> {
    Args::parse(line.split_whitespace().map(str::to_owned).collect())
}

#[test]
fn explicit_targets_replace_the_previous_set_without_rounding() {
    let cmd=parse("plan --target steel-plate=1/3 input.json --planner auto --target copper-plate=4.25 --objective inputs").unwrap();
    let mut cfg = json!({"spm":100,"planner":"fixed","objective":"cost"});
    cmd.apply(&mut cfg).unwrap();
    assert_eq!(
        cfg,
        json!({"per_min":{"steel-plate":"1/3","copper-plate":"4.25"},"planner":"auto","objective":"inputs"})
    );
    assert_eq!(cmd.at_most_one().unwrap(), Some(Path::new("input.json")));
    assert!(fbg_core::plan(&cfg.to_string()).is_ok());
    let cmd = parse("generate --spm=10 --no-switches --seed 0").unwrap();
    let mut cfg = json!({"per_min":{"iron-plate":10},"constraints":{"minimum_input_belts":true},"floor":{"seed":42}});
    cmd.apply(&mut cfg).unwrap();
    assert!(cfg.get("per_min").is_none());
    assert_eq!(cfg["spm"], 10.);
    assert_eq!(
        cfg["constraints"],
        json!({"minimum_input_belts":true,"switches":false})
    );
    assert_eq!(cfg["floor"], json!({}));
}

#[test]
fn command_selection_separates_layout_and_simulation() {
    let task=parse("generate - --verify --native --warmup auto --seconds=20 --stall 5 10 --strict --copies 4 -o out").unwrap();
    assert!(task.verify);
    assert_eq!(
        task.runtime,
        json!({"warmup":"auto","native":true,"seconds":20,"stall":[5,10],"strict":true,"copies":4})
    );
    assert_eq!(files::directory(&task), Some(Path::new("out")));
    let feedback = parse("generate --verify --candidates 3 --sample 5 --no-repair").unwrap();
    assert_eq!(feedback.config, json!({"sample":5}));
    assert_eq!(feedback.runtime, json!({"candidates":3,"repair":false}));
    assert!(files::options(&feedback, json!({})).is_ok());
    let planned = parse("network test.json --generate --out output.json").unwrap();
    assert!(planned.generate && !planned.verify);
    assert!(files::directory(&planned).is_none());
    let verified = parse("network test.json --verify").unwrap();
    assert!(verified.generate && verified.verify);
    let replay = parse("review report.json --options params.json layout.json").unwrap();
    assert_eq!(replay.paths.len(), 2);
    assert_eq!(replay.options.as_deref(), Some(Path::new("params.json")));
}

#[test]
fn options_are_typed_and_ambiguous_requests_are_rejected() {
    for bad in [
        "plan --target plate=12 --spm 4",
        "plan --target x=1 --target x=2",
        "plan --unknown 0",
        "plan --objective --planner auto",
        "generate --layout-only --verify",
        "generate --target x=1 --spm=NaN",
        "generate --candidates 5",
        "generate --no-repair",
        "validate --candidates 4",
        "validate x --warmup soon",
        "measure - -",
        "measure - --options -",
        "validate x --mean --strict",
        "benchmark x --stall 1",
        "coverage --recipe iron-plate,iron-plate",
        "recipes --all=false",
        "generate -o a -o b",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
    let micro =
        parse("microbenchmark --method direct-fast --method belt-mixed --profiles 0").unwrap();
    assert_eq!(
        micro.runtime,
        json!({"methods":["direct-fast","belt-mixed"],"profiles":0})
    );
    let options = parse("benchmark one two --no-baseline --mean --cols=4 --rows 8").unwrap();
    assert_eq!(
        options.runtime,
        json!({"strict":false,"baseline":false,"cols":4,"rows":8})
    );
    let selected =
        parse("coverage --surface all --offline --recipe iron-plate,copper-plate").unwrap();
    assert_eq!(
        selected.runtime,
        json!({"surface":"all","offline":true,"recipes":["iron-plate","copper-plate"]})
    );
}

#[test]
fn options_override_only_specified_fields() {
    let task = parse("validate layout.json --seconds 90 --mean --no-hands").unwrap();
    let options = files::options(
        &task,
        json!({"seconds":30,"warmup":200,"strict":true,"arm_activity":true}),
    )
    .unwrap();
    assert_eq!(
        options,
        json!({"warmup":200,"seconds":90,"strict":false,"arm_activity":false})
    );
    assert_eq!(
        files::parse("\u{feff}{\"config\":true}").unwrap(),
        json!({"config":true})
    );
    assert_eq!(status(&json!({"passed":true})), ACCEPTED);
    assert_eq!(status(&json!({"passed":false})), SHORTFALL);
    assert_eq!(status(&json!({"status":"planning-only"})), SHORTFALL);
}

#[test]
fn inspection_uses_the_encoded_entities_and_rejects_books() {
    let layout: Value = files::parse(
        &fbg_core::generate(r#"{"per_min":{"iron-gear-wheel":120},"raw":["iron-plate"]}"#).unwrap(),
    )
    .unwrap();
    let doc = files::blueprint(&layout.to_string()).unwrap();
    assert_eq!(
        fbg_core::regularity::measure(&doc["blueprint"]).unwrap(),
        layout["metrics"]["regularity"]
    );
    assert_eq!(
        files::blueprint(layout["blueprint"].as_str().unwrap()).unwrap(),
        doc
    );
    assert!(files::blueprint(&fbg_core::exchange::encode(&json!({"blueprint_book":{}}))).is_err());
}

#[test]
fn misspelled_runtime_settings_cannot_revert_to_defaults() {
    let task = parse("validate sample.json").unwrap();
    assert!(files::options(&task, json!({"strcit":false})).is_err());
    assert!(files::options(&task, json!({"repeats":3})).is_err());
    let bench = parse("benchmark a b").unwrap();
    assert!(files::options(&bench, json!({"repeats":3})).is_ok());
}
