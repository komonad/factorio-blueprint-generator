//! Cargo contracts move finite inventory between plots sharing a simulation.
//! Demand is tested at the final sinks. An upstream export can pause while
//! its receiving buffer is full, so its output belt is not a terminal meter.
use super::{data, integer, measure, near, num, rows, text, Options, Result, Spec};
use crate::catalog::{Map, Rates};
use crate::linear::{decimal, number, scalar, whole, Q};
use num_traits::{ToPrimitive, Zero};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;

#[derive(Serialize)]
struct Contract<'a> {
    origin: &'a str,
    destination: &'a str,
    item: &'a str,
    batch: u64,
    period: f64,
    delay: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    lifetime: Option<u64>,
    #[serde(skip)]
    rate: Q,
}

fn contains(value: &Value, k: &str) -> bool {
    value.get(k).is_some()
}

fn requests(network: &Value) -> Result<(Vec<Contract<'_>>, Vec<String>)> {
    let mut issues = Vec::new();
    let mut result = Vec::new();
    if let Some(start) = network["startup_blocked"].as_object() {
        for (site, missing) in start {
            issues.push(format!("{site} 缺少启动库存 · {missing}"));
        }
    }
    let mut seen = BTreeSet::new();
    for route in rows(&network["shipments"])? {
        let origin = text(&route["origin"])?;
        let destination = text(&route["destination"])?;
        let item = text(&route["item"])?;
        if origin == destination || !seen.insert((origin, destination, item)) {
            return Err(format!(
                "重复航线或起讫地相同 · {origin} → {destination} · {item}"
            ));
        }
        let a = &network["sites"][origin];
        let z = &network["sites"][destination];
        if a["job"].is_null()
            || z["job"].is_null()
            || !contains(&a["production"]["targets"], item)
            || contains(&a["demand_s"], item)
            || contains(&a["production"]["surplus_s"], item)
            || contains(&a["imports_s"], item)
            || !contains(&z["production"]["inputs"], item)
            || contains(&z["purchased_s"], item)
            || contains(&z["exports_s"], item)
            || contains(&z["demand_s"], item)
        {
            issues.push(format!(
                "{origin} → {destination} · {item} 需要中转或共享接口"
            ));
        }
        let batch = match route.get("per_launch").filter(|v| !v.is_null()) {
            Some(n) => integer(n)?,
            None => {
                data()
                    .cargo
                    .get(item)
                    .ok_or_else(|| format!("缺少货物堆叠量 {item}"))?
                    .stack
            }
        };
        let rate = number(text(&route["exact_per_min"])?)? / whole(60);
        let delay = integer(&route["travel_ticks"])?;
        if batch == 0
            || rate <= Q::zero()
            || !near(scalar(&rate) * 60., num(&route["per_min"])?)
            || delay > u32::MAX as u64
        {
            return Err(format!("运输批次或速率无效 · {item}"));
        }
        let period = scalar(&(whole(60) * whole(batch) / &rate));
        if !period.is_finite() || period < 1. {
            issues.push(format!("{item} 发货频率超出逐 tick 仿真能力"));
        }
        let lifetime = data().spoil_ticks.get(item).copied();
        if lifetime.is_some_and(|n| delay >= n) {
            issues.push(format!("{item} 到达前会腐烂"));
        }
        result.push(Contract {
            origin,
            destination,
            item,
            batch,
            period,
            delay,
            lifetime,
            rate,
        });
    }
    Ok((result, issues))
}

