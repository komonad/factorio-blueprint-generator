//! Recompute the physical and measured metrics of a set of archived layouts.
//! Only candidates measured under one common workload enter a comparison.

use crate::{
    catalog::Rates,
    plan::{self, Answer, Job},
    validation::{audit::consistent, Spec},
};
use serde_json::{json, Value};
use std::collections::BTreeSet;
mod measurements;
mod metrics;
mod paired;
mod selection;
#[cfg(test)]
mod tests;
use measurements::timed;
use metrics::{archive, compare_reference};
use paired::paired;
use selection::{constraints, meets, names, pareto, priorities, select, AXES};

fn rows(x: &Value) -> Answer<&[Value]> {
    x.as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| "缺少列表".into())
}

fn num(x: &Value) -> Answer<f64> {
    x.as_f64()
        .filter(|v| v.is_finite())
        .ok_or_else(|| "缺少有限数值".into())
}

fn name(v: &Value) -> Answer<&str> {
    v.as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "缺少样本名称".into())
}

fn inputs(v: &Value) -> Answer<Rates> {
    let rates: Rates =
        serde_json::from_value(v.clone()).map_err(|e| format!("无效物料流量 · {e}"))?;
    if rates.values().any(|&x| x < 0. || !x.is_finite()) {
        return Err("物料流量无效".into());
    }
    Ok(rates)
}

struct Entry {
    row: Value,
    spec: Spec,
}

/// Each archive contains a name, a generated layout, a native measurement and its
/// options. The optional generation job supplies the original price tables.
pub fn rank(archives: &[Value], settings: &Value) -> Answer<Value> {
    if archives.is_empty() {
        return Err("至少需要一个已验收样本".into());
    }
    let mut env = Value::Null;
    let mut seen = BTreeSet::new();
    let mut entries = Vec::new();
    for a in archives {
        let id = name(&a["name"])?;
        if !seen.insert(id) {
            return Err(format!("样本名称重复 · {id}"));
        }
        entries.push(archive(a, &mut env).map_err(|e| format!("{id} · {e}"))?);
    }
    // An imported layout can declare sinks without a production plan. Compare
    // every candidate on measured net withdrawals when a plan is unavailable.
    let observed = archives
        .iter()
        .any(|a| a["layout"].get("inputs_s").is_none());
    env["input_basis"] = json!(if observed { "measured" } else { "planned" });
    if observed {
        for e in &mut entries {
            e.row["inputs_s"] = e.row["metrics"]["observed_inputs_s"].clone();
            e.row["metrics"]["input_index"] = e.row["metrics"]["observed_input_index"].clone();
        }
    }
    let array = timed(&mut entries, settings, &env)?;
    let mut rows = entries.into_iter().map(|e| e.row).collect::<Vec<_>>();
    let mut reference = settings["reference"].clone();
    compare_reference(&mut reference, &mut rows, &env)?;
    let mut goal = settings["objective"]
        .as_str()
        .unwrap_or("balanced")
        .to_owned();
    let mut slack = settings
        .get("area_slack")
        .map(num)
        .transpose()?
        .unwrap_or(0.05);
    if !(0.0..=1.0).contains(&slack) {
        return Err("面积容差应在 0 到 1 之间".into());
    }
    let mut allowed = rows
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            let require_seconds = env["strict"] == true && env["period"].is_null();
            (r["array"].is_null()
                || (r["array"]["passed"] == true
                    && (!require_seconds || r["array"]["strict_passed"] == true)))
                .then_some(i)
        })
        .collect::<Vec<_>>();
    if allowed.is_empty() {
        return Err("没有通过阵列验收的样本".into());
    }
    let frontier = pareto(&rows, &allowed, AXES)?;
    let repetitions = paired(&rows, &allowed)?;
    let mut selection = Value::Null;
    let chosen = if let Some(policy) = settings.get("policy").filter(|v| !v.is_null()) {
        let job = Job::parse(&policy.to_string())?;
        let p = plan::for_layout(&job)?;
        if job.game != env["game"]
            || env["surface"] != p.surface
            || !consistent(&json!(p.outputs_s), &env["targets_s"])
            || !consistent(&json!(p.levels), &env["levels"])
            || !consistent(&json!(job.build_prices), &env["build_prices"])
            || !consistent(&json!(job.input_prices), &env["input_prices"])
        {
            return Err("筛选目标、地表、科技或价格与实测环境不同".into());
        }
        if job
            .optimize
            .iter()
            .any(|k| k == "tick_us" || k.get("tick_us").is_some())
            && array["cols"]
                .as_u64()
                .zip(array["rows"].as_u64())
                .map(|(c, r)| c * r)
                != Some(job.copies as u64)
        {
            return Err("筛选要求相同副本数的阵列计时".into());
        }
        let mut candidates = Vec::new();
        for i in allowed {
            if meets(&rows[i], &job, &p)? {
                candidates.push(i);
            }
        }
        if candidates.is_empty() {
            return Err("没有满足筛选约束的候选".into());
        }
        goal = job.objective.clone();
        slack = job.area_slack;
        let labels = names(&rows, &candidates);
        let (i, steps) = if job.optimize.is_empty() {
            (select(&rows, candidates, &goal, slack)?, vec![])
        } else {
            priorities(&rows, candidates, &job.optimize)?
        };
        selection = json!({"constraints":constraints(&job),"eligible":labels,"steps":steps});
        i
    } else if goal == "time" {
        if array.is_null() {
            return Err("按耗时排序需要匹配的阵列计时记录".into());
        }
        let labels = names(&rows, &allowed);
        let (i, steps) = priorities(
            &rows,
            allowed,
            &[json!("tick_us"), json!("area"), json!("interface_width")],
        )?;
        selection = json!({"constraints":{},"eligible":labels,"steps":steps});
        i
    } else {
        if goal != "occupancy" {
            allowed = frontier.clone();
        }
        select(&rows, allowed, &goal, slack)?
    };
    Ok(
        json!({"objective":goal,"area_slack":slack,"selection":selection,"selected":rows[chosen]["name"],
        "environment":env,"array":array,"reference":reference,"repetitions":repetitions,
        "frontier":names(&rows,&frontier),"candidates":rows}),
    )
}
