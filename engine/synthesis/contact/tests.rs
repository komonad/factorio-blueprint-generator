use super::*;
use crate::plan::{for_layout, Job};
use std::collections::BTreeMap;

#[test]
fn spans_fit_both_directions_and_expose_contacts() {
    let reach = data().belts["turbo"].reach;
    for (start, stop, d) in [(0, 3 * reach, E), (3 * reach, 0, W)] {
        let mut b = Board::default();
        let contacts = BTreeSet::from([start, reach + 1, 2 * reach + 1, stop]);
        for x in [reach / 2, reach + 3] {
            b.pipe(P(x, 0), "water").unwrap();
        }
        bus(
            &mut b,
            0,
            start,
            stop,
            &contacts,
            &[("iron-plate", 40.)],
            false,
        )
        .unwrap();
        assert!(b.tunnels.len() >= 2);
        for &x in &contacts {
            assert!(b.get(P(x, 0)).unwrap().name.ends_with("belt"))
        }
        for t in &b.tunnels {
            assert_eq!(t.d, d);
            assert!(t.a.distance(t.b) <= reach);
            assert_eq!(t.a.step(d, t.a.distance(t.b)), t.b);
            assert!(t.inside().all(|p| !contacts.contains(&p.0)));
        }
    }
}

fn check(block: &Block, plan: &Plan) {
    let c = &block.cell;
    let mut net = Rates::new();
    let mut inbound = BTreeMap::<P, BTreeSet<String>>::new();
    for arm in c
        .board
        .entities
        .iter()
        .filter(|e| e.name.ends_with("inserter"))
    {
        let a = c.board.get(arm.pos.step(arm.d, 1)).unwrap();
        let z = c.board.get(arm.pos.step(arm.d, -1)).unwrap();
        if !a.recipe.is_empty() && !z.recipe.is_empty() {
            let src = plan
                .processes
                .iter()
                .find(|p| p.recipe == a.recipe)
                .unwrap();
            let dst = plan
                .processes
                .iter()
                .find(|p| p.recipe == z.recipe)
                .unwrap();
            let k = src
                .outputs
                .keys()
                .find(|k| dst.inputs.contains_key(*k))
                .unwrap();
            assert!(arm.cargo.contains(k));
            inbound.entry(z.pos).or_default().insert(k.clone());
        }
    }
    for s in &c.services {
        let op = &plan.processes[s.step];
        assert_eq!(s.centers.len(), 1);
        if s.step == c.step {
            assert_eq!(inbound[&s.centers[0]].len(), 2)
        }
        for (k, q) in &op.inputs {
            if data().is_fluid(k) {
                let point = s.centers[0];
                let d = c.board.get(point).unwrap().d;
                let sockets = fluid_sockets(&op.machine, &op.recipe, d).unwrap();
                assert!(sockets.iter().any(|v| v.fluid == *k
                    && v.inlet
                    && c.board.terminals[k].contains(&(point + P(v.dx, v.dy)))));
            } else {
                *net.entry(k.clone()).or_default() -= q * s.required;
            }
        }
        for (k, q) in &op.outputs {
            *net.entry(k.clone()).or_default() += q * s.required;
        }
    }
    for f in &c.inputs {
        *net.entry(f.name.clone()).or_default() += f.rate;
    }
    for f in &c.outputs {
        *net.entry(f.name.clone()).or_default() -= f.rate;
    }
    assert!(net.values().all(|q| q.abs() < EPS), "{net:?}");
    assert!(coverage(block, plan).is_some());
}

#[test]
fn opposite_suppliers_share_capacity_and_preserve_a_discharge_tail() {
    let job = Job::parse(include_str!("../../../examples/planet-vulcanus.json")).unwrap();
    let plan = for_layout(&job).unwrap();
    let mut counts = Vec::new();
    for trial in [1, 3] {
        let mut graph = lower(&job, &plan, trial).unwrap();
        let rows = graph
            .blocks
            .iter()
            .filter(|b| b.details["share"].is_boolean())
            .collect::<Vec<_>>();
        assert!(!rows.is_empty());
        counts.push(rows.iter().map(|b| b.cell.count).sum::<usize>());
        for block in rows {
            assert_eq!(block.details["share"], trial == 3);
            check(block, &plan);
        }
        crate::discharge::stage(&mut graph, &job, &plan).unwrap();
        graph.audit(&plan).unwrap();
        for block in graph
            .blocks
            .iter()
            .filter(|b| b.details["share"].is_boolean())
        {
            assert!(block.details["buffer"].is_array());
            assert!(block
                .cell
                .board
                .tunnels
                .iter()
                .all(|t| t.a.distance(t.b) <= data().belts["turbo"].reach));
        }
    }
    assert!(counts[1] < counts[0]);
}

#[test]
fn disabled_pairing_keeps_two_independent_suppliers() {
    let mut job = Job::parse(include_str!("../../../examples/planet-vulcanus.json")).unwrap();
    let plan = for_layout(&job).unwrap();
    job.design.insert("pair".into(), json!(false));
    let g = lower(&job, &plan, 3).unwrap();
    assert!(g.blocks.iter().any(|b| b.details["share"] == false));
    assert!(!g.blocks.iter().any(|b| b.details["share"] == true));
    job.design.insert("direct".into(), json!(false));
    let g = lower(&job, &plan, 3).unwrap();
    assert!(g.blocks.iter().all(|b| b.details["share"].is_null()));
}
