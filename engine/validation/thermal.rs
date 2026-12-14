//! Reconstruct the heat graph and its burner controls from the exchange string.
//! Device contacts include corners. Pipe and tower connections are orthogonal.

use super::{near, num, Result};
use crate::board::*;
use crate::catalog::data;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

fn supply(b: &Board, tower: &Entity, left: i32, target: i64) -> Result<String> {
    let p = tower.pos;
    let signal = json!({"type":"virtual","name":"signal-T"});
    let control = &tower.attrs["control_behavior"];
    if control["read_temperature"] != true || control["temperature_signal"] != signal {
        return Err(format!("供热塔缺少温度信号 {p:?}"));
    }
    let id = tower.attrs["entity_number"]
        .as_u64()
        .ok_or("供热塔实体编号缺失")? as usize;
    for y in p.1 - 1..=p.1 + 1 {
        let Some(arm) = b
            .get(P(p.0 - 2, y))
            .filter(|e| e.name == "burner-inserter" && e.d == W)
        else {
            continue;
        };
        let source = b
            .get(P(p.0 - 3, y))
            .filter(|e| {
                e.name == LOAD
                    && e.d == E
                    && e.pos.0 == left
                    && e.attrs["type"] == "output"
                    && e.attrs["filter_mode"] == "whitelist"
            })
            .ok_or("供热塔缺少直接燃料输入")?;
        let filters = source.attrs["filters"]
            .as_array()
            .ok_or("供热燃料过滤条件缺失")?;
        let fuel = filters
            .first()
            .and_then(|f| f["name"].as_str())
            .ok_or("供热燃料缺失")?;
        if filters.len() != 2
            || filters[1]["name"] != fuel
            || !matches!(fuel, "solid-fuel" | "rocket-fuel" | "coal")
        {
            return Err("供热燃料与入口过滤条件不匹配".into());
        }
        let a = arm.attrs["entity_number"]
            .as_u64()
            .ok_or("燃料机械臂实体编号缺失")? as usize;
        let mut wires = b
            .wires
            .iter()
            .filter(|w| [w[0], w[2]].iter().any(|&i| i == id || i == a));
        let condition = json!({"circuit_enabled": true,
            "circuit_condition":{"first_signal": signal,"constant":target,"comparator":"<"}});
        if !wires
            .next()
            .is_some_and(|w| *w == [a, 1, id, 1] || *w == [id, 1, a, 1])
            || wires.next().is_some()
            || arm.attrs["control_behavior"] != condition
        {
            return Err(format!("供热塔温控回路错误 {p:?}"));
        }
        return Ok(fuel.to_owned());
    }
    Err(format!("供热塔缺少供料臂 {p:?}"))
}

