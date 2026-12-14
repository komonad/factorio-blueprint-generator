//! The input loaders can deliver stacked items independently of the inserters
//! used inside the factory. A locally produced stream needs a stack inserter
//! at its source to use more than one layer.
use super::{allowed, throughput};
use crate::board::{BULK, STACK};
use crate::plan::{Answer, Plan};
use std::cell::RefCell;
use std::collections::BTreeSet;

thread_local! {
    static EXTERNAL: RefCell<Option<BTreeSet<String>>> = const { RefCell::new(None) };
}

pub(crate) fn stacked(item: &str) -> bool {
    EXTERNAL.with_borrow(|external| external.as_ref().is_none_or(|items| items.contains(item)))
}

pub(crate) fn supply<R>(plan: &Plan, f: impl FnOnce() -> Answer<R>) -> Answer<R> {
    if allowed(STACK) {
        return f();
    }
    let mut inputs = plan.inputs_s.keys().cloned().collect::<BTreeSet<_>>();
    for op in &plan.processes {
        for produced in op.outputs.keys() {
            inputs.remove(produced);
        }
    }
    struct Restore(Option<BTreeSet<String>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            EXTERNAL.replace(self.0.take());
        }
    }
    let _restore = Restore(EXTERNAL.replace(Some(inputs)));
    f()
}

pub(crate) fn pickup() -> &'static str {
    [BULK, "fast-inserter", "inserter"]
        .into_iter()
        .find(|&arm| allowed(arm))
        .unwrap_or(STACK)
}

pub(crate) fn output() -> &'static str {
    if allowed(STACK) {
        STACK
    } else {
        pickup()
    }
}

pub(crate) fn hand_capacity(arm: &str) -> usize {
    match arm {
        STACK => 16,
        BULK => 12,
        _ => 4,
    }
}

pub(crate) fn speed(arm: &str, mode: &str) -> f64 {
    let rate = throughput(arm, mode);
    if allowed(STACK) {
        rate
    } else if mode.starts_with("feed") {
        rate.min(throughput(arm, "feed-running-single"))
    } else if mode == "extract" {
        rate.min(throughput(arm, "extract-express"))
    } else {
        rate
    }
}
