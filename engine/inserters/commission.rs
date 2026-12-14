//! Recompute each discharge after beacon placement. Machines in one row
//! can have unequal speeds even when they share a common service target.
use super::{discharge, extract_capacity};
use crate::{
    board::{Board, STACK},
    catalog::data,
    plan::{Plan, EPS},
    towers,
};
use serde_json::json;
use std::collections::BTreeMap;

pub(crate) fn fit(b: &mut Board, plan: &Plan) {
    let mut drops = BTreeMap::<usize, Vec<usize>>::new();
    for (i, arm) in b.entities.iter().enumerate() {
        if arm.name != STACK || arm.attrs.get("control_behavior").is_some() {
            continue;
        }
        let from = arm.pos.step(arm.d, 1);
        let to = arm.pos.step(arm.d, -1);
        if !b.get(to).is_some_and(|e| {
            e.name.ends_with("transport-belt") || e.name.ends_with("underground-belt")
        }) {
            continue;
        }
        let Some(&id) = b.occ.get(&from) else {
            continue;
        };
        if !b.entities[id].recipe.is_empty() {
            drops.entry(id).or_default().push(i);
        }
    }
    for (id, hands) in drops {
        let machine = &b.entities[id];
        let Some(op) = plan.processes.iter().find(|p| p.recipe == machine.recipe) else {
            continue;
        };
        if op.outputs.len() != 1 {
            continue;
        }
        let Some((item, qty)) = op.solid_output() else {
            continue;
        };
        let coverage = towers::coverage_at(b, machine.pos, machine.size.0);
        let rate = op.capacity(coverage) * qty / hands.len() as f64;
        let limit = data().stack(item).min(16);
        let (needed, _) = discharge(rate, limit);
        for i in hands {
            let arm = &mut b.entities[i];
            let Some(batch) = arm.attrs["override_stack_size"]
                .as_u64()
                .map(|n| n as usize)
            else {
                continue;
            };
            if batch >= needed || extract_capacity(batch) + EPS >= rate {
                continue;
            }
            if needed >= limit {
                if let Some(a) = arm.attrs.as_object_mut() {
                    a.remove("override_stack_size");
                }
            } else {
                arm.attrs["override_stack_size"] = json!(needed);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{E, N, P};
    use crate::plan::{self, Job};
    #[test]
    fn each_machine_uses_its_own_coverage() {
        let job=Job::parse(&json!({
            "per_min":{"inserter":5400},"raw":["iron-plate","iron-gear-wheel","electronic-circuit"],
            "buildings":{"inserter":"assembling-machine-3"}
        }).to_string()).unwrap();
        let plan = plan::for_layout(&job).unwrap();
        let op = &plan.processes[0];
        let mut b = Board::default();
        let mut ids = Vec::new();
        for x in [0, 3] {
            b.machine(op, P(x, 0), N).unwrap();
            ids.push(
                b.add(STACK, P(x, 2), N, json!({"override_stack_size":8}))
                    .unwrap(),
            );
            b.belt(P(x, 3), E).unwrap();
        }
        b.beacon(P(6, 0)).unwrap();
        assert_eq!(towers::coverage_at(&b, P(0, 0), 3), 0);
        assert_eq!(towers::coverage_at(&b, P(3, 0), 3), 1);
        fit(&mut b, &plan);
        let grip = |i: usize| {
            b.entities[ids[i]].attrs["override_stack_size"]
                .as_u64()
                .unwrap_or(16)
        };
        assert_eq!(grip(0), 8);
        assert_eq!(grip(1), 16);
    }
}
