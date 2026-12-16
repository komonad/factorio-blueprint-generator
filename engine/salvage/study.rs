//! Continuous disposal of a fixed surplus before splitting it into belts.
//! Positive coefficients consume material. Negative ones return it to the pool.

use crate::catalog::{Map, Rates};
use crate::linear::{add_term, decimal, minimum, scalar, whole, Program, Terms, Q};
use crate::plan::{self, Answer, Job};
use num_traits::Zero;
use serde_json::{json, Value};
use std::collections::BTreeSet;

struct Activity {
    recipe: String,
    machine: String,
    net: Map<Q>,
    time: f64,
    effort: Q,
}

fn domain(job: &Job, feed: &Rates, depth: usize) -> Answer<Vec<Activity>> {
    let db = job.rules();
    let initial = feed
        .iter()
        .filter(|(_, q)| **q > 0.)
        .map(|(k, _)| k.clone())
        .collect::<BTreeSet<_>>();
    let mut reached = initial.clone();
    let mut activities = Vec::new();
    let mut included = BTreeSet::new();
    // Reclaim by-products to closure after each manufacturing layer. The
    // first layer uses only the original surplus as manufacturing inputs.
    for layer in 0..=depth {
        let before = if layer == 1 {
            initial.clone()
        } else {
            reached.clone()
        };
        loop {
            let size = reached.len();
            for (name, r) in &db.recipes {
                let recycle = name.ends_with("-recycling");
                if included.contains(name) || r.inputs.is_empty() || r.time <= 0. {
                    continue;
                }
                let source = if recycle { &reached } else { &before };
                if r.inputs.iter().any(|(k, _)| !source.contains(k))
                    || r.outputs
                        .iter()
                        .any(|(k, _)| db.is_fluid(k) || db.spoil_ticks.contains_key(k))
                {
                    continue;
                }
                if !recycle
                    && (layer == 0
                        || r.outputs.len() != 1
                        || job
                            .recipes
                            .get(&r.outputs[0].0)
                            .is_some_and(|key| key != name))
                {
                    continue;
                }
                let site = Some(job.surface.as_str());
                let options = db.options(r, site);
                if !db
                    .exclusion_with_recovery(r, site, recycle, &options, recycle)
                    .is_empty()
                {
                    continue;
                }
                included.insert(name.clone());
                for machine in options {
                    let m = &db.machines[machine];
                    if (machine == "recycler") != recycle
                        || (!recycle && (m.burner.is_some() || m.planning_only || m.automatic))
                        || job.buildings.get(name).is_some_and(|tool| tool != machine)
                        || job.productivity_modules.get(name).is_some_and(|&n| n != 0)
                        || job.equipment.get(name).is_some_and(|v| {
                            !v.get(machine).is_some_and(|slots| slots.contains(&0))
                        })
                    {
                        continue;
                    }
                    let modules = job.speed_override(name).unwrap_or(m.slots);
                    if modules > m.slots {
                        continue;
                    }
                    let speed = m.speed
                        * job.quality.machines.multiplier(db)
                        * job.modules.speed_factor(db, 0, modules, 0.);
                    let tech = db.bonus.get(name).map_or(0., |(key, n)| {
                        n * job.levels.get(key).copied().unwrap_or_default() as f64
                    });
                    let factor = decimal(1. + (tech + m.prod).min(r.limit));
                    let mut net: Map<Q> = r
                        .inputs
                        .iter()
                        .map(|(k, q)| (k.clone(), decimal(*q)))
                        .collect();
                    for (k, q) in &r.outputs {
                        let amount = r.output(k, *q, &factor);
                        if !amount.is_zero() {
                            reached.insert(k.clone());
                            *net.entry(k.clone()).or_default() -= amount;
                        }
                    }
                    activities.push(Activity {
                        recipe: name.clone(),
                        machine: machine.to_owned(),
                        net,
                        time: r.time,
                        effort: decimal(r.time) / decimal(speed),
                    });
                }
            }
            if reached.len() == size {
                break;
            }
        }
    }
    if activities.is_empty() {
        return Err("没有可用的余料处理工序".into());
    }
    Ok(activities)
}

