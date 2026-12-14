//! Reconcile per-machine completions against the independent surface counters.
//! Returned catalysts contribute only to ordinary crafts, never to bonus crafts.

use super::{array, integer, near, num, rows, text, Result};
use crate::catalog::{data, Map, Rates};
use crate::quality::Quality;
use serde_json::{json, Value};
use std::collections::BTreeSet;

fn progress(machine: &Value) -> Result<Map<u64>> {
    let finished = integer(&machine["crafts"])?;
    if machine["set_recipe"] == true {
        let mut tally = Map::new();
        for (k, v) in machine["completions"]
            .as_object()
            .ok_or("切配方完成计数缺失")?
        {
            tally.insert(k.clone(), integer(v)?);
        }
        if super::sum_counts(
            machine["completions"]
                .as_object()
                .ok_or("缺少完成计数")?
                .values(),
        )? != finished
        {
            return Err("切配方完成次数不匹配".into());
        }
        return Ok(tally);
    }
    if let Some(k) = machine["recipe"].as_str() {
        return Ok(Map::from([(k.to_owned(), finished)]));
    }
    if finished > 0 {
        return Err("有生产记录的设备缺少配方".into());
    }
    Ok(Map::new())
}

fn utilization(
    m: &Value,
    recipe: &str,
    levels: &Value,
    grades: Quality,
    seconds: u64,
    crafts: f64,
) -> Result<f64> {
    let db = data();
    let r = db.recipes.get(recipe).ok_or("找不到设备配方")?;
    let tool = db.machines.get(text(&m["name"])?).ok_or("找不到设备原型")?;
    let prod = integer(&m["productivity_modules"])? as f64;
    let quality = grades.modules.multiplier(db);
    let bonus = db.bonus.get(recipe).map_or(0., |(tech, factor)| {
        levels[tech].as_f64().unwrap_or_default() * factor
    });
    let efficiency = 1.
        + (tool.prod
            + bonus
            + prod * quality * db.modules["productivity-module-3"]["productivity"])
            .min(r.limit);
    let speed = if m["set_recipe"] == true {
        let speed = integer(&m["speed_modules"])? as f64;
        let transmitted = if tool.beacons {
            db.transmission(integer(&m["beacons"])? as usize, grades.beacons)
        } else {
            0.
        };
        let factor = 1.
            + prod * db.modules["productivity-module-3"]["speed"]
            + (speed + transmitted) * quality * db.modules["speed-module-3"]["speed"];
        grades.machines.multiplier(db) * tool.speed * factor.max(0.2)
    } else {
        num(&m["speed"])?
    };
    if speed <= 0. {
        return Err("设备工作速度无效".into());
    }
    Ok(crafts * r.time / (speed * efficiency * seconds as f64))
}

pub(super) fn reconcile(
    case: &mut Value,
    levels: &Value,
    quality: Quality,
    seconds: u64,
) -> Result<()> {
    let db = data();
    let liquids = rows(&case["outputs"])?
        .iter()
        .filter_map(|v| {
            v["name"]
                .as_str()
                .filter(|k| db.is_fluid(k))
                .map(str::to_owned)
        })
        .collect::<BTreeSet<_>>();
    let mut reported = Rates::new();
    let mut physical = Rates::new();
    let mut adjustments = Map::<Rates>::new();
    let mut fuels = Rates::new();
    for m in array(&mut case["machines"])? {
        if let Some(fuel) = m["fuel"].as_str() {
            *fuels.entry(fuel.into()).or_default() += num(&m["fuel_used"])? / seconds as f64;
        }
        let tally = progress(m)?;
        let mut used = 0.;
        for (name, &n) in &tally {
            let r = db
                .recipes
                .get(name)
                .ok_or_else(|| format!("未知实测配方 {name}"))?;
            used += utilization(m, name, levels, quality, seconds, n as f64)?;
            let ordinary = || -> Result<f64> {
                if !r.prod {
                    return Ok(n as f64);
                }
                if m["set_recipe"] == true {
                    return Err("切配方催化剂计数不完整".into());
                }
                let base = integer(&m["ordinary_crafts"])?;
                if base > n {
                    return Err("普通生产次数超过完成总数".into());
                }
                Ok(base as f64)
            };
            for (item, amount) in &r.outputs {
                let hidden = r.ignored_by_stats.get(item).copied().unwrap_or_default();
                *reported.entry(item.clone()).or_default() += n as f64 * (amount - hidden);
                if liquids.contains(item) {
                    let exempt = r
                        .ignored_by_productivity
                        .get(item)
                        .copied()
                        .unwrap_or_default();
                    let bonus = if exempt > 0. {
                        n as f64 - ordinary()?
                    } else {
                        0.
                    };
                    *physical.entry(item.clone()).or_default() +=
                        n as f64 * amount - bonus * exempt;
                }
            }
            for (amounts, field) in [
                (&r.ignored_by_stats, "produced"),
                (&r.input_ignored_by_stats, "used"),
            ] {
                for (item, q) in amounts {
                    *adjustments
                        .entry(item.clone())
                        .or_default()
                        .entry(field.into())
                        .or_default() += q * ordinary()?;
                }
            }
        }
        m["utilization"] = if tally.is_empty() {
            Value::Null
        } else {
            json!(used)
        };
    }
    let heating = &case["heating"];
    if let Some(k) = heating["fuel"].as_str() {
        *fuels.entry(k.into()).or_default() +=
            (num(&heating["fuel_used"])? + num(&heating["feeder_fuel"])?) / seconds as f64;
    }
    let flows = case["flows"].as_object().ok_or("缺少原生物料流统计")?;
    if heating["self_fueled"] == true {
        let fuel = text(&heating["fuel"])?;
        if !near(
            num(&heating["supply"]["produced"])?,
            num(&case["flows"][fuel]["produced"])?,
        ) {
            return Err("自制燃料产量与地表计数器不符".into());
        }
    }
    adjustments.retain(|k, _| flows.contains_key(k));
    let mut diff = Rates::new();
    for (name, total) in reported {
        let actual = num(&flows
            .get(&name)
            .ok_or_else(|| format!("缺少产量统计 {name}"))?["produced"])?;
        if !near(actual, total) {
            diff.insert(name, total - actual);
        }
    }
    let mut outputs = std::mem::take(&mut case["outputs"]);
    for outlet in array(&mut outputs)? {
        let k = text(&outlet["name"])?.to_owned();
        let flow = &case["flows"][&k];
        if liquids.contains(&k) {
            if !near(num(&flow["used"])?, 0.)
                || !near(num(&flow["produced"])?, num(&outlet["reported"])?)
                || !near(
                    physical.get(&k).copied().unwrap_or_default(),
                    num(&outlet["produced"])?,
                )
            {
                return Err(format!("流体出口计数与机器产量不符 · {k}"));
            }
        } else if let Some(&extra) = adjustments
            .get(&k)
            .and_then(|m| m.get("produced"))
            .filter(|&&v| v > 0.)
        {
            let raw = num(&flow["produced"])?;
            let observed = num(outlet.get("reported").unwrap_or(&outlet["produced"]))?;
            if !near(raw, observed) {
                return Err(format!("物品出口计数与原生记录不符 · {k}"));
            }
            outlet["reported"] = json!(raw);
            outlet["produced"] = json!(raw + extra);
        }
    }
    case["outputs"] = outputs;
    case["counter_residual"] = json!(diff);
    case["fuel_s"] = json!(fuels);
    case["flow_adjustments"] = json!(adjustments);
    Ok(())
}