fn duration(contracts: &[Contract<'_>], network: &Value, default: u64) -> Result<u64> {
    let mut period = 1u64;
    let mut align = |q: Q| {
        let mut a = period;
        let mut b = q.numer().to_u64().unwrap_or(u64::MAX);
        let n = b;
        while b != 0 {
            (a, b) = (b, a % b);
        }
        period = (period / a.max(1)).saturating_mul(n);
    };
    for c in contracts {
        align(whole(c.batch) / &c.rate);
    }
    for site in network["sites"].as_object().ok_or("缺少联运地表")?.values() {
        for (k, rate) in site["demand_s"].as_object().ok_or("缺少地表需求")? {
            let q = num(rate)?;
            if !data().is_fluid(k) && q > 0. {
                align(whole(data().stack(k).min(4)) / decimal(q));
            }
        }
    }
    Ok(if period > 0 && period <= 2 * default {
        default.div_ceil(period) * period
    } else {
        default
    })
}

fn layouts(network: &Value) -> Result<Vec<Value>> {
    let mut result = Vec::new();
    for (site, item) in network["sites"].as_object().ok_or("缺少联运地表")? {
        if item["job"].is_null() {
            if item["demand_s"].as_object().is_some_and(|d| !d.is_empty()) {
                return Err(format!("{site} 缺少终端工厂"));
            }
            continue;
        }
        let mut layout = if let Some(v) = item.get("result") {
            v.clone()
        } else {
            let source =
                crate::generate(&item["job"].to_string()).map_err(|e| format!("{site} · {e}"))?;
            serde_json::from_str(&source).map_err(|e| e.to_string())?
        };
        if layout["surface"] != *site {
            return Err(format!("联运工厂地表不符 · {site}"));
        }
        layout["id"] = json!(site);
        let spec = Spec::build(&layout, site)?;
        let mut actual = Rates::new();
        for o in rows(&spec.raw["sinks"])? {
            *actual.entry(text(&o["name"])?.into()).or_default() += num(&o["rate"])?;
        }
        let mut expected = Rates::new();
        for key in ["targets", "surplus_s"] {
            if let Some(q) = item["production"][key].as_object() {
                for (k, v) in q {
                    *expected.entry(k.to_owned()).or_default() += num(v)?;
                }
            }
        }
        if actual.len() != expected.len()
            || expected
                .iter()
                .any(|(k, &v)| !actual.get(k).is_some_and(|&q| near(q, v)))
        {
            return Err(format!("{site} 出口与联运计划不一致"));
        }
        result.push(layout);
    }
    Ok(result)
}

fn adjust(cargo: &mut Value, cases: &Map<&Value>) -> Result<()> {
    for section in ["sources", "destinations"] {
        let group = &cargo["final"][section];
        let keys = group
            .as_object()
            .ok_or("缺少货量快照")?
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        for key in keys {
            let (site, item) = key.split_once('/').ok_or("货物端口名称无效")?;
            let c = cases
                .get(site)
                .ok_or_else(|| format!("缺少地表测量 · {site}"))?;
            for field in ["produced", "used"] {
                if field == "used" && section == "sources" {
                    continue;
                }
                let mut total = 0.;
                for m in rows(&c["machines"])? {
                    let Some(r) = m["recipe"].as_str().and_then(|k| data().recipes.get(k)) else {
                        continue;
                    };
                    let map = if field == "used" {
                        &r.input_ignored_by_stats
                    } else {
                        &r.ignored_by_stats
                    };
                    let Some(&amount) = map.get(item) else {
                        continue;
                    };
                    let made = integer(&m["lifetime"])?;
                    let ordinary = if r.prod {
                        integer(&m["ordinary_lifetime"])?
                    } else {
                        made
                    };
                    if ordinary > made || m["set_recipe"] == true {
                        return Err("联运催化剂生产计数不完整".into());
                    }
                    total += ordinary as f64 * amount;
                }
                if total == 0. {
                    continue;
                }
                let delta = c["flow_adjustments"][item][field]
                    .as_f64()
                    .unwrap_or_default();
                for (moment, change) in [("initial", total - delta), ("final", total)] {
                    let port = &mut cargo[moment][section][&key];
                    let raw = num(&port[field])?;
                    if change < 0. {
                        return Err("联运库存修正为负".into());
                    }
                    port[format!("reported_{field}")] = json!(raw);
                    port[field] = json!(raw + change);
                }
            }
        }
    }
    Ok(())
}

fn stock(snapshot: &Value, contracts: &[Contract<'_>]) -> Result<()> {
    let routes = rows(&snapshot["shipments"])?;
    if contracts.len() != routes.len() {
        return Err("运输记录数量与合同不符".into());
    }
    let mut dispatched = Map::<u128>::new();
    let mut received = Map::<u128>::new();
    for (c, r) in contracts.iter().zip(routes) {
        let quantity = |k: &str| integer(&r[k]).map(u128::from);
        let batch = c.batch as u128;
        let sent = quantity("dispatched")?;
        let delivered = quantity("arrived")?;
        let in_flight = quantity("in_transit")?;
        let rejected = quantity("rejected")?;
        if r["origin"] != c.origin
            || r["destination"] != c.destination
            || r["item"] != c.item
            || r["batch"] != c.batch
            || r["flight_limit"] != 1 + (c.delay as f64 / c.period).ceil() as u64
            || sent != quantity("departures")? * batch
            || delivered != quantity("arrivals")? * batch
            || rejected % batch != 0
            || sent != delivered + in_flight + rejected
            || in_flight > batch * quantity("flight_limit")?
        {
            return Err(format!("在途货量不守恒 · {}", c.item));
        }
        if delivered > 0
            && integer(&r["first_arrival"])?
                < integer(&r["first_departure"])?.saturating_add(c.delay)
        {
            return Err(format!("货物早于最短飞行时间到达 · {}", c.item));
        }
        *dispatched
            .entry(format!("{}/{}", c.origin, c.item))
            .or_default() += sent;
        *received
            .entry(format!("{}/{}", c.destination, c.item))
            .or_default() += delivered;
    }
    for (key, totals) in [("sources", dispatched), ("destinations", received)] {
        let ports = snapshot[key].as_object().ok_or("缺少货物端口")?;
        if ports.len() != totals.len() {
            return Err("货物端口数量不符".into());
        }
        for (k, total) in totals {
            let p = ports.get(&k).ok_or_else(|| format!("缺少货物端口 · {k}"))?;
            let waiting = integer(&p["waiting"])? as u128 + integer(&p["expired"])? as u128;
            let made = num(&p["produced"])?;
            if key == "sources" {
                let n = integer(&p["withdrawn"])? as u128;
                if n != total + waiting || n as f64 > made {
                    return Err(format!("发运量超过产出 · {k}"));
                }
            } else {
                let n = integer(&p["inserted"])? as u128;
                let stored = integer(&p["stored"])? as u128;
                let used = num(&p["used"])?;
                if n + waiting != total
                    || stored > n
                    || made < 0.
                    || used < 0.
                    || ((n - stored) as f64 + made) < used
                {
                    return Err(format!("收货端库存不守恒 · {k}"));
                }
            }
        }
    }
    Ok(())
}

fn delivered(cargo: &Value, contracts: &[Contract<'_>], seconds: u64) -> Result<Vec<Value>> {
    let start = &cargo["initial"];
    let end = &cargo["final"];
    stock(start, contracts)?;
    stock(end, contracts)?;
    let mut results = Vec::new();
    for (i, c) in contracts.iter().enumerate() {
        let (a, z) = (&start["shipments"][i], &end["shipments"][i]);
        let change = |field: &str| {
            integer(&z[field])?
                .checked_sub(integer(&a[field])?)
                .ok_or_else(|| format!("累计货量减小 · {}", c.item))
        };
        change("departures")?;
        change("rejected")?;
        let n = change("arrivals")?;
        let received = change("arrived")?;
        let minimum = (&c.rate * whole(seconds) / whole(c.batch))
            .to_integer()
            .to_u64()
            .ok_or("运输批次数溢出")?
            .max(1);
        let mut passed = n >= minimum;
        let mut record = json!({"origin":c.origin,"destination":c.destination,"item":c.item,"loads":n,
            "minimum_loads":minimum,"received":received,"target_s":scalar(&c.rate),"received_s":received as f64/seconds as f64});
        if let Some(life) = c.lifetime {
            let from = &end["sources"][format!("{}/{}", c.origin, c.item)];
            let to = &end["destinations"][format!("{}/{}", c.destination, c.item)];
            if integer(&z["arrivals"])? != 0 {
                let remaining = integer(&z["minimum_remaining"])?;
                if remaining == 0 || remaining > life.saturating_sub(c.delay) {
                    return Err(format!("到达新鲜度异常 · {}", c.item));
                }
                record["minimum_arrival_freshness"] = json!(remaining as f64 / life as f64);
            }
            record["expired_at_origin"] = from["expired"].clone();
            record["expired_at_destination"] = to["expired"].clone();
            record["rejected"] = z["rejected"].clone();
            passed &= from["expired"] == 0 && to["expired"] == 0 && z["rejected"] == 0;
        }
        record["passed"] = json!(passed);
        results.push(record);
    }
    Ok(results)
}

fn mixed_inputs(network: &Value, cargo: &Value, cases: &Map<&Value>) -> Result<Vec<Value>> {
    let mut result = Vec::new();
    for (key, end) in cargo["final"]["destinations"]
        .as_object()
        .ok_or("收货端快照缺失")?
    {
        let start = &cargo["initial"]["destinations"][key];
        let (site, k) = key.split_once('/').ok_or("货物端口名称错误")?;
        let supply = &network["sites"][site]["production"]["materials"][k];
        let flow = &cases.get(site).ok_or("缺少收货地表测量")?["flows"][k];
        let change = |field: &str| -> Result<f64> {
            let amount = num(&end[field])? - num(&start[field])?;
            let key = format!("reported_{field}");
            let before = num(start.get(&key).unwrap_or(&start[field]))?;
            let after = num(end.get(&key).unwrap_or(&end[field]))?;
            if amount < 0. || field != "inserted" && !near(after - before, num(&flow[field])?) {
                return Err(format!("{site} · {k} 收货量与地表记录不一致"));
            }
            Ok(amount)
        };
        let local = change("produced")?;
        let used = change("used")?;
        let imported = change("inserted")?;
        if let Some(rates) = supply["internal_supply_s"]
            .as_object()
            .filter(|m| !m.is_empty())
        {
            let required = rates.values().map(num).sum::<Result<f64>>()?;
            result.push(json!({"surface":site,"item":k,"local_target_s":required,"import_target_s":num(&supply["rate_s"])?,
                "produced":local,"used":used,"inserted":imported,"inventory_change":local+imported-used}));
        } else if !near(num(&end["produced"])?, 0.) {
            return Err(format!("{site} · {k} 存在未声明的本地产量"));
        }
    }
    Ok(result)
}

fn terminals(
    network: &Value,
    cases: &Map<&Value>,
    warmup: u64,
    seconds: u64,
) -> Result<Vec<Value>> {
    let mut result = Vec::new();
    for (site, c) in cases {
        let plan = &network["sites"][site];
        let surplus = &plan["production"]["surplus_s"];
        let mut targets = Rates::new();
        for group in [&plan["demand_s"], surplus] {
            if let Some(entries) = group.as_object() {
                for (item, v) in entries {
                    *targets.entry(item.clone()).or_default() += num(v)?;
                }
            }
        }
        for (item, target) in targets {
            let outputs = rows(&c["outputs"])?
                .iter()
                .filter(|o| o["name"] == item)
                .collect::<Vec<_>>();
            if outputs.is_empty()
                || !near(
                    outputs
                        .iter()
                        .map(|o| num(&o["target"]))
                        .sum::<Result<f64>>()?,
                    target,
                )
            {
                return Err(format!("终端需求与出口规格不一致 · {site}/{item}"));
            }
            let mut series = vec![0.; seconds as usize];
            for o in &outputs {
                let values = rows(&o["series"])?;
                if values.len() != (warmup + seconds) as usize {
                    return Err("终端逐秒记录不完整".into());
                }
                for (t, q) in series.iter_mut().zip(&values[warmup as usize..]) {
                    *t += num(q)?;
                }
            }
            let total = series.iter().sum::<f64>();
            let low = series.iter().copied().fold(f64::INFINITY, f64::min);
            let high = series.iter().copied().fold(0., f64::max);
            let flow = &c["flows"][&item];
            let made = if data().is_fluid(&item) {
                outputs
                    .iter()
                    .map(|o| num(&o["produced"]))
                    .sum::<Result<f64>>()?
            } else {
                num(&flow["produced"])?
                    + c["flow_adjustments"][&item]["produced"]
                        .as_f64()
                        .unwrap_or_default()
            };
            let mut record = json!({"surface":site,"item":item,"target_s":target,"total":total,"rate_s":total/seconds as f64,
                "produced":made,"used":num(&flow["used"])?,"minimum":low,"maximum":high,
                "short_seconds":series.iter().filter(|&&n|n+1e-6<target).count(),
                "passed":outputs.iter().all(|o|o["passed"]==true),
                "strict_passed":outputs.iter().all(|o|o["strict_passed"]==true)});
            if let Some(v) = surplus.get(&item) {
                record["surplus_s"] = v.clone();
            }
            result.push(record);
        }
    }
    Ok(result)
}

/// Run a planned transport network with real sending and receiving inventories.
/// The probe models timed cargo batches between sites, excluding rocket flight physics.
pub fn verify_network(network: &Value, options: &Value) -> Result<Value> {
    if !network["shipments"].is_array()
        || network["sites"].as_object().is_none_or(|m| m.is_empty())
        || network.get("version").is_some_and(|v| *v != data().version)
    {
        return Err("需要同版本的运输网络规划结果".into());
    }
    let (contracts, issues) = requests(network)?;
    if !issues.is_empty() {
        return Ok(json!({"status":"planning-only","issues":issues}));
    }
    if contracts.is_empty() {
        return Ok(json!({"status":"local"}));
    }
    let layouts = layouts(network)?;
    let cfg = Options::parse(options)?;
    if cfg.copies != 1 {
        return Err("联运需要每地表一个独立工厂".into());
    }
    let mut flags = options.clone();
    if options.get("seconds").is_none() {
        flags["seconds"] = json!(duration(&contracts, network, cfg.seconds)?);
    }
    if options.get("job").is_none() {
        flags["job"] = json!("network");
    }
    flags["shipments"] = json!(contracts);
    flags["activity"] = json!(true);
    let report = measure(&layouts, &flags)?;
    let seconds = integer(&report["seconds"])?;
    let warmup = integer(&report["warmup"])?;
    let cases = rows(&report["cases"])?
        .iter()
        .map(|c| Ok((text(&c["id"])?.to_string(), c)))
        .collect::<Result<Map<_>>>()?;
    let mut cargo = report["cargo"].clone();
    adjust(&mut cargo, &cases)?;
    let loads = delivered(&cargo, &contracts, seconds)?;
    let mixed = mixed_inputs(network, &cargo, &cases)?;
    let outputs = terminals(network, &cases, warmup, seconds)?;
    let intact = cases
        .values()
        .all(|c| c["errors"].as_array().is_some_and(|e| e.is_empty()))
        && loads.iter().all(|r| r["passed"] == true)
        && !outputs.is_empty();
    let passed = intact && outputs.iter().all(|o| o["passed"] == true);
    let strict_passed = intact && outputs.iter().all(|o| o["strict_passed"] == true);
    Ok(
        json!({"status":if passed{"verified"}else{"failed"},"passed":passed,"strict_passed":strict_passed,
        "strict":cfg.strict,"seconds":seconds,"warmup":warmup,"outputs":outputs,"deliveries":loads,"mixed_inputs":mixed,
        "inventory":cargo,"measurement":report}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_disappearing_or_early_cargo() {
        let route = Contract {
            origin: "vulcanus",
            destination: "nauvis",
            item: "iron-plate",
            batch: 10,
            period: 600.,
            delay: 60,
            lifetime: None,
            rate: whole(1),
        };
        let routes = [route];
        let mut sample = json!({"sources":{"vulcanus/iron-plate":{"waiting":2,"expired":0,"produced":12,"withdrawn":12}},
            "destinations":{"nauvis/iron-plate":{"waiting":1,"inserted":9,"used":8,"stored":1,"produced":0,"expired":0}},
            "shipments":[{"origin":"vulcanus","destination":"nauvis","item":"iron-plate","batch":10,"arrivals":1,"departures":1,
            "in_transit":0,"rejected":0,"flight_limit":2,"first_arrival":65,"first_departure":5,"arrived":10,"dispatched":10}]});
        stock(&sample, &routes).unwrap();
        sample["shipments"][0]["first_arrival"] = json!(64);
        assert!(stock(&sample, &routes).is_err());
        sample["shipments"][0]["first_arrival"] = json!(65);
        sample["destinations"]["nauvis/iron-plate"]["stored"] = json!(2);
        assert!(stock(&sample, &routes).is_err());
    }
}
