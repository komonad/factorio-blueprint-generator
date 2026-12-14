//! A pump connects two pressure domains. A tank signal identifies the
//! transferred fluid but does not imply equal levels on both sides.
use super::{integer, num, rows, text, Result};
use crate::{board::*, catalog::data, geometry::fluid_sockets, heat::regulator::sockets};
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub(super) fn bind(b: &Board, labels: &mut BTreeMap<P, String>) -> Result<Vec<Value>> {
    let mut result = Vec::new();
    for pump in b.entities.iter().filter(|e| e.name == "pump") {
        let p = pump.pos;
        let d = pump.d;
        let control = &pump.attrs["control_behavior"];
        let rule = &control["circuit_condition"];
        let material = text(&rule["first_signal"]["name"])?;
        let threshold = integer(&rule["constant"])?;
        if !data().is_fluid(material)
            || rule["first_signal"]["type"] != "fluid"
            || control["circuit_enabled"] != true
            || !(1..25000).contains(&threshold)
        {
            return Err(format!("泵的液位信号或阈值错误 {p:?}"));
        }
        let overflow = match text(&rule["comparator"])? {
            ">" => true,
            "<" => false,
            _ => return Err(format!("泵的液位比较条件错误 {p:?}")),
        };
        let back = if matches!(d, N | W) { p } else { p.step(d, -1) };
        let front = back.step(d, 1);
        let (near, outer, flow) = if overflow {
            (back, front, d)
        } else {
            (front, back, (d + 2) % 4)
        };
        let t = b
            .get(near.step(flow, -1))
            .filter(|e| e.name == "storage-tank" && sockets(e.pos, e.d).contains(&near))
            .ok_or_else(|| format!("储罐与泵未对接 {p:?}"))?;
        let a = integer(&pump.attrs["entity_number"])? as usize;
        let z = integer(&t.attrs["entity_number"])? as usize;
        let mut wires = b
            .wires
            .iter()
            .filter(|w| w[0] == a || w[2] == a || w[0] == z || w[2] == z);
        if !wires
            .next()
            .is_some_and(|w| *w == [a, 1, z, 1] || *w == [z, 1, a, 1])
            || wires.next().is_some()
        {
            return Err(format!("泵与液位计缺少独立回路 {p:?}"));
        }
        let mut contact = |q: P, d: u8, into_machine: Option<bool>| -> Result<bool> {
            let Some(e) = b.get(q) else { return Ok(false) };
            let face = (d + 2) % 4;
            if matches!(e.name.as_str(), FLUID | "pipe")
                || (e.name == "pipe-to-ground" && e.d == face)
            {
                if labels
                    .insert(q, material.into())
                    .is_some_and(|prev| prev != material)
                {
                    return Err(format!("储罐或泵的接管流体冲突 {q:?}"));
                }
                return Ok(true);
            }
            if !data().machines.contains_key(&e.name) || e.recipe.is_empty() {
                return Ok(false);
            }
            for s in fluid_sockets(&e.name, &e.recipe, e.d)? {
                if e.pos + P(s.dx, s.dy) == q.step(face, 1) && s.direction == face {
                    if s.fluid != material
                        || into_machine.is_some_and(|incoming| s.inlet != incoming)
                    {
                        return Err(format!("泵与机器的流向或流体不符 {p:?}"));
                    }
                    return Ok(true);
                }
            }
            Ok(false)
        };
        if !contact(outer.step(flow, 1), flow, Some(overflow))? {
            return Err(format!("泵没有接到对应管道或机器 {p:?}"));
        }
        let mut contacts = 0;
        for q in sockets(t.pos, t.d) {
            let dir = match q - t.pos {
                P(2, _) => E,
                P(-2, _) => W,
                P(_, 2) => S,
                _ => N,
            };
            if q != near && contact(q, dir, None)? {
                contacts += 1;
            }
        }
        if contacts == 0 {
            return Err(format!("储罐没有接入主管道 {:?}", t.pos));
        }
        result.push(
            json!({"pump":pump.center(),"tank":t.center(),"direction":d*4,
            "fluid":material,"threshold":threshold,"mode":if overflow{"overflow"}else{"top-up"}}),
        );
    }
    Ok(result)
}

pub(super) fn verify(spec: &Value, measured: &Value, seconds: u64) -> Result<()> {
    let expected = rows(&spec["liquid_controls"])?;
    let records = rows(&measured["liquid_controls"])?;
    if records.len() != expected.len() {
        return Err("液位泵采样数量错误".into());
    }
    for (rule, r) in expected.iter().zip(records) {
        let low = num(&r["minimum"])?;
        let high = num(&r["maximum"])?;
        let quantity = num(&r["pumped"])?;
        let working = integer(&r["active_ticks"])?;
        let ticks = seconds * 60;
        if !super::equivalent(&r["rule"], rule)
            || r["ticks"] != ticks
            || working > ticks
            || low < 0.
            || low > high
            || high > 25000.01
            || quantity < 0.
            || quantity > 20. * working as f64 + 1e-3
            || (quantity > 0.) != (working > 0)
        {
            return Err(format!("液位、泵送量或采样时长与设备不符 {}", rule["pump"]));
        }
    }
    Ok(())
}
