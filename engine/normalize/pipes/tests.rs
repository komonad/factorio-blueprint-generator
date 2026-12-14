use super::*;
use crate::plan::Answer;
use serde_json::json;

fn tube(b: &mut Board, a: P, z: P, d: u8) -> Answer<()> {
    b.underground(a, z, d, 3)?;
    for p in [a, z] {
        b.tag(p, "water");
        b.pipes.entry("water".into()).or_default().push(p);
    }
    Ok(())
}

fn line() -> Answer<Board> {
    let mut b = Board::default();
    b.port(P(0, 2), "water", false)?;
    for x in [1, 6, 10] {
        b.pipe(P(x, 2), "water")?
    }
    tube(&mut b, P(2, 2), P(5, 2), E)?;
    tube(&mut b, P(7, 2), P(9, 2), E)?;
    b.port(P(11, 2), "water", true)?;
    Ok(b)
}

fn check(b: &mut Board) {
    let job = Job::parse(r#"{"spm":60}"#).unwrap();
    compact(b, &job);
    let n = b.entities.len();
    compact(b, &job);
    assert_eq!(b.entities.len(), n);
    assert!(Space::read(b).is_some());
    for points in b.pipes.values().chain(b.terminals.values()) {
        assert!(points.iter().all(|&p| b
            .get(p)
            .is_some_and(|e| matches!(e.name.as_str(), FLUID | "pipe" | END))));
    }
    for (p, k, _) in &b.ports {
        assert!(b.get(*p).unwrap().cargo.contains(k));
    }
}

#[test]
fn occupancy_limits_the_number_of_removed_tiles() -> Answer<()> {
    let mut b = line()?;
    let job = Job::parse(r#"{"spm":60,"constraints":{"min_occupancy":0.6}}"#)?;
    compact(&mut b, &job);
    let m = crate::report::body(&b, &job.build_prices);
    assert_eq!(m["used"], 6);
    assert_eq!(m["occupancy"], 0.6);
    Ok(())
}

#[test]
fn adjacent_pairs_collapse_without_changing_a_perpendicular_pair() -> Answer<()> {
    let mut b = line()?;
    tube(&mut b, P(4, 1), P(4, 3), S)?;
    let a = b.add(POLE, P(14, 1), N, json!({}))?;
    let z = b.add(POLE, P(19, 1), N, json!({}))?;
    b.wire(a, z, 5);
    check(&mut b);
    assert_eq!(b.tunnels.len(), 2);
    assert_eq!(b.get(P(1, 2)).unwrap().d, W);
    assert_eq!(b.get(P(10, 2)).unwrap().d, E);
    for p in [P(4, 1), P(4, 3)] {
        assert_eq!(b.get(p).unwrap().name, END);
    }
    assert_eq!(b.entities.len(), 8);
    assert_eq!(b.wires, [[7, 5, 8, 5]]);
    Ok(())
}

#[test]
fn a_rotated_machine_inlet_keeps_its_side_branch() -> Answer<()> {
    for d in [N, E, S, W] {
        let sockets = crate::geometry::fluid_sockets("chemical-plant", "sulfur", d)?;
        let inlet = sockets
            .iter()
            .find(|s| s.fluid == "water" && s.direction == N);
        if let Some(s) = inlet {
            let mut b = line()?;
            let center = P(6, 2) - P(s.dx, s.dy);
            let id = b.add("chemical-plant", center, d, json!({}))?;
            b.entities[id].recipe = "sulfur".into();
            check(&mut b);
            assert_eq!(b.get(P(6, 2)).unwrap().name, "pipe");
            assert_eq!(b.tunnels.len(), 2);
            return Ok(());
        }
    }
    Err("missing water input".into())
}

#[test]
fn a_shifted_inlet_cannot_join_another_fluid() -> Answer<()> {
    let mut b = Board::default();
    b.port(P(0, 1), "water", false)?;
    for y in 1..=4 {
        b.pipe(P(1, y), "water")?;
    }
    b.pipe(P(2, 4), "water")?;
    b.port(P(3, 4), "water", true)?;
    b.port(P(0, 5), "crude-oil", false)?;
    check(&mut b);
    assert_eq!(b.ports[0].0, P(0, 3));
    assert!(b.get(P(0, 4)).is_none());
    Ok(())
}

#[test]
fn moving_both_ends_respects_the_total_reach() -> Answer<()> {
    let mut b = Board::default();
    b.port(P(0, 1), "water", false)?;
    b.pipe(P(1, 1), "water")?;
    tube(&mut b, P(2, 1), P(11, 1), E)?;
    b.pipe(P(12, 1), "water")?;
    b.port(P(13, 1), "water", true)?;
    check(&mut b);
    assert_eq!(b.tunnels.len(), 1);
    assert_eq!(b.tunnels[0].a.distance(b.tunnels[0].b), REACH);
    assert_eq!(b.entities.len(), 5);
    Ok(())
}

#[test]
fn manifold_and_metered_pump_keep_their_connections() -> Answer<()> {
    let mut b = line()?;
    b.pipe(P(6, 3), "water")?;
    let pump = b.add("pump", P(1, 4), N, json!({}))?;
    let tank = b.add("storage-tank", P(11, 4), N, json!({}))?;
    b.wire(pump, tank, 1);
    check(&mut b);
    for x in [1, 6, 10] {
        assert_eq!(b.get(P(x, 2)).unwrap().name, "pipe");
    }
    assert_eq!(b.get(P(6, 3)).unwrap().name, "pipe");
    assert_eq!(b.tunnels.len(), 2);
    let [a, _, z, _] = b.wires[0];
    assert_eq!(b.entities[a - 1].name, "pump");
    assert_eq!(b.entities[z - 1].name, "storage-tank");
    Ok(())
}

#[test]
fn moving_a_source_keeps_its_item_and_the_output_position() -> Answer<()> {
    let mut b = Board::default();
    b.port(P(0, 1), "water", false)?;
    for y in 1..=4 {
        b.pipe(P(1, y), "water")?;
    }
    tube(&mut b, P(2, 4), P(6, 4), E)?;
    b.port(P(7, 4), "water", true)?;
    let old = b.get(P(0, 1)).unwrap().attrs.clone();
    check(&mut b);
    assert_eq!(b.get(P(0, 4)).unwrap().attrs, old);
    assert_eq!(b.ports[1].0, P(7, 4));
    assert_eq!(b.entities.len(), 4);
    Ok(())
}

#[test]
fn a_crossing_belt_keeps_a_real_blocker_on_either_tier() -> Answer<()> {
    for layer in [1, 7] {
        let mut b = line()?;
        b.underground(P(6, 1), P(6, 3), S, layer)?;
        check(&mut b);
        assert!(b.get(P(6, 2)).is_some());
        b.open_spans()?;
        assert!(b.tunnels.iter().any(|t| t.layer == layer));
    }
    Ok(())
}

#[test]
fn an_occupied_underground_axis_blocks_a_parallel_shortcut() -> Answer<()> {
    let mut b = Board::default();
    b.port(P(0, 2), "water", true)?;
    for y in 2..=4 {
        b.pipe(P(1, y), "water")?;
        b.pipe(P(8, y), "water")?;
    }
    tube(&mut b, P(2, 4), P(7, 4), E)?;
    b.port(P(9, 2), "water", true)?;
    let mut blocked = b.clone();
    tube(&mut blocked, P(3, 2), P(6, 2), E)?;
    check(&mut b);
    assert_eq!(b.entities.len(), 4);
    check(&mut blocked);
    assert_eq!(blocked.tunnels.len(), 2);
    for x in [3, 6] {
        assert_eq!(blocked.get(P(x, 2)).unwrap().name, END);
    }
    Ok(())
}

#[test]
fn high_draw_mouth_stays_on_its_heated_branch() -> Answer<()> {
    let mut b = Board::default();
    b.port(P(0, 2), "water", false)?;
    b.pipe(P(1, 2), "water")?;
    tube(&mut b, P(2, 2), P(6, 2), E)?;
    b.pipe(P(7, 2), "water")?;
    b.port(P(8, 2), "water", true)?;
    for x in [0, 3, 6] {
        b.add(HEAT, P(x, 3), N, json!({}))?;
    }
    check(&mut b);
    assert_eq!(b.get(P(1, 2)).unwrap().name, "pipe");
    assert_eq!(b.get(P(2, 2)).unwrap().name, END);
    assert_eq!(b.get(P(7, 2)).unwrap().name, END);
    Ok(())
}
