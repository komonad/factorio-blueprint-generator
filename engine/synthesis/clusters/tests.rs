use super::*;
use crate::plan::{for_layout, Job};
use std::collections::BTreeMap;

fn star(plan: &Plan, item: &str, qty: f64, trial: usize) -> Option<Block> {
    star_variant(plan, item, qty, trial, 0, star_plan(trial))
}

fn star_plan(trial: usize) -> StarLayout {
    StarLayout {
        pitch: None,
        paired_pickups: trial % 2 == 1,
        open: false,
        rim: 2,
    }
}

#[test]
fn adjacent_casts_can_share_one_upper_smelter_feed() {
    let p = plan();
    let build = |paired_pickups| {
        star_variant(
            &p,
            "electric-furnace",
            20.,
            0,
            0,
            StarLayout {
                pitch: Some(9),
                paired_pickups,
                rim: 2,
                open: true,
            },
        )
        .unwrap()
    };
    let split = build(false);
    let paired = build(true);
    let upper = |b: &Block| {
        b.cell
            .inputs
            .iter()
            .filter(|f| f.name == "stone" && f.pin.p.1 < 0)
            .map(|f| (f.pin.p, f.rate))
            .collect::<Vec<_>>()
    };
    let a = upper(&split);
    let b = upper(&paired);
    assert_eq!((a.len(), b.len()), (2, 1));
    assert_eq!(a[0].0, b[0].0);
    assert!((a[0].1 + a[1].1 - b[0].1).abs() < EPS);
    assert!(b[0].1 <= 120.);
    let board = &paired.cell.board;
    assert!(board
        .tunnels
        .iter()
        .any(|t| t.a == a[0].0 && t.b == a[1].0 && t.d == E));
    assert!(board.reserved.contains(&a[1].0.step(E, 1)));
    assert!(board.entities.iter().all(|e| e.name != BEACON));
    assert_eq!(split.cell.services.len(), paired.cell.services.len());
}

fn fan_plan(trial: usize) -> FanLayout {
    FanLayout {
        pitch: 12 + (trial % 3) as i32,
        recessed: true,
        serial: true,
        split: true,
    }
}

fn fan(plan: &Plan, item: &str, qty: f64, trial: usize, allow_spur: bool) -> Option<Block> {
    fan_variant(plan, item, qty, trial, allow_spur, 0, fan_plan(trial))
}

fn plan() -> Plan {
    for_layout(&Job::parse(include_str!("../../../examples/science.json")).unwrap()).unwrap()
}

// A compact trial seeks coverage inside one shared beacon row per edge.
// Other trials admit any site in range. The assembled factory makes its
// own assignment after neighboring cells and routed lines occupy the board.
fn fits_beacons(plan: &Plan, block: &Block, trial: usize) -> bool {
    let c = &block.cell;
    let pad = match trial % 4 {
        1 => P(1, 3),
        2 => P(4, 3),
        _ => P(7, 6),
    };
    let offset = pad - c.origin;
    let mut b = Board::default();
    if b.append(&c.board, offset).is_err() {
        return false;
    }
    for f in &c.inputs {
        b.reserved.insert(f.pin.shift(offset).before());
    }
    for f in &c.outputs {
        b.reserved.insert(f.pin.shift(offset).next());
    }
    crate::towers::assign(
        &mut b,
        c.size + pad + pad,
        &[],
        plan,
        std::slice::from_ref(c),
        &[offset],
        trial,
    )
    .is_ok()
}

