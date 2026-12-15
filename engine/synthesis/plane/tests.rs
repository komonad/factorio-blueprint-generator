use super::*;
use crate::plan::{for_layout, Job};
use std::collections::BTreeMap;

fn check(b: &Block, plan: &Plan, q: f64) {
    let c = &b.cell;
    let board = &c.board;
    let [output] = c.outputs.as_slice() else {
        panic!()
    };
    assert!((output.rate - q).abs() < EPS);
    assert!(board.get(output.pin.next()).is_none());
    let mut balance = BTreeMap::<&str, f64>::new();
    let mut connections = BTreeSet::new();
    for f in &c.inputs {
        assert!(board.get(f.pin.before()).is_none());
        assert!(!board.reserved.contains(&f.pin.before()));
        *balance.entry(&f.name).or_default() += f.rate;
    }
    *balance.entry(&output.name).or_default() -= output.rate;
    for s in &c.services {
        let op = &plan.processes[s.step];
        for (k, &v) in &op.inputs {
            if data().is_fluid(k) {
                let center = s.centers[0];
                let entity = board.get(center).unwrap();
                assert!(
                    crate::geometry::fluid_sockets(&op.machine, &op.recipe, entity.d)
                        .unwrap()
                        .iter()
                        .any(|sock| sock.fluid == *k
                            && board.pipes[k].contains(&(center + P(sock.dx, sock.dy))))
                );
            } else {
                *balance.entry(k).or_default() -= v * s.required;
            }
        }
        for (k, &v) in &op.outputs {
            *balance.entry(k).or_default() += v * s.required;
        }
    }
    for arm in board
        .entities
        .iter()
        .filter(|e| e.name.ends_with("inserter"))
    {
        let reach = if arm.name == LONG { 2 } else { 1 };
        let src = board.get(arm.pos.step(arm.d, reach)).unwrap();
        let dst = board.get(arm.pos.step(arm.d, -reach)).unwrap();
        if !src.recipe.is_empty() && !dst.recipe.is_empty() {
            let gives = plan
                .processes
                .iter()
                .find(|r| r.recipe == src.recipe)
                .unwrap();
            let takes = plan
                .processes
                .iter()
                .find(|r| r.recipe == dst.recipe)
                .unwrap();
            assert!(arm
                .cargo
                .iter()
                .any(|k| gives.outputs.contains_key(k) && takes.inputs.contains_key(k)));
            connections.insert((src.pos, dst.pos));
        }
    }
    assert!(connections
        .iter()
        .any(|(_, next)| connections.iter().any(|(prev, _)| prev == next)));
    assert!(balance.values().all(|v| v.abs() < EPS));
}

#[test]
fn each_sweep_revisits_all_producers_with_a_wider_search() {
    let job = Job::parse(include_str!("../../../examples/science-normal.json")).unwrap();
    let plan = for_layout(&job).unwrap();
    assert!(probe(&plan, 0).is_none());
    assert!(probe(&plan, 1).is_none());
    let mut policy = Policy::new(&job, 4).unwrap();
    let first = probe(&plan, 4).unwrap();
    let mut steps = BTreeSet::from([first.step]);
    let mut probes = (2..=plan.processes.len() + 1).map(|i| probe(&plan, 4 * i).unwrap());
    let second = probes.find(|p| !steps.insert(p.step)).unwrap();
    assert!(steps.len() > 1);
    assert_eq!(first.step, second.step);
    assert!(second.depth > first.depth && second.budget > first.budget);
    assert!(first.applies(&policy, first.step));
    policy.direct = false;
    assert!(!first.applies(&policy, first.step));
}

#[test]
fn local_graph_conserves_inputs_and_stitches_multiple_terminal_machines() {
    for (cfg, name, q) in [
        (
            include_str!("../../../examples/planet-vulcanus.json"),
            "metallurgic-science-pack",
            120.,
        ),
        (
            include_str!("../../../examples/science-normal.json"),
            "piercing-rounds-magazine",
            8.,
        ),
    ] {
        let job = Job::parse(cfg).unwrap();
        let p = for_layout(&job).unwrap();
        let rule = Policy::new(&job, 0).unwrap();
        let step = provider(&p, name).unwrap();
        job.inserters.scope(|| {
            job.quality.build(job.modules, || {
                let b = search(&p, &rule, step, name, q, 2, 32).unwrap();
                assert_eq!(b.details["depth"], 2);
                assert!(b.details["count"].as_u64().unwrap() >= 2);
                check(&b, &p, q);
                assert!(search(&p, &rule, step, name, q, 2, 0).is_none());
                assert!(search(&p, &rule, step, name, q, 0, 4).is_none());
            })
        });
    }
}

#[test]
fn through_inputs_retain_one_live_network_per_material() {
    let job = Job::parse(include_str!("../../../examples/planet-vulcanus.json")).unwrap();
    let plan = for_layout(&job).unwrap();
    let item = "metallurgic-science-pack";
    let step = provider(&plan, item).unwrap();
    job.inserters.scope(|| {
        job.quality.build(job.modules, || {
            let mut rule = Policy::new(&job, 0).unwrap();
            let block = search(&plan, &rule, step, item, 120., 2, 32).unwrap();
            check(&block, &plan, 120.);
            let cell = &block.cell;
            let ore = cell
                .inputs
                .iter()
                .enumerate()
                .filter(|(_, f)| f.name == "tungsten-ore")
                .collect::<Vec<_>>();
            assert_eq!(ore.len(), 1);
            let (i, flow) = ore[0];
            assert!((flow.rate - 144.).abs() < EPS && block.full.contains(&i));
            let b = &cell.board;
            assert_eq!(b.pipes, b.terminals);
            assert!(b.tunnels.iter().all(|t| t.layer != 3));
            assert!(b
                .pipes
                .values()
                .flatten()
                .all(|&p| b.faces.iter().any(|f| f.0 == p)));
            rule.grouped = false;
            let separate = search(&plan, &rule, step, item, 120., 2, 32).unwrap();
            check(&separate, &plan, 120.);
            assert!(separate.cell.inputs.len() > cell.inputs.len());
        })
    });
}