pub(super) fn check(b: &Board) -> Result<(Value, u64)> {
    if b.entities.iter().any(|e| {
        (e.name == TOWER && !e.attrs["items"].is_null())
            || (e.name == "burner-inserter"
                && e.attrs["filters"][0]["name"].is_string()
                && b.get(e.pos.step(e.d, -1)).is_some_and(|v| v.name == TOWER))
    }) {
        let record = crate::heat::self_fueled::inspect(b)?;
        let startup = super::integer(&record["estimated_startup_s"])?;
        return Ok((record, startup));
    }
    let db = data();
    let t = &db.thermal;
    let mut pipes = BTreeSet::new();
    let mut towers = BTreeMap::new();
    let mut roots = BTreeSet::new();
    for e in &b.entities {
        match e.name.as_str() {
            HEAT => {
                pipes.insert(e.pos);
            }
            TOWER => {
                towers.insert(e.pos, e);
                for &(dx, dy, d) in &t.ports {
                    roots.insert((e.pos + P(dx, dy)).step((d / 4) as u8, 1));
                }
            }
            "heat-interface" => return Err("检测到调试热源".into()),
            _ => {}
        }
    }
    let first = towers.keys().next().copied().ok_or("寒冷地表缺少供热塔")?;
    let mut pending = vec![first];
    let mut connected = BTreeSet::from([first]);
    while let Some(p) = pending.pop() {
        for &(dx, dy, d) in &t.ports {
            let q = (p + P(2 * dx, 2 * dy)).step((d / 4) as u8, 1);
            if towers.contains_key(&q) && connected.insert(q) {
                pending.push(q);
            }
        }
    }
    if connected.len() != towers.len() {
        return Err("供热塔之间缺少相邻热接口".into());
    }
    let mut distances = BTreeMap::new();
    let mut queue = VecDeque::new();
    for &p in roots.intersection(&pipes) {
        distances.insert(p, 1usize);
        queue.push_back(p);
    }
    while let Some(p) = queue.pop_front() {
        for q in p.neighbors() {
            if pipes.contains(&q) && !distances.contains_key(&q) {
                distances.insert(q, distances[&p] + 1);
                queue.push_back(q);
            }
        }
    }
    if pipes.len() != distances.len() {
        return Err("存在未接通供热塔的热管".into());
    }
    let mut consumers = 0;
    let mut watts = 0.;
    for e in &b.entities {
        let Some(&load) = db.heat_watts.get(&e.name).filter(|&&v| v > 0.) else {
            continue;
        };
        if !e
            .contact()
            .any(|p| pipes.contains(&p) || b.get(p).is_some_and(|other| other.name == TOWER))
        {
            return Err(format!("设备缺少热源接触 {} {:?}", e.name, e.pos));
        }
        consumers += 1;
        watts += load;
    }
    let capacity = towers.len() as f64 * t.watts;
    if watts > capacity {
        return Err("供热功率不足".into());
    }
    let longest = distances.values().max().copied().unwrap_or(0);
    let target =
        10 * ((t.freezing + 30. + longest as f64 * (1. + watts / 15e6)) / 10.).ceil() as i64;
    if target as f64 >= t.maximum {
        return Err("供热路径超出温差上限".into());
    }
    let left = b.bounds().0 .0;
    let fuels = towers
        .values()
        .map(|e| supply(b, e, left, target))
        .collect::<Result<BTreeSet<_>>>()?;
    if fuels.len() != 1 {
        return Err("多个供热塔的燃料种类不一致".into());
    }
    let fuel = fuels.into_iter().next().unwrap();
    let joules = t.fuels[&fuel];
    let heat = joules * t.effectivity;
    let seconds = crate::heat::startup(watts, towers.len(), distances.values().copied());
    let record = json!({
        "consumers":consumers,"watts":watts,"capacity_watts":capacity,"sources":towers.len(),
        "pipes":pipes.len(),"longest_path":longest,"setpoint_c":target,"fuel":fuel,"fuel_joules":joules,
        "heat_joules":heat,"tower_capacity":t.tower_capacity,"pipe_capacity":t.pipe_capacity,
        "freezing_c":t.freezing,"fuel_per_s":watts/heat,
        "heat_capacity":towers.len() as f64*t.tower_capacity+pipes.len() as f64*t.pipe_capacity
    });
    Ok((record, seconds))
}

pub(super) fn verify(
    site: &str,
    expected: &Value,
    h: &Value,
    warmup: u64,
    seconds: u64,
) -> Result<()> {
    if expected.is_null() {
        return Ok(());
    }
    let fields = expected.as_object().ok_or("供热配置错误")?;
    for (key, value) in fields {
        if h[key] != *value && !(value.is_number() && near(num(&h[key])?, num(value)?)) {
            return Err(format!("供热实测与蓝图参数不一致 · {key}"));
        }
    }
    if expected["self_fueled"] == true {
        super::supply::verify(h)?;
    }
    let freezing = num(&expected["freezing_c"])?;
    let min = num(&h["minimum_c"])?;
    let max = num(&h["maximum_c"])?;
    let fuel = num(&h["fuel_used"])?;
    let net = num(&h["net_watts"])? * seconds as f64 + num(&h["stored_delta_j"])?;
    if h["planet"] != site
        || num(&h["freezable"])? < num(&expected["consumers"])?
        || num(&h["initial_c"])? >= freezing
        || min < freezing
        || min > max
        || max > data().thermal.maximum
        || (num(&h["prototype_watts"])? - num(&expected["watts"])?).abs() > 1.
        || h["checked_ticks"] != seconds * 60
        || h["frozen_ticks"] != 0
        || h["fueled_sources"] != expected["sources"]
        || !h["ready_tick"]
            .as_u64()
            .is_some_and(|tick| tick > 0 && tick <= warmup * 60)
        || fuel < 0.
        || num(&h["startup_fuel"])? <= 0.
        || num(&h["feeder_fuel"])? < 0.
        || (net - fuel * num(&expected["heat_joules"])?).abs() > 1.
    {
        return Err(format!("供热、冻结或能量平衡校验失败 · {site}"));
    }
    Ok(())
}