fn check(block: &Block, p: &Plan) {
    let c = &block.cell;
    let mut net = BTreeMap::<&str, f64>::new();
    for s in &c.services {
        let op = &p.processes[s.step];
        assert!(!s.centers.is_empty() && s.required > 0.);
        for &point in &s.centers {
            assert_eq!(c.board.get(point).unwrap().recipe, op.recipe);
        }
        for (k, q) in &op.inputs {
            *net.entry(k).or_default() -= q * s.required;
        }
        for (k, q) in &op.outputs {
            *net.entry(k).or_default() += q * s.required;
        }
    }
    for f in &c.inputs {
        *net.entry(&f.name).or_default() += f.rate;
    }
    for f in &c.outputs {
        *net.entry(&f.name).or_default() -= f.rate;
    }
    for (k, q) in net {
        if !data().is_fluid(k) {
            assert!(q.abs() < EPS, "{k} {q}");
        }
    }
    for e in &c.board.entities {
        if e.name.ends_with("inserter") {
            for d in [e.d, (e.d + 2) % 4] {
                let neighbor = c
                    .board
                    .get(e.pos.step(d, 1))
                    .unwrap_or_else(|| panic!("unconnected hand {:?} {}", e.pos, d));
                assert!(
                    !neighbor.recipe.is_empty() || neighbor.name.contains("belt"),
                    "invalid {} at {:?}",
                    neighbor.name,
                    e.pos
                );
            }
        }
    }
    for t in &c.board.tunnels {
        assert!(t.a.distance(t.b) <= if t.layer == 7 { 9 } else { 11 });
    }
}

#[test]
fn smelters_supply_both_consumers_from_one_or_two_materials() {
    let p = plan();
    for (item, qty) in [("electric-furnace", 20.), ("stone-wall", 60.)] {
        for trial in 0..4 {
            let b = star(&p, item, qty, trial).unwrap_or_else(|| panic!("{item} {trial}"));
            let n = b.details["groups"].as_u64().unwrap() as usize;
            if trial == 0 {
                assert_eq!(n, 2)
            }
            assert!((2..=3).contains(&n));
            assert_eq!(b.cell.count, 5 * n);
            assert!(fits_beacons(&p, &b, trial));
            check(&b, &p);
        }
    }
}

#[test]
fn one_intermediate_feeds_two_opposed_outlets() {
    let p =
        for_layout(&Job::parse(include_str!("../../../examples/science-compact.json")).unwrap())
            .unwrap();
    for trial in 0..2 {
        let b = super::super::island::combine(&p, "processing-unit", &[20., 20.], trial).unwrap();
        assert_eq!(b.cell.count, 5);
        assert_eq!(b.cell.outputs.len(), 2);
        assert_eq!(
            b.cell
                .board
                .entities
                .iter()
                .filter(|e| e.name.ends_with("inserter"))
                .count(),
            12
        );
        check(&b, &p);
    }
}

#[test]
fn high_volume_intermediate_uses_serial_pickups_and_two_woven_tiers() {
    let p = plan();
    for trial in 0..3 {
        let b = fan(&p, "production-science-pack", 240., trial, true).unwrap();
        assert_eq!(b.details["groups"], 4);
        assert_eq!(b.cell.count, 32);
        assert_eq!(b.cell.inputs.len(), 8);
        assert_eq!(b.cell.outputs.len(), 1);
        assert_eq!(b.full.len(), 4);
        assert!(b.cell.board.tunnels.iter().any(|t| t.layer == 7));
        check(&b, &p);
    }
}

#[test]
fn local_coverage_preserves_the_header_and_mixed_inputs() {
    let p = plan();
    let b = fan(&p, "production-science-pack", 240., 0, true).unwrap();
    let c = &b.cell;
    let board = &c.board;
    let (&head, rest) = board.pipes["molten-iron"].split_first().unwrap();
    assert!(!rest.is_empty());
    assert_eq!(board.terminals["molten-iron"], [head]);
    assert!(board.get(head.step(W, 1)).is_none());
    assert!(c.inputs.iter().all(|f| board.get(f.pin.before()).is_none()));
    let mut mixed = BTreeMap::<P, Vec<u8>>::new();
    for (i, f) in c.inputs.iter().enumerate() {
        if b.full.contains(&i) {
            let mouth = board.get(f.pin.p).unwrap();
            assert_eq!(mouth.attrs["type"], "input");
            assert_eq!(mouth.d, f.pin.d);
        } else {
            mixed.entry(f.pin.p).or_default().push(f.pin.d);
        }
    }
    assert_eq!(mixed.len(), 2);
    for sides in mixed.values() {
        assert_eq!(sides.len(), 2);
        assert_eq!((sides[0] + 2) % 4, sides[1]);
    }
    crate::towers::capacity(board, &p, std::slice::from_ref(c), &[P(0, 0)]).unwrap();
    let star = star(&p, "electric-furnace", 20., 0).unwrap();
    let board = &star.cell.board;
    assert_eq!(board.terminals["molten-iron"].len(), 2);
    assert_eq!(board.terminals["molten-iron"], board.pipes["molten-iron"]);
}

