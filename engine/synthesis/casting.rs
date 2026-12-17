//! A switch-controlled foundry draws only from the surplus side of the melt header.
//! Neither recipe has its solid ingredients, so the foundry cannot produce items.
use super::*;
use crate::plan::Job;

const FLUID: &str = "molten-copper";
const PRIMARY: &str = "metallurgic-science-pack";
const ALTERNATE: &str = "casting-low-density-structure";

fn cell(job: &Job) -> Answer<Block> {
    let mut unit = Block::new("overflow", 0);
    let b = &mut unit.cell.board;
    let machine = b.add(
        "foundry",
        P(0, 0),
        N,
        json!({"control_behavior":{"set_recipe":true}}),
    )?;
    b.entities[machine].recipe = PRIMARY.into();
    let filters=[PRIMARY,ALTERNATE].into_iter().enumerate().map(|(i,name)|
        json!({"index":i+1,"type":"recipe","name":name,"quality":"normal","comparator":"=","count":1})).collect::<Vec<_>>();
    let signals = b.add(
        "constant-combinator",
        P(-3, -1),
        N,
        json!({"control_behavior":{
            "sections":{"sections":[{"index":1,"filters":filters}]}
        }}),
    )?;
    let selector = b.add(
        "selector-combinator",
        P(-3, 1),
        N,
        json!({"control_behavior":{
            "operation":"random","random_update_interval":1
        }}),
    )?;
    b.wire(signals, selector, 1);
    b.wires.push([selector + 1, 3, machine + 1, 1]);
    for x in -1..=1 {
        let q = P(x, 5);
        b.pipe(q, FLUID)?;
        if x == 0 {
            continue;
        }
        let pump=b.add("pump",P(x,4),N,json!({"quality":job.quality.machines,"control_behavior":{
            "circuit_enabled":true,"circuit_condition":{"first_signal":{"type":"fluid","name":FLUID},
            "constant":job.overflow_threshold(),"comparator":">"}
        }}))?;
        b.tag(P(x, 4), FLUID);
        let pipe = b.occ[&q];
        b.wire(pipe, pump, 1);
        b.openings.insert(P(x, 3), FLUID.to_owned());
    }
    b.faces.push((P(0, 5), S, FLUID.to_owned()));
    unit.finish()
}

pub(super) fn sinks(job: &Job, plan: &Plan) -> Answer<Vec<Block>> {
    let rate = plan.fluid_void_s[FLUID];
    // Two normal pumps deliver about 1,800/s under full supply. Leave room
    // for selector variance and for less than full header pressure.
    let capacity = if job.overflow_threshold() > 80 {
        1000.
    } else {
        1450.
    } * job.quality.machines.multiplier(data());
    let n = (rate / capacity).ceil() as usize;
    if n > 1024 {
        return Err("熔融铜溢流规模超出单张布局上限".into());
    }
    Ok(vec![cell(job)?; n])
}