fn equilibrate(feed: &Rates, ops: &[Activity]) -> Answer<Value> {
    let mut program = Program::default();
    let mut balances: Map<Terms> = feed.keys().map(|k| (k.clone(), Terms::new())).collect();
    for op in ops {
        let i = program.variable(scalar(&op.effort), None, false);
        for (k, a) in &op.net {
            add_term(balances.entry(k.clone()).or_default(), i, a.clone());
        }
    }
    let supply = |k: &String| decimal(feed.get(k).copied().unwrap_or_default());
    for (k, row) in &balances {
        program.equal(row.clone(), supply(k));
    }
    let sol = program.minimize(&[], Terms::new())?;
    for (k, row) in &balances {
        let spent: Q = row.iter().map(|(i, q)| q * &sol.rates[*i]).sum();
        if spent != supply(k) {
            return Err(format!("{k} 物料收支不平衡"));
        }
    }
    // A potential y with A^T y <= c gives a lower bound b^T y. Repair
    // floating simplex error by shrinking all prices by the same exact ratio.
    let signed = |v: Vec<f64>| {
        v.iter()
            .copied()
            .chain(v.iter().map(|q| -q))
            .collect::<Vec<_>>()
    };
    let objective = signed(balances.keys().map(|k| -scalar(&supply(k))).collect());
    let constraints = ops
        .iter()
        .map(|op| {
            (
                signed(
                    balances
                        .keys()
                        .map(|k| op.net.get(k).map_or(0., scalar))
                        .collect(),
                ),
                scalar(&op.effort),
            )
        })
        .collect();
    let dual = minimum(&objective, constraints)?;
    let n = balances.len();
    let mut prices = balances
        .keys()
        .enumerate()
        .map(|(i, k)| (k.clone(), decimal(dual[i] - dual[i + n])))
        .collect::<Map<Q>>();
    let credit =
        |op: &Activity, prices: &Map<Q>| op.net.iter().map(|(k, q)| &prices[k] * q).sum::<Q>();
    let mut factor = whole(1);
    for op in ops {
        let value = credit(op, &prices);
        if value > op.effort {
            factor = factor.min(&op.effort / value);
        }
    }
    for price in prices.values_mut() {
        *price *= &factor;
    }
    if ops.iter().any(|op| credit(op, &prices) > op.effort) {
        return Err("对偶价格超过工序耗时".into());
    }
    let lower: Q = prices.iter().map(|(k, q)| supply(k) * q).sum();
    let mut active = Vec::new();
    let mut work = [0.; 2];
    let mut total = whole(0);
    for (op, q) in ops.iter().zip(&sol.rates) {
        if q.is_zero() {
            continue;
        }
        total += &op.effort * q;
        work[usize::from(op.machine != "recycler")] += scalar(q) * op.time;
        active.push(json!({"recipe":op.recipe,"machine":op.machine,"runs_s":scalar(q)}));
    }
    if lower > total {
        return Err("对偶下界超过可行方案".into());
    }
    Ok(
        json!({"activities":ops.len(),"active":active,"recycling_time_s":work[0],
        "crafting_time_s":work[1],"machine_equivalents":scalar(&total),
        "lower_bound":scalar(&lower),"gap":scalar(&(total-lower))}),
    )
}

/// Estimate fractional machine demand for the same surplus under three
/// manufacturing domains. Machines run without beacons or productivity modules.
pub fn recovery_study(config: &str) -> Answer<Value> {
    let job = Job::parse(config)?;
    let plan = plan::for_layout(&job)?;
    let job = &*job.for_surface(&plan.surface);
    if !job.recycle_overflow || plan.recycle_s.is_empty() {
        return Err("需要启用余料回收且有剩余物料的任务".into());
    }
    let feed = &plan.recycle_s;
    let mut studies = Vec::new();
    for depth in 0..=2 {
        let mut result = equilibrate(feed, &domain(job, feed, depth)?)?;
        result["depth"] = json!(depth);
        studies.push(result);
    }
    let pairs = crate::recovery::pairs::catalog();
    Ok(
        json!({"surface":plan.surface,"surplus_s":feed,"studies":studies,
        "pair_placements":pairs.iter().map(|p| p.report()).collect::<Vec<_>>()}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn additional_processing_layers_keep_all_feasible_activities() {
        let report = recovery_study(include_str!("../../examples/fulgora-scrap.json")).unwrap();
        let runs = report["studies"].as_array().unwrap();
        assert_eq!(runs.len(), 3);
        for (depth, d) in runs.iter().enumerate() {
            assert_eq!(d["depth"], depth);
            assert!((0.0..=1e-9).contains(&d["gap"].as_f64().unwrap()));
            assert!(d["machine_equivalents"].as_f64().unwrap() > 0.);
            if depth > 0 {
                let before = &runs[depth - 1];
                assert!(before["activities"].as_u64() <= d["activities"].as_u64());
                assert!(
                    before["machine_equivalents"].as_f64() >= d["machine_equivalents"].as_f64()
                );
            }
        }
    }

    #[test]
    fn recovery_requires_a_disposal_flow() {
        assert!(recovery_study(include_str!("../../examples/iron-smelting.json")).is_err());
    }
}
