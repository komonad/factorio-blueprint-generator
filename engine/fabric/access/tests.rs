use super::*;
use serde_json::json;

const SIZE: P = P(16, 14);

fn loopback(b: &mut Board, row: i32, kind: &str, bore: bool) {
    for (p, d) in [
        (P(2, row), E),
        (P(3, row), S),
        (P(3, row + 1), S),
        (P(3, row + 2), E),
        (P(9, row + 2), N),
        (P(9, row + 1), N),
        (P(9, row), E),
        (P(10, row), E),
        (P(11, row), E),
    ] {
        b.add(kind, p, d, json!({})).unwrap();
    }
    if bore {
        let (name, layer, _) = level(kind);
        let (a, z) = (P(4, row + 2), P(8, row + 2));
        b.add(name, a, E, json!({"type":"input"})).unwrap();
        b.add(name, z, E, json!({"type":"output"})).unwrap();
        b.tunnels.push(Tunnel {
            a,
            b: z,
            d: E,
            layer,
        });
        for y in row..=row + 2 {
            b.add("steel-chest", P(6, y), N, json!({})).unwrap();
        }
    } else {
        for x in 4..=8 {
            b.add(kind, P(x, row + 2), E, json!({})).unwrap();
        }
    }
}

#[test]
fn two_lane_materials_keep_fixed_endpoints() {
    let mut b = Board::default();
    loopback(&mut b, 2, TURBO, false);
    for name in ["iron-plate", "copper-plate"] {
        b.tag(P(6, 4), name);
    }
    b.add(STACK, P(2, 1), S, json!({})).unwrap();
    b.add(BULK, P(11, 3), N, json!({})).unwrap();
    assert_eq!(shorten(&mut b, SIZE, &Rates::new()), 4);
    for x in 2..=11 {
        assert_eq!(b.get(P(x, 2)).unwrap().d, E);
    }
    assert_eq!(b.get(P(6, 2)).unwrap().cargo.len(), 2);
    assert_eq!(shorten(&mut b, SIZE, &Rates::new()), 0);
}

#[test]
fn a_real_obstruction_supports_a_relocated_pair_at_each_tier() {
    for kind in ["transport-belt", "fast-transport-belt", EXPRESS, TURBO] {
        let mut b = Board::default();
        loopback(&mut b, 2, kind, true);
        assert_eq!(shorten(&mut b, SIZE, &Rates::new()), 4);
        assert_eq!(b.tunnels.len(), 1);
        let t = &b.tunnels[0];
        assert_eq!(t.a.1, 2);
        assert!(t.inside().any(|p| p == P(6, 2)));
        let (name, layer, reach) = level(kind);
        assert_eq!(t.layer, layer);
        assert_eq!(b.get(t.a).unwrap().name, name);
        assert_eq!(b.get(t.b).unwrap().name, name);
        assert!(t.a.distance(t.b) <= reach);
    }
}

#[test]
fn a_side_feed_is_never_picked_up_by_the_new_path() {
    let mut b = Board::default();
    loopback(&mut b, 2, TURBO, false);
    b.belt(P(6, 1), S).unwrap();
    b.reserved.insert(P(6, 3));
    assert_eq!(shorten(&mut b, SIZE, &Rates::new()), 0);
    assert!(b.get(P(6, 2)).is_none());
    assert!(b.get(P(6, 3)).is_none());
}

#[test]
fn long_reach_pickup_and_a_join_protect_their_contact_tiles() {
    let mut b = Board::default();
    loopback(&mut b, 2, TURBO, false);
    b.add("long-handed-inserter", P(5, 6), N, json!({}))
        .unwrap();
    b.belt(P(7, 5), N).unwrap();
    let contacts = Contacts::new(&b);
    for p in [P(5, 4), P(7, 4)] {
        assert!(contacts.fixed.contains(&p));
    }
    shorten(&mut b, SIZE, &Rates::new());
    for p in [P(5, 4), P(7, 4)] {
        assert_eq!(b.get(p).unwrap().d, E);
    }
}

#[test]
fn an_observed_line_is_frozen_beyond_the_wired_tile() {
    let mut b = Board::default();
    loopback(&mut b, 2, EXPRESS, true);
    let id = b.occ[&P(2, 2)];
    let pole = b.add("small-electric-pole", P(1, 1), N, json!({})).unwrap();
    b.wire(id, pole, 1);
    assert_eq!(shorten(&mut b, SIZE, &Rates::new()), 0);
    assert_eq!(b.tunnels[0].a, P(4, 4));
}

#[test]
fn a_blocked_edit_does_not_discard_an_independent_improvement() {
    let mut b = Board::default();
    loopback(&mut b, 2, TURBO, false);
    loopback(&mut b, 8, TURBO, false);
    b.underground(P(6, 3), P(6, 5), S, 7).unwrap();
    let a = b.occ[&P(6, 3)];
    let z = b.occ[&P(6, 5)];
    b.wire(a, z, 1);
    assert_eq!(shorten(&mut b, SIZE, &Rates::new()), 4);
    assert!(b.get(P(6, 4)).is_some());
    assert!(b.get(P(6, 10)).is_none());
    assert_eq!(b.get(P(6, 8)).unwrap().d, E);
    assert_eq!(b.entities[b.wires[0][0] - 1].pos, P(6, 3));
    assert_eq!(b.entities[b.wires[0][2] - 1].pos, P(6, 5));
}

#[test]
fn a_parallel_bore_requires_a_different_row() {
    let mut b = Board::default();
    loopback(&mut b, 2, TURBO, true);
    b.underground(P(4, 2), P(8, 2), E, 1).unwrap();
    assert_eq!(shorten(&mut b, SIZE, &Rates::new()), 2);
    assert_eq!(b.tunnels.len(), 2);
    assert!(b.tunnels.iter().any(|t| t.a == P(4, 2) && t.b == P(8, 2)));
    assert!(b.tunnels.iter().any(|t| t.a.1 == 3 && t.b.1 == 3));
}

#[test]
fn a_perpendicular_bore_can_cross_the_same_tier() {
    let mut b = Board::default();
    loopback(&mut b, 2, TURBO, true);
    b.underground(P(5, 1), P(5, 3), S, 1).unwrap();
    b.add("steel-chest", P(5, 2), N, json!({})).unwrap();
    assert_eq!(shorten(&mut b, SIZE, &Rates::new()), 4);
    assert_eq!(b.tunnels.len(), 2);
    assert!(b.tunnels.iter().any(|t| t.a == P(5, 1) && t.b == P(5, 3)));
    assert!(b
        .tunnels
        .iter()
        .any(|t| t.d == E && t.inside().any(|p| p == P(5, 2))));
}

#[test]
fn removing_an_obstruction_preserves_clearance_at_an_opened_tunnel() {
    let mut b = Board::default();
    loopback(&mut b, 2, TURBO, false);
    b.underground(P(6, 3), P(6, 6), S, 7).unwrap();
    b.reserved.insert(P(6, 5));
    assert_eq!(shorten(&mut b, SIZE, &Rates::new()), 0);
    assert!(b.get(P(6, 4)).is_some());
    assert!(b.get(P(6, 5)).is_none());
}
