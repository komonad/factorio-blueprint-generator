use super::*;
use crate::plan::{for_layout, Job};
use upstream::{Allocation, Edge};

fn check(plan: &Plan, policy: &Policy, alloc: &Allocation, pose: &Pose) {
    assert_eq!(pose.centers.len(), alloc.units.len());
    assert_eq!(pose.transfers.len(), alloc.edges.len());
    assert_eq!(pose.centers[0], P(0, 0));
    let mut board = Board::default();
    for (unit, &center) in alloc.units.iter().zip(&pose.centers) {
        board
            .machine(&plan.processes[unit.step], center, N)
            .unwrap();
    }
    let mut unique = BTreeSet::new();
    for (i, t) in pose.transfers.iter().enumerate() {
        assert_eq!(t.edge, i);
        let e = &alloc.edges[i];
        let item = &alloc.units[e.src].item;
        let size = needed(item, e.rate, policy, t.long).unwrap();
        assert!(size <= t.pads.len());
        let reach = if t.long { 2 } else { 1 };
        for &p in &t.pads {
            assert!(unique.insert(p));
            assert!(board.get(p).is_none());
            let source = board.get(p.step(t.direction, -reach)).unwrap();
            let target = board.get(p.step(t.direction, reach)).unwrap();
            assert_eq!(source.pos, pose.centers[e.src]);
            assert_eq!(target.pos, pose.centers[e.dst]);
        }
        if t.long {
            for &p in t.pads.iter().take(size) {
                board
                    .add(LONG, p, (t.direction + 2) % 4, json!({}))
                    .unwrap();
            }
        } else {
            super::super::super::hands::transfer(
                &mut board,
                &t.pads,
                t.direction,
                item,
                e.rate,
                policy,
                None,
            )
            .unwrap();
        }
    }
}

fn sample() -> (Plan, Policy, Allocation) {
    let job = Job::parse(include_str!("../../../../examples/duo.json")).unwrap();
    let plan = for_layout(&job).unwrap();
    let policy = Policy::new(&job, 0).unwrap();
    let name = "automation-science-pack";
    let step = provider(&plan, name).unwrap();
    let g = upstream::candidates(&plan, &policy, step, name, 1., 1)
        .into_iter()
        .find(|g| g.units.len() == 2)
        .unwrap();
    (plan, policy, g)
}

#[test]
fn contacts_translate_on_every_side_and_respect_rate_and_arm_type() {
    let (plan, policy, mut g) = sample();
    let poses = candidates(&plan, &g, &policy, 24);
    assert_eq!(poses, candidates(&plan, &g, &policy, 24));
    for p in &poses {
        check(&plan, &policy, &g, p);
    }
    for long in [true, false] {
        let dirs = poses
            .iter()
            .map(|p| &p.transfers[0])
            .filter(|t| t.long == long)
            .map(|t| t.direction)
            .collect::<BTreeSet<_>>();
        assert_eq!(dirs, BTreeSet::from([N, E, S, W]));
    }
    let bulk: inserters::Allowed = serde_json::from_str(r#"["bulk-inserter"]"#).unwrap();
    bulk.scope(|| {
        let poses = candidates(&plan, &g, &policy, 24);
        assert!(!poses.is_empty() && poses.iter().all(|p| !p.transfers[0].long));
        g.edges[0].rate = inserters::throughput(BULK, "direct") * policy.hand_use * 1.5;
        for p in candidates(&plan, &g, &policy, 8) {
            check(&plan, &policy, &g, &p);
            assert!(p.transfers[0].pads.len() >= 2);
        }
    });
    g.edges[0].rate = 1e6;
    assert!(candidates(&plan, &g, &policy, 4).is_empty());
}

#[test]
fn independent_components_fit_the_same_plane() {
    let (plan, policy, pair) = sample();
    let g = Allocation {
        units: vec![
            pair.units[0].clone(),
            pair.units[0].clone(),
            pair.units[1].clone(),
            pair.units[1].clone(),
        ],
        edges: vec![
            Edge {
                src: 2,
                dst: 0,
                rate: 1.,
            },
            Edge {
                src: 3,
                dst: 1,
                rate: 1.,
            },
        ],
        outputs: 2,
    };
    let poses = candidates(&plan, &g, &policy, 16);
    assert!(poses
        .iter()
        .any(|p| p.centers.iter().any(|q| q.0 != 0) && p.centers.iter().any(|q| q.1 != 0)));
    for p in &poses {
        check(&plan, &policy, &g, p);
    }
}

#[test]
fn two_edges_cannot_claim_the_same_pivot() {
    let mut g = Graph {
        machines: vec![],
        links: vec![],
        adjacent: vec![],
        outputs: 2,
    };
    for (src, dst) in [(2, 0), (3, 1)] {
        g.links.push(Link {
            src,
            dst,
            short: Some(1),
            long: Some(1),
        });
    }
    let mut boxes = [P(2, 0), P(0, 2), P(-2, 0), P(0, -2)].map(|p| Body::new(p, 1));
    assert!(g.assign(&boxes).is_none());
    boxes[1] = Body::new(P(-1, 2), 2);
    boxes[3] = Body::new(P(-1, -3), 2);
    let (pose, active) = g.assign(&boxes).unwrap();
    assert_eq!(active.len(), 2);
    assert_eq!(pose.transfers[0].pads, [P(0, 0)]);
    assert_eq!(pose.transfers[1].pads, [P(-1, 0)]);
}

#[test]
fn two_levels_and_shared_supply_in_both_quality_profiles() {
    for (config, name, quantity) in [
        (
            include_str!("../../../../examples/planet-vulcanus.json"),
            "metallurgic-science-pack",
            120.,
        ),
        (
            include_str!("../../../../examples/science-normal.json"),
            "piercing-rounds-magazine",
            60. / 7.,
        ),
    ] {
        let job = Job::parse(config).unwrap();
        let plan = for_layout(&job).unwrap();
        let policy = Policy::new(&job, 0).unwrap();
        let step = provider(&plan, name).unwrap();
        job.inserters.scope(|| {
            job.quality.build(job.modules, || {
                let graphs = upstream::candidates(&plan, &policy, step, name, quantity, 2);
                let mut bent = false;
                for graph in graphs.iter().filter(|a| {
                    a.edges.iter().any(|e| e.dst >= a.outputs)
                        && (0..a.units.len())
                            .any(|i| a.edges.iter().filter(|e| e.src == i).count() > 1)
                }) {
                    let poses = candidates(&plan, graph, &policy, 12);
                    assert!(poses.len() <= 12);
                    for p in &poses {
                        check(&plan, &policy, graph, p);
                        let axis = p.transfers[0].direction % 2;
                        bent |= p.transfers.iter().any(|t| t.direction % 2 != axis);
                    }
                }
                assert!(bent, "{name}");
            })
        });
    }
}
