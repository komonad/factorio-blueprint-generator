//! Attribute physical belt length to material flows, then reopen the
//! production choices that can eliminate or shorten the most expensive link.
use super::{data, large, Job, Plan};
use crate::board::{BeltTier, Board};
use crate::report::Candidate;
use serde_json::json;
use std::collections::BTreeMap;

pub(super) fn enabled(job: &Job, plan: &Plan) -> bool {
    plan.processes.len() >= 2
        && !job.recycle_overflow
        && plan.recycle_s.is_empty()
        && !data().heating.contains(&plan.surface)
        && job.design.is_empty()
        && job.floor.is_empty()
        && job.allocation.is_empty()
        && !large(job, plan)
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) enum Move {
    Contact { output: String, input: String },
    Split { item: String, limit: f64 },
    Face { item: String, counter: bool },
    Repack,
}

impl Move {
    pub(super) fn apply(&self, job: &mut Job) {
        // Edge clearances depend on the old placement and must be measured again.
        job.floor.remove("crop");
        job.design.insert("shared".into(), json!(true));
        let edit = match self {
            Self::Contact { output, input } => json!([output, "contact", input]),
            Self::Split { item, limit } => json!([item, "row_limit", limit]),
            Self::Face { item, counter } => json!([
                item,
                "feed_mode",
                if *counter { "counter" } else { "forward" }
            ]),
            Self::Repack => {
                job.floor.insert("aspect".into(), json!(1.2));
                job.floor.insert("reverse".into(), json!(true));
                job.floor.insert("locality".into(), json!(1.0));
                return;
            }
        };
        let choices = job
            .design
            .entry("choices".into())
            .or_insert_with(|| json!([]));
        if let Some(a) = choices.as_array_mut() {
            a.push(edit);
        }
    }
}

fn lengths(b: &Board) -> BTreeMap<&str, usize> {
    let mut lengths = BTreeMap::new();
    for e in &b.entities {
        if BeltTier::component(&e.name).is_some() {
            for k in &e.cargo {
                *lengths.entry(k.as_str()).or_default() += e.size.area() as usize;
            }
        }
    }
    for t in &b.tunnels {
        if let Some(e) = b.get(t.a) {
            for k in &e.cargo {
                *lengths.entry(k.as_str()).or_default() += (t.a.distance(t.b) - 1) as usize;
            }
        }
    }
    lengths
}

pub(super) fn proposals(plan: &Plan, candidate: &Candidate) -> Vec<Move> {
    let replay = &candidate.replay;
    let fixed = |k: &str, field: &str| {
        replay["design"]["choices"]
            .as_array()
            .is_some_and(|a| a.iter().any(|v| v[0] == k && v[1] == field))
    };
    let lengths = lengths(&candidate.b);
    let mut edges = Vec::new();
    for c in &plan.processes {
        let Some((out, _)) = c.solid_output() else {
            continue;
        };
        for k in c.inputs.keys() {
            if let Some(&distance) = lengths.get(k.as_str()) {
                if distance > 3 && !plan.inputs_s.contains_key(k) {
                    edges.push((std::cmp::Reverse(distance), k, out));
                }
            }
        }
    }
    edges.sort_unstable();
    let mut moves = Vec::new();
    let long = candidate.metrics["aspect_ratio"]
        .as_f64()
        .is_some_and(|a| a > 2.);
    for (_, input, output) in edges.iter().take(3).copied() {
        if !fixed(output, "contact")
            && plan
                .processes
                .iter()
                .any(|p| !p.beacons && p.outputs.contains_key(input) && p.inputs.len() == 1)
            && plan
                .processes
                .iter()
                .any(|p| !p.beacons && p.outputs.contains_key(output) && p.inputs.len() <= 2)
        {
            moves.push(Move::Contact {
                output: output.into(),
                input: input.clone(),
            });
        }
    }
    if long && replay["floor"]["aspect"].is_null() {
        moves.push(Move::Repack);
    }
    let trial = replay["floor"]["variant"]
        .as_u64()
        .unwrap_or(candidate.trial as u64);
    for (_, input, output) in edges.into_iter().take(2) {
        for k in [output, input] {
            if !fixed(k, "feed_mode") {
                moves.push(Move::Face {
                    item: k.into(),
                    counter: trial % 3 == 2,
                });
            }
        }
    }
    if long {
        let widest = plan
            .processes
            .iter()
            .filter_map(|p| {
                let (k, q) = p.solid_output()?;
                if fixed(k, "row_limit") {
                    return None;
                }
                let length = lengths.get(k).copied()?;
                let n = candidate
                    .b
                    .entities
                    .iter()
                    .filter(|e| e.recipe == p.recipe)
                    .count();
                (n >= 4).then_some((length, k, p.runs_s * q))
            })
            .max_by_key(|&(length, _, _)| length);
        if let Some((_, item, q)) = widest {
            moves.push(Move::Split {
                item: item.into(),
                limit: q / 2.,
            });
        }
    }
    moves
}
