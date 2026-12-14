use super::*;
use serde_json::{json, Value};

const BASIC: &str = r#"{"per_min":{"iron-gear-wheel":120},"raw":["iron-plate"],"attempts":5}"#;

fn call(q: &mut Queue, search: &mut Search, slots: usize, answers: Vec<Value>) -> Value {
    let source = json!({"slots":slots,"answers":answers}).to_string();
    serde_json::from_str(&q.dispatch(search, &source).unwrap()).unwrap()
}

fn execute(worker: &Search, task: &Value) -> Value {
    serde_json::from_str(&Queue::default().worker(worker, &task.to_string()).unwrap()).unwrap()
}

#[test]
fn completed_trials_update_before_the_first_worker_and_merge_in_order() {
    let mut search = Search::new(BASIC).unwrap();
    let mut q = Queue::default();
    let batch = call(&mut q, &mut search, 3, vec![]);
    let tasks = batch["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 3);
    assert!(!q.idle());
    let tail = execute(&search, &tasks[2]);
    let first = call(&mut q, &mut search, 0, vec![tail]);
    assert_eq!(first["completed"], 1);
    assert_eq!(first["step"], 0);
    assert_eq!(first["solved"], 0);
    assert!(first["tasks"].as_array().unwrap().is_empty());
    let answers = tasks[..2]
        .iter()
        .rev()
        .map(|t| execute(&search, t))
        .collect();
    let next = call(&mut q, &mut search, 3, answers);
    assert_eq!(next["committed"], 3);
    assert_eq!(next["completed"], 3);
    assert_eq!(next["running"], 2);
    let snapshot = search.finish().unwrap();
    assert_eq!(search.n, 3);
    assert_eq!(snapshot, search.finish().unwrap());
    let answers = next["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .map(|t| execute(&search, t))
        .collect();
    let done = call(&mut q, &mut search, 3, answers);
    assert_eq!(done["done"], true);
    assert!(q.idle());
    assert_eq!(search.finish(), crate::generate(BASIC));
}

#[test]
fn worker_snapshot_uses_the_exact_ticket_and_committed_counts() {
    let mut search = Search::new(BASIC).unwrap();
    let mut q = Queue::default();
    let mut worker = Queue::default();
    let batch = call(&mut q, &mut search, 2, vec![]);
    let work = |worker: &mut Queue, search: &Search, t: &Value| -> Value {
        serde_json::from_str(&worker.worker(search, &t.to_string()).unwrap()).unwrap()
    };
    let answer = work(&mut worker, &search, &batch["tasks"][0]);
    assert_eq!(answer["cached"], true);
    let status = call(&mut q, &mut search, 0, vec![answer]);
    assert_eq!(status["best_id"], batch["tasks"][0]["id"]);
    let query = json!({"id":status["best_id"],"trial":status["best_trial"],"committed":status["committed"],"solved":status["solved"]});
    assert_eq!(
        worker.fetch(&search, &query.to_string()).unwrap(),
        search.finish().unwrap()
    );
    let mut wrong = query.clone();
    wrong["id"] = json!(123);
    let miss = json!({"miss":true}).to_string();
    assert_eq!(worker.fetch(&search, &wrong.to_string()).unwrap(), miss);
    let second = work(&mut worker, &search, &batch["tasks"][1]);
    assert_eq!(second["cached"], true);
    assert_eq!(worker.fetch(&search, &query.to_string()).unwrap(), miss);
    let after = call(&mut q, &mut search, 0, vec![second]);
    assert_eq!(after["solved"], 2);
    let snapshot: Value = serde_json::from_str(&search.finish().unwrap()).unwrap();
    assert_eq!(snapshot["search"]["solved"], 2);
    assert_eq!(snapshot["search"]["trial"], after["best_trial"]);
}

#[test]
fn reorder_buffer_preserves_the_best_board_without_metadata_replay() {
    let mut search = Search::new(BASIC).unwrap();
    let mut queue = Queue::default();
    let tasks = queue.issue(&search, search.steps).unwrap();
    for t in tasks.into_iter().rev() {
        let (outcome, board) = evaluate(&search.job, &search.plans, t.trial, None);
        queue
            .receive(&mut search, t.id, t.trial, outcome, board)
            .unwrap();
    }
    let winner = search.best_index().unwrap().unwrap();
    assert_eq!(
        search.cached.as_ref().unwrap().trial,
        search.passes[winner].trial
    );
    assert!(queue.boards.is_empty());
    assert_eq!(search.finish(), crate::generate(BASIC));
}

fn dependent() -> Outcome {
    Outcome {
        result: Err("area exceeded".into()),
        next: Some(Pending {
            area: 140,
            replay: json!({"design":{},"floor":{"gap":5,"seed":9007199254740993_u64},"allocation":{}}),
            movement: Refinement::Contract {
                gap: 4,
                trim: 1,
                price: 0.1,
            },
        }),
    }
}

fn fake(task: &Value, value: Outcome) -> Value {
    json!({"id":task["id"],"trial":task["trial"],"payload":serde_json::to_string(&value).unwrap()})
}

#[test]
fn an_ineligible_parent_replaces_its_prefetch_in_both_completion_orders() {
    for late in [false, true] {
        let mut search = Search::new(BASIC).unwrap();
        search.steps = 2;
        let mut q = Queue::default();
        let batch = call(&mut q, &mut search, 2, vec![]);
        let parent = fake(&batch["tasks"][0], dependent());
        let stale = execute(&search, &batch["tasks"][1]);
        let inbox = if late {
            vec![parent]
        } else {
            vec![stale.clone(), parent]
        };
        let replacement = call(&mut q, &mut search, 1, inbox);
        assert_eq!(replacement["step"], 1);
        let task = &replacement["tasks"][0];
        assert_eq!(task["trial"], 1);
        assert_ne!(task["id"], stale["id"]);
        let pending: Pending = serde_json::from_str(task["payload"].as_str().unwrap()).unwrap();
        assert_eq!(pending.replay["floor"]["seed"], 9007199254740993_u64);
        assert!(matches!(
            pending.movement,
            Refinement::Contract { gap: 4, .. }
        ));
        let actual = fake(
            task,
            Outcome {
                result: Err("moved".into()),
                next: None,
            },
        );
        let mut status = call(&mut q, &mut search, 0, vec![actual]);
        if late {
            assert_eq!(status["done"], false);
            status = call(&mut q, &mut search, 0, vec![stale]);
        }
        assert_eq!(status["done"], true);
        assert_eq!(status["evaluated"], 3);
        assert_eq!(status["completed"], 2);
        assert_eq!(status["solved"], 0);
        assert_eq!(search.errors, ["area exceeded", "moved"]);
    }
}

#[test]
fn stale_and_malformed_messages_do_not_consume_outstanding_tickets() {
    let mut search = Search::new(BASIC).unwrap();
    let mut q = Queue::default();
    let batch = call(&mut q, &mut search, 2, vec![]);
    let answer = execute(&search, &batch["tasks"][0]);
    let mut incomplete = answer.clone();
    let mut record: Value = serde_json::from_str(answer["payload"].as_str().unwrap()).unwrap();
    record["result"]["Ok"]["metrics"] = json!({});
    incomplete["payload"] = json!(record.to_string());
    for request in [
        json!({"slots":MAX_THREADS+1}),
        json!({"slots":0,"answers":[incomplete]}),
        json!({"slots":2,"answers":[answer,answer]}),
        json!({"slots":2,"answers":[answer,{"id":1,"trial":1,"payload":"{"}]}),
        json!({"slots":0,"answers":[{"id":0,"trial":1,"payload":"null"}]}),
    ] {
        assert!(q.dispatch(&mut search, &request.to_string()).is_err());
        assert_eq!(q.running.len(), 2);
        assert_eq!(search.n, 0);
    }
    call(&mut q, &mut search, 0, vec![answer.clone()]);
    assert!(q
        .dispatch(
            &mut search,
            &json!({"slots":0,"answers":[answer]}).to_string()
        )
        .is_err());
    assert!(Queue::default()
        .worker(&search, r#"{"id":7,"trial":5,"payload":"null"}"#)
        .is_err());
}

fn formulas(steps: usize) -> String {
    json!({"per_min":{"electronic-circuit":3600},"raw":["iron-plate","copper-cable"],
        "equipment":{"electronic-circuit":{"electromagnetic-plant":[0,3,5],"assembling-machine-3":[0,4]}},
        "optimize":[{"area":0.06},"inputs"],"attempts":steps}).to_string()
}

#[test]
fn a_resumed_worker_replays_the_same_equipment_enumeration() {
    let mut q = Queue::default();
    let mut search = Search::new(&formulas(2)).unwrap();
    let mut worker = Search::new(&formulas(2)).unwrap();
    for steps in [2, 7] {
        if steps > 2 {
            search.extend(5).unwrap();
            worker.extend(5).unwrap();
        }
        let mut answers = vec![];
        loop {
            let r = call(&mut q, &mut search, 3, answers);
            if r["done"] == true {
                break;
            }
            answers = r["tasks"]
                .as_array()
                .unwrap()
                .iter()
                .rev()
                .map(|v| execute(&worker, v))
                .collect();
            assert!(!answers.is_empty());
        }
        assert_eq!(search.finish(), crate::generate(&formulas(steps)));
    }
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn native_threads_preserve_all_verified_candidate_choices_and_quality() {
    use crate::quality::{active, active_modules};
    let before = (active(), active_modules());
    let mut low: Value = serde_json::from_str(BASIC).unwrap();
    low["quality"] =
        json!({"machines":"normal","modules":"uncommon","beacons":"rare","inserters":"epic"});
    for config in [formulas(6), low.to_string(), BASIC.to_string()] {
        let mut one = Search::new(&config).unwrap();
        let mut many = Search::new(&config).unwrap();
        one.run(1).unwrap();
        many.run(4).unwrap();
        assert_eq!(one.n, many.n);
        assert_eq!(one.errors, many.errors);
        assert_eq!(one.solved, many.solved);
        assert!(one.solved > 0);
        for _ in 0..=one.solved {
            assert_eq!(one.take_best().unwrap(), many.take_best().unwrap());
        }
        assert_eq!((active(), active_modules()), before);
    }
    for bad in [0, MAX_THREADS + 1] {
        assert!(crate::generate_parallel(BASIC, bad).is_err());
    }
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    debug_assertions,
    ignore = "Full-size routing runs in the release suite"
)]
fn parallel_search_replays_real_contractions() {
    let config = include_str!("../../../examples/science-narrow.json");
    let mut serial = Search::new(config).unwrap();
    serial.step();
    assert!(!serial.pending.is_empty());
    serial.run(1).unwrap();
    let mut parallel = Search::new(config).unwrap();
    parallel.run(3).unwrap();
    assert_eq!(serial.errors, parallel.errors);
    assert_eq!(serial.solved, parallel.solved);
    assert_eq!(serial.finish().unwrap(), parallel.finish().unwrap());
}