#[test]
fn beacon_variants_preserve_cell_envelope_and_material_ports() {
    let p = plan();
    let ports = |flows: &[crate::board::Flow]| {
        flows
            .iter()
            .map(|f| (f.name.clone(), f.rate, f.pin.p, f.pin.d))
            .collect::<Vec<_>>()
    };
    for shared in [true, false] {
        let build = |variant| {
            if shared {
                star_variant(&p, "electric-furnace", 20., 0, variant, star_plan(0))
            } else {
                fan_variant(
                    &p,
                    "production-science-pack",
                    240.,
                    0,
                    true,
                    variant,
                    fan_plan(0),
                )
            }
            .unwrap()
        };
        let base = build(0);
        let a = &base.cell;
        let mut placements = std::collections::BTreeSet::new();
        for variant in 0..=8 {
            let next = build(variant);
            let b = &next.cell;
            assert_eq!((a.origin, a.size), (b.origin, b.size));
            assert_eq!(ports(&a.inputs), ports(&b.inputs));
            assert_eq!(ports(&a.outputs), ports(&b.outputs));
            assert_eq!(a.board.terminals, b.board.terminals);
            assert_eq!(base.full, next.full);
            let entities = |board: &Board| {
                board
                    .entities
                    .iter()
                    .filter(|e| e.name != BEACON)
                    .enumerate()
                    .map(|(i, e)| e.serialized(i))
                    .collect::<Vec<_>>()
            };
            assert_eq!(entities(&a.board), entities(&b.board));
            let sites = b
                .board
                .entities
                .iter()
                .filter(|e| e.name == BEACON)
                .map(|e| e.pos)
                .collect::<std::collections::BTreeSet<_>>();
            placements.insert(sites);
            if shared {
                assert!(fits_beacons(&p, &next, 0), "variant {variant}");
            } else {
                for s in &b.services {
                    let actual = s
                        .centers
                        .iter()
                        .map(|&pos| {
                            let width = b.board.get(pos).unwrap().size.0;
                            p.processes[s.step]
                                .capacity(crate::towers::coverage_at(&b.board, pos, width))
                        })
                        .sum::<f64>();
                    assert!(
                        actual + EPS >= s.required,
                        "variant {variant} {actual} < {}",
                        s.required
                    );
                }
            }
        }
        assert!(placements.len() > 1);
    }
}

#[test]
fn topology_and_throughput_gate_direct_groups() {
    let p = plan();
    assert!(fan(&p, "production-science-pack", 241., 0, true).is_none());
    assert!(fan(&p, "logistic-science-pack", 120., 0, true).is_none());
    assert!(star(&p, "electric-furnace", 80., 0).is_none());
    assert!(super::super::island::combine(&p, "processing-unit", &[20.], 0).is_none());
    assert!(super::super::island::combine(&p, "electronic-circuit", &[20., 20.], 0).is_none());
}
#[test]
fn opposed_and_axial_branches_share_one_source() {
    let p = plan();
    for (k, rates) in [
        ("sulfur", vec![30., 30., 13.57]),
        ("plastic-bar", vec![72.72, 68.9, 68.9, 65.45, 65.45]),
        ("iron-plate", vec![75., 75., 75.]),
        ("copper-cable", vec![65.45; 4]),
        ("electronic-circuit", vec![66.67, 66.67, 60., 60.]),
        ("iron-gear-wheel", vec![60., 60., 30., 30.]),
        ("copper-plate", vec![20., 30.]),
    ] {
        let b = super::super::sharing::combine(&p, k, &rates, 0)
            .unwrap_or_else(|| panic!("{k} {rates:?}"));
        check(&b, &p);
        assert_eq!(b.cell.outputs.len(), rates.len());
        assert!(b
            .cell
            .outputs
            .iter()
            .zip(&rates)
            .all(|(f, q)| f.name == k && f.rate == *q));
    }
}
fn cast_row(p: &Plan, n: i32) -> Block {
    let item = "iron-plate";
    let step = provider(p, item).unwrap();
    let mut b = Block::new("row", step);
    for i in 0..n {
        unit(&mut b, p, step, P(i * 7, 0), E, needs(p, step, item, 60.)).unwrap();
        arm(&mut b.cell.board, P(i * 7, 3), S, STACK, &[item]).unwrap();
    }
    pool(&mut b, n as usize).unwrap();
    let end = (n - 1) * 7;
    for x in 0..=end {
        belt(&mut b.cell.board, P(x, 4), E, item).unwrap();
    }
    b.outlet(item, 60. * n as f64, Pin::new(P(end, 4), E));
    b.finish().unwrap()
}

