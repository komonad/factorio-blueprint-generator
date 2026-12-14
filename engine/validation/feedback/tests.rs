use super::*;

fn layout(k: &str) -> Value {
    json!({"blueprint":k, "search":{"trial":42}})
}

fn report(passed: bool) -> Value {
    json!({"passed":passed, "cases":[{"errors":[],"outputs":[{"name":"iron-plate","target":2,"passed":passed,
        "minimum":if passed {2}else{1}, "strict_failures":usize::from(!passed)}]}]})
}

fn pool(keys: &[&str]) -> impl FnMut() -> Result<Option<Value>> {
    let mut v = keys
        .iter()
        .map(|k| layout(k))
        .collect::<Vec<_>>()
        .into_iter();
    move || Ok(v.next())
}

#[test]
fn screen_rejects_but_cannot_accept_a_repair() {
    let policy = Policy::parse(
        &json!({"strict":true,"copies":32,"seconds":120,"warmup":100,"sample":12}),
        &json!({}),
    )
    .unwrap();
    let mut seen = Vec::new();
    let r = select(
        policy,
        pool(&["a", "b", "c"]),
        |a, trace| {
            assert_eq!(trace["passed"], false);
            Ok((a["blueprint"] == "a").then(|| layout("fix-a")))
        },
        |a, o| {
            assert_eq!(o["warmup"], 100);
            seen.push((
                a["blueprint"].as_str().unwrap().to_owned(),
                o["seconds"].as_u64().unwrap(),
                o["copies"].as_u64().unwrap(),
            ));
            Ok(report(a["blueprint"] == "b"))
        },
    )
    .unwrap();
    assert_eq!(
        seen,
        vec![
            ("a".into(), 120, 32),
            ("fix-a".into(), 12, 1),
            ("b".into(), 12, 1),
            ("b".into(), 120, 32)
        ]
    );
    assert_eq!(r["attempts"][0]["measurement"], report(false));
    assert_eq!(r["attempts"][1]["parent"], 0);
    assert_eq!(r["attempts"][1]["phase"], "screen");
    assert_eq!(r["attempts"][2]["screen"]["measurement"], report(true));
    assert_eq!(r["selected"], 2);
    assert_eq!(r["layout"]["verified"], true);
    assert_eq!(r["options"]["copies"], 32);
    assert_eq!(r["measurement"], report(true));
}

#[test]
fn depleted_budget_publishes_the_complete_trace_with_draft_status() {
    let policy = Policy::parse(&json!({"strict":true,"keep":5}), &json!({"candidates":2})).unwrap();
    let r = select(
        policy,
        pool(&["a", "a", "b", "c"]),
        |a, _| Ok(Some(a.clone())),
        |a, _| Ok(report(a["blueprint"] == "c")),
    )
    .unwrap();
    assert_eq!(r["limit"], 2);
    assert_eq!(r["duplicates"], 2);
    assert_eq!(r["stop"], "budget");
    assert_eq!(r["attempts"][0]["repair"], "duplicate");
    assert_eq!(r["attempts"][1]["diagnosis"]["outputs"][0]["minimum"], 1);
    assert_eq!(r["layout"]["blueprint"], "a");
    assert_eq!(r["layout"]["verified"], false);
    assert_eq!(r["options"]["seconds"], 105);
    assert_eq!(r["attempts"][1]["options"]["seconds"], 15);
    assert_eq!(r["verified"], false);
}

#[test]
fn mean_criteria_never_exclude_by_prefix_and_replica_failure_retries() {
    let policy = Policy::parse(
        &json!({"strict":true,"keep":2}),
        &json!({"strict":false,"repair":false,"copies":2}),
    )
    .unwrap();
    assert_eq!(policy.limit, 2);
    let mut failures = report(true);
    failures["passed"] = json!(false);
    failures["replicas"] = json!({"validation":{"passed":false,"failures":3}});
    let r = select(
        policy,
        pool(&["a", "b"]),
        |_, _| panic!(),
        |a, cfg| {
            assert_eq!(cfg["seconds"], 105);
            assert_eq!(cfg["copies"], 2);
            Ok(if a["blueprint"] == "a" {
                failures.clone()
            } else {
                report(true)
            })
        },
    )
    .unwrap();
    assert_eq!(r["attempts"][0]["diagnosis"]["reason"], "replicas");
    assert_eq!(r["attempts"][1]["phase"], "full");
    assert_eq!(r["selected"], 1);
}

#[test]
fn a_successful_screen_does_not_hide_later_misses() {
    let policy = Policy::parse(&json!({"strict":true}), &json!({})).unwrap();
    let r = select(
        policy,
        pool(&["a"]),
        |_, _| Ok(Some(layout("b"))),
        |_, cfg| Ok(report(cfg["seconds"] == 15)),
    )
    .unwrap();
    assert_eq!(r["stop"], "exhausted");
    assert_eq!(r["attempts"][1]["phase"], "full");
    assert_eq!(r["attempts"][1]["screen"]["measurement"]["passed"], true);
    assert_eq!(r["attempts"][1]["measurement"]["passed"], false);
    assert_eq!(r["verified"], false);
}

#[test]
fn failed_experiments_are_distinct_from_failed_throughput() {
    for invalid in [
        json!({"candidates":0}),
        json!({"repair":0}),
        json!({"strcit":false}),
    ] {
        assert!(Policy::parse(&json!({}), &invalid).is_err());
    }
    let policy = Policy::parse(&json!({}), &json!({})).unwrap();
    let err = select(
        policy,
        pool(&["a", "b"]),
        |_, _| panic!(),
        |_, _| Err("no game".into()),
    )
    .unwrap_err();
    assert_eq!(err, "no game");
}

#[test]
fn successive_repairs_are_charged_to_the_same_budget() {
    let p = Policy::parse(&json!({}), &json!({"candidates":3})).unwrap();
    let result = select(
        p,
        pool(&["a", "unmeasured"]),
        |original, _| {
            let change = if original["blueprint"] == "a" {
                "b"
            } else {
                "c"
            };
            Ok(Some(layout(change)))
        },
        |a, _| Ok(report(a["blueprint"] == "c")),
    )
    .unwrap();
    assert_eq!(result["verified"], true);
    assert_eq!(result["selected"], 2);
    assert_eq!(result["attempts"][1]["parent"], 0);
    assert_eq!(result["attempts"][2]["parent"], 1);
}

#[test]
fn unproductive_repairs_yield_to_the_next_candidate_at_equal_warmup() {
    let p = Policy::parse(
        &json!({"strict":true,"warmup":1,"seconds":3,"sample":1}),
        &json!({}),
    )
    .unwrap();
    let r = select(
        p,
        pool(&["a", "b"]),
        |a, _| {
            assert_eq!(a["blueprint"], "a");
            Ok(Some(layout("slow")))
        },
        |a, options| {
            let mut response = report(a["blueprint"] == "b");
            for key in ["warmup", "seconds", "strict"] {
                response[key] = options[key].clone();
            }
            response["cases"][0]["outputs"][0]["series"] = if a["blueprint"] == "a" {
                json!([0, 1, 0, 0])
            } else {
                json!([0, 1])
            };
            Ok(response)
        },
    )
    .unwrap();
    assert_eq!(r["attempts"][1]["repair"], "no-progress");
    assert_eq!(r["layout"]["blueprint"], "b");
}
