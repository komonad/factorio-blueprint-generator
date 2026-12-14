use super::*;
use crate::board::{E, S};

fn line(x: i32) -> Answer<Board> {
    let mut b = Board::default();
    b.add(TOWER, P(3, 5), N, json!({}))?;
    for i in 5..=x {
        b.add(HEAT, P(i, 5), N, json!({}))?;
    }
    Ok(b)
}

fn served(b: &Board, p: P) -> bool {
    square(p, 3).any(|q| {
        b.get(q)
            .is_some_and(|e| matches!(e.name.as_str(), TOWER | HEAT))
    })
}

#[test]
fn a_common_contact_replaces_two_independent_branches() -> Answer<()> {
    let base = line(8)?;
    let mut b = base.clone();
    for side in [-1, 1] {
        b.add(HEAT, P(8, 5 + side), N, json!({}))?;
        for x in 8..=18 {
            b.add(HEAT, P(x, 5 + 2 * side), N, json!({}))?;
        }
        b.pipe(P(19, 5 + side), "water")?;
    }
    refine(&mut b, &base, P(22, 10))?;
    assert_eq!(b.entities.iter().filter(|e| e.name == HEAT).count(), 14);
    assert!(served(&b, P(19, 4)) && served(&b, P(19, 6)));
    for x in 5..=18 {
        assert_eq!(b.get(P(x, 5)).unwrap().name, HEAT);
    }
    Ok(())
}

#[test]
fn fixed_ignition_pipes_and_clearance_survive_reconnection() -> Answer<()> {
    let mut base = line(7)?;
    base.heat_clearance.insert(P(8, 5));
    let mut b = base.clone();
    for x in 7..=14 {
        b.add(HEAT, P(x, 6), N, json!({}))?;
    }
    b.pipe(P(15, 5), "water")?;
    refine(&mut b, &base, P(18, 9))?;
    assert!(served(&b, P(15, 5)));
    assert!(b.get(P(8, 5)).is_none());
    for x in 5..=7 {
        assert_eq!(b.get(P(x, 5)).unwrap().name, HEAT);
    }
    Ok(())
}

#[test]
fn a_clear_span_returns_to_heated_surface_belts_on_both_tiers() -> Answer<()> {
    let base = line(11)?;
    for (layer, name) in [(1, TURBO), (7, EXPRESS)] {
        let mut b = base.clone();
        b.underground(P(6, 4), P(10, 4), E, layer)?;
        b.tag(P(6, 4), "iron-plate");
        b.tag(P(10, 4), "iron-plate");
        b.add(HEAT, P(8, 4), N, json!({}))?;
        refine(&mut b, &base, P(14, 9))?;
        assert!(b.tunnels.is_empty());
        for x in 6..=10 {
            let p = P(x, 4);
            let e = b.get(p).unwrap();
            assert_eq!((&*e.name, e.d), (name, E));
            assert_eq!(e.cargo, ["iron-plate"]);
            assert!(served(&b, p));
        }
    }
    Ok(())
}

#[test]
fn newly_exposed_belt_tiles_receive_real_contacts() -> Answer<()> {
    let mut base = line(6)?;
    for x in 6..=10 {
        base.add(HEAT, P(x, 6), N, json!({}))?;
    }
    base.add(HEAT, P(10, 5), N, json!({}))?;
    let mut b = base.clone();
    b.underground(P(6, 4), P(10, 4), E, 1)?;
    for y in [4, 5] {
        b.add(HEAT, P(8, y), N, json!({}))?;
    }
    refine(&mut b, &base, P(14, 9))?;
    assert!(b.tunnels.is_empty());
    assert!((6..=10).all(|x| served(&b, P(x, 4))));
    Ok(())
}

#[test]
fn a_side_feed_cannot_enter_a_new_surface_span() -> Answer<()> {
    let base = line(11)?;
    let mut b = base.clone();
    b.underground(P(6, 4), P(10, 4), E, 1)?;
    b.add(HEAT, P(8, 4), N, json!({}))?;
    b.belt(P(8, 3), S)?;
    refine(&mut b, &base, P(14, 9))?;
    assert_eq!(b.tunnels.len(), 1);
    assert!(b.tunnels[0]
        .inside()
        .any(|p| b.get(p).is_some_and(|e| e.name == HEAT)));
    assert!(served(&b, P(8, 3)));
    Ok(())
}