#[test]
fn independent_cuts_preserve_service_and_can_use_a_second_arm() {
    let p = plan();
    for n in [1, 2] {
        let row = cast_row(&p, n);
        let qty = n as f64 * 30.;
        let b = super::super::branches::distribute(&p, &row, &[qty, qty], 2).unwrap();
        assert_eq!(b.cell.outputs.len(), 2);
        assert_eq!(b.cell.outputs[0].pin.d, W);
        assert_eq!(b.cell.outputs[1].pin.d, E);
        assert_eq!(b.details["extra_hand"], n == 1);
        assert_eq!(b.cell.services.len(), n as usize);
        assert!((b.cell.required - row.cell.required).abs() < EPS);
        assert_eq!(row.cell.outputs.len(), 1);
        check(&b, &p);
    }
}

#[test]
fn two_consumers_can_share_one_molten_feed() {
    let p = plan();
    for (item, rates) in [
        ("advanced-circuit", vec![60.]),
        ("advanced-circuit", vec![80., 80.]),
        ("grenade", vec![20., 20.]),
        ("piercing-rounds-magazine", vec![80.]),
    ] {
        let b = super::super::flank::combine(&p, item, &rates, 0).unwrap();
        check(&b, &p);
        assert_eq!(b.cell.outputs.len(), rates.len());
    }
}

#[test]
fn mixed_ingredient_rows_preserve_both_tiers_across_neighboring_stations() {
    let p = plan();
    for (item, beacons, count) in [
        ("utility-science-pack", 6, 5),
        ("utility-science-pack", 8, 4),
        ("chemical-science-pack", 6, 8),
        ("chemical-science-pack", 8, 7),
    ] {
        for trial in 0..2 {
            let b =
                super::super::inline::build(&p, item, 120., trial % 2 == 1, true, beacons, 104.)
                    .unwrap();
            assert_eq!(b.details["bridge"], count);
            assert_eq!(b.cell.count, 3 * count);
            assert_eq!(b.cell.services.len(), 2 * count);
            assert_eq!(b.cell.outputs[0].rate, 120.);
            check(&b, &p);
        }
    }
}
#[test]
fn only_terminal_hands_on_saturated_runs_receive_spurs() {
    let p = plan();
    for trial in 0..3 {
        for (allow, full) in [(true, true), (false, true), (true, false)] {
            let q = if full { 120. } else { 116. };
            let buffered = full && allow;
            let row = super::super::inline::build(
                &p,
                "chemical-science-pack",
                q,
                trial % 2 == 1,
                allow,
                6,
                104.,
            )
            .unwrap();
            let pin = row.cell.outputs[0].pin;
            let b = &row.cell.board;
            assert_eq!(pin.p.1, if buffered { 3 } else { 4 });
            assert_eq!(
                b.tunnels
                    .iter()
                    .filter(|t| t.layer == 1 && t.a.1 == 3)
                    .count(),
                usize::from(buffered)
            );
            if buffered {
                assert_eq!(b.get(pin.p.step(S, 1)).unwrap().d, N);
                assert_eq!(b.get(pin.p.step(W, 2)).unwrap().name, STACK);
            }
            let cell = fan(&p, "production-science-pack", 2. * q, trial, allow).unwrap();
            let b = &cell.cell.board;
            let spurs = b
                .entities
                .iter()
                .filter(|e| e.name == STACK && e.d == W && e.pos.1.abs() == 10);
            assert_eq!(spurs.count(), 2 * usize::from(buffered));
            check(&cell, &p);
            check(&row, &p);
        }
    }
}

