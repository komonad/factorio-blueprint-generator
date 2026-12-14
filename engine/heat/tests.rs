use super::*;
use crate::board::{E, N, P};
use crate::catalog::data;

#[test]
fn heat_cut_preserves_inserter_targets_and_one_based_wires() {
    let mut b = Board::default();
    for x in 0..8 {
        b.belt(P(x, 3), E).unwrap();
        b.tag(P(x, 3), "iron-plate");
    }
    let a = b.add(BULK, P(3, 4), N, json!({})).unwrap();
    let z = b
        .add("medium-electric-pole", P(3, 2), N, json!({}))
        .unwrap();
    b.wire(a, z, 1);
    let cuts = Crossings::new(&b, &BTreeSet::new());
    assert!(!cuts.allows(P(3, 3)));
    assert!(cuts.allows(P(2, 3)) && cuts.allows(P(4, 3)));
    let conflict = BTreeSet::from([P(2, 3), P(4, 3)]);
    assert_eq!(cuts.conflicts(&conflict).len(), 1);
    let tree = BTreeSet::from([P(1, 3), P(5, 3)]);
    install(&mut b, &tree, &cuts).unwrap();
    assert_eq!(b.tunnels.len(), 2);
    assert_eq!(b.get(P(3, 3)).unwrap().cargo, ["iron-plate"]);
    assert!(b
        .tunnels
        .iter()
        .all(|t| t.inside().any(|p| tree.contains(&p))));
    let [a, _, z, _] = b.wires[0];
    assert_eq!(b.entities[a - 1].name, BULK);
    assert_eq!(b.entities[z - 1].name, "medium-electric-pole");
    for (i, e) in b.entities.iter().enumerate() {
        for p in e.tiles() {
            assert_eq!(b.occ[&p], i);
        }
    }
}

#[test]
fn cuts_respect_each_tier_and_parallel_tunnels() {
    for (name, layer, key) in [(TURBO, 1, "turbo"), (EXPRESS, 7, "express")] {
        let mut b = Board::default();
        let width = data().belts[key].reach;
        for x in 0..=width + 1 {
            b.add(name, P(x, 3), E, json!({})).unwrap();
        }
        let mut tree = (1..width).map(|x| P(x, 3)).collect::<BTreeSet<_>>();
        let cuts = Crossings::new(&b, &BTreeSet::new());
        assert!(cuts.conflicts(&tree).is_empty());
        tree.insert(P(width, 3));
        assert_eq!(cuts.conflicts(&tree).len(), 1);
        tree.remove(&P(width, 3));
        install(&mut b, &tree, &cuts).unwrap();
        assert_eq!(b.tunnels[0].layer, layer);
        assert_eq!(b.tunnels[0].b, P(width, 3));
        let mut b = Board::default();
        b.underground(P(0, 0), P(5, 0), E, layer).unwrap();
        for x in 1..5 {
            b.add(name, P(x, 0), E, json!({})).unwrap();
        }
        assert!(!Crossings::new(&b, &BTreeSet::new()).allows(P(2, 0)));
    }
}

#[test]
fn terminal_and_merge_sites_remain_exposed() {
    let mut b = Board::default();
    for x in 1..=8 {
        b.belt(P(x, 3), E).unwrap();
    }
    b.belt(P(3, 4), N).unwrap();
    b.port(P(9, 3), "iron-plate", true).unwrap();
    let cuts = Crossings::new(&b, &BTreeSet::new());
    assert!(!cuts.allows(P(3, 3)) && !cuts.allows(P(8, 3)));
    assert!(cuts.allows(P(5, 3)));
}

#[test]
fn a_visible_hole_can_still_be_unreachable() {
    let mut b = Board::default();
    for p in rect(P(0, 0), P(5, 5)) {
        if p != P(2, 2) {
            b.add(BULK, p, N, json!({})).unwrap();
        }
    }
    assert!(!prepare(&mut b, 0));
}

#[test]
fn paired_towers_keep_ports_contiguous_and_resolve_disconnected_nodes() {
    let mut b = Board::default();
    add_tower(&mut b, P(3, 4), 4, "solid-fuel").unwrap();
    let mut next = paired(&b, P(20, 15), 1).unwrap();
    assert_eq!(
        next.ports.iter().map(|(p, _, _)| *p).collect::<Vec<_>>(),
        [P(0, 5), P(0, 6)]
    );
    next.add(HEAT, P(5, 4), N, json!({})).unwrap();
    assert_eq!(finish(&mut next).unwrap()["sources"], 2);
    next.add(HEAT, P(9, 10), N, json!({})).unwrap();
    assert!(finish(&mut next).is_err());
}

#[test]
fn startup_accounts_for_heat_capacity_distance_and_burners() {
    let quick = compact::startup(5e6, 1, 1..=30);
    let long = compact::startup(5e6, 1, 1..=90);
    assert!(quick < long);
    assert!(compact::startup(5e6, 2, 1..=90) < long);
}