#[test]
fn switching_retains_the_end_of_a_consumer_feed() {
    let p = plan();
    let step = provider(&p, "inserter").unwrap();
    let mut block = Block::new("row", step);
    let q = 60.;
    block.machine(&p, step, P(1, 2), N, q).unwrap();
    for (item, x, dir) in [("iron-plate", -4, E), ("iron-gear-wheel", 6, W)] {
        let i = provider(&p, item).unwrap();
        block
            .machine(&p, i, P(x, 2), E, needs(&p, i, item, q))
            .unwrap();
        direct(
            &mut block.cell.board,
            &[P(x, 2).step(dir, 3), P(x, 1).step(dir, 3)],
            dir,
            item,
            q,
        )
        .unwrap();
    }
    let b = &mut block.cell.board;
    for x in 0..3 {
        belt(b, P(x, -1), E, "electronic-circuit").unwrap();
    }
    b.reserved.insert(P(3, -1));
    pickup(b, P(1, 0), S, "electronic-circuit", q).unwrap();
    discharge(b, P(1, 4), S, "inserter", q).unwrap();
    belt(b, P(1, 5), E, "inserter").unwrap();
    block.inlet("electronic-circuit", q, Pin::new(P(0, -1), E), false);
    block.outlet("inserter", q, Pin::new(P(1, 5), E));
    let first = block.finish().unwrap();
    let second = super::super::batch::coalesce(&p, &first).unwrap();
    assert!(second.cell.board.reserved.contains(&P(3, -1)));
}

#[test]
fn switch_replaces_only_the_two_adjacent_suppliers() {
    let p = plan();
    let first = super::super::sharing::combine(&p, "transport-belt", &[60., 60.], 0).unwrap();
    let second = super::super::batch::coalesce(&p, &first).unwrap();
    assert_eq!(first.cell.count, 3);
    assert_eq!(second.cell.count, 2);
    assert_eq!(second.cell.services.len(), 3);
    assert_eq!(
        second.cell.services[1].centers,
        second.cell.services[2].centers
    );
    assert_eq!(second.cell.outputs.len(), 2);
    for (a, b) in first.cell.outputs.iter().zip(&second.cell.outputs) {
        assert_eq!((a.pin.p, a.pin.d, a.rate), (b.pin.p, b.pin.d, b.rate));
    }
    assert_eq!(crate::switching::guards(&second.cell.board).len(), 1);
    assert!(super::super::batch::coalesce(&p, &second).is_none());
}
#[test]
fn output_hands_use_measured_full_stack_rates() {
    let p = plan();
    for (q, size) in [(36., 8), (48., 8), (60., 12), (72., 16)] {
        let mut lane = Board::default();
        discharge(&mut lane, P(0, 0), E, "iron-plate", q).unwrap();
        let cap = lane.get(P(0, 0)).unwrap().attrs["override_stack_size"]
            .as_u64()
            .unwrap_or(16);
        assert_eq!(cap, size);
        assert!(extract_capacity(cap as usize) * HAND_USE + EPS >= q);

        let b = super::super::sharing::combine(&p, "iron-plate", &[q, q], 0).unwrap();
        let hands = b
            .cell
            .board
            .entities
            .iter()
            .filter(|e| e.name == STACK)
            .collect::<Vec<_>>();
        assert_eq!(hands.len(), 2);
        for h in hands {
            let cap = h.attrs["override_stack_size"].as_u64().unwrap_or(16);
            assert!(extract_capacity(cap as usize) * HAND_USE + EPS >= q);
        }
    }
}
#[test]
fn alternating_rows_admit_local_beacon_assignments() {
    let p = plan();
    for item in ["utility-science-pack", "chemical-science-pack"] {
        for q in [36., 48., 60., 72., 116., 118., 120.] {
            for trial in 0..2 {
                let b = super::super::inline::build(&p, item, q, trial % 2 == 1, true, 6, 104.)
                    .unwrap();
                assert!(fits_beacons(&p, &b, 0), "{item} {q} {trial}");
            }
        }
    }
}
