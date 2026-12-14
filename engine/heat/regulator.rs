//! Tank-controlled liquid transfer. The two flow segments remain distinct
//! even when both terminals carry the same fluid.
use crate::{
    board::{tiles, Board, E, N, P},
    catalog::data,
    plan::Answer,
};
use serde_json::json;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Mode {
    Overflow,
    TopUp,
}

/// Tank sockets are at diagonally opposite corners. Each corner has two faces.
pub(crate) fn sockets(center: P, d: u8) -> [P; 4] {
    let side = if d.is_multiple_of(2) { 1 } else { -1 };
    [P(2, side), P(-2, -side), P(side, 2), P(-side, -2)].map(|p| center + p)
}

/// Returns the two tiles facing the inlet and outlet without occupying them.
/// Positive side puts the outlet clockwise of the flow direction.
pub(crate) fn install(
    b: &mut Board,
    center: P,
    d: u8,
    side: i32,
    fluid: &str,
    mode: Mode,
    threshold: u32,
) -> Answer<(P, P)> {
    if d >= 4
        || !matches!(side, -1 | 1)
        || !(1..25000).contains(&threshold)
        || !data().is_fluid(fluid)
    {
        return Err("储罐方向、流体或液位阈值无效".into());
    }
    let td = if (d % 2 == 1) == (side > 0) { N } else { E };
    let point = |n: i32| center.step(d, n).step(d + 1, side * n.signum());
    let (a, z, cmp) = match mode {
        Mode::Overflow => (-2, 4, ">"),
        Mode::TopUp => (-4, 2, "<"),
    };
    let (inlet, outlet) = (point(a), point(z));
    let (p, q) = if mode == Mode::Overflow {
        (point(2), point(3))
    } else {
        (point(-3), point(-2))
    };
    let pump = P(p.0.max(q.0), p.1.max(q.1));
    if tiles(center, P(3, 3))
        .chain([p, q])
        .any(|r| b.get(r).is_some())
    {
        return Err(format!("储罐或泵位置重叠 {center:?}"));
    }
    let mut faces = sockets(center, td).to_vec();
    faces.extend([inlet, outlet]);
    if faces
        .iter()
        .any(|r| b.openings.get(r).is_some_and(|k| k != fluid))
    {
        return Err(format!("储罐接管流体冲突 {center:?}"));
    }
    let tank = b.add("storage-tank", center, td, json!({}))?;
    let pump_id = b.add(
        "pump",
        pump,
        d,
        json!({"control_behavior":{"circuit_enabled":true,"circuit_condition":{
           "first_signal":{"type":"fluid","name":fluid},"comparator":cmp,"constant":threshold
        }}}),
    )?;
    b.tag(center, fluid);
    b.tag(pump, fluid);
    b.wire(tank, pump_id, 1);
    for r in faces {
        b.openings.insert(r, fluid.into());
    }
    Ok((inlet, outlet))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{S, W};
    #[test]
    fn mirrored_rotations_preserve_straight_flow() -> Answer<()> {
        let center = P(-7, 9);
        for d in [N, E, S, W] {
            for side in [-1, 1] {
                for mode in [Mode::Overflow, Mode::TopUp] {
                    let mut b = Board::default();
                    let (inlet, outlet) = install(&mut b, center, d, side, "ammonia", mode, 5000)?;
                    assert_eq!(inlet.step(d, 6).step(d + 1, side * 2), outlet);
                    assert!(b.get(inlet).is_none() && b.get(outlet).is_none());
                    let t = b.get(center).unwrap();
                    assert_eq!(t.tiles().count(), 9);
                    let [first, last] = if mode == Mode::Overflow {
                        [outlet.step(d, -2), outlet.step(d, -1)]
                    } else {
                        [inlet.step(d, 1), inlet.step(d, 2)]
                    };
                    let pump = b.get(first).unwrap();
                    assert_eq!(pump.name, "pump");
                    assert_eq!(pump.d, d);
                    assert!(pump.electrical());
                    assert_eq!(b.occ[&first], b.occ[&last]);
                    assert!(sockets(center, t.d).contains(&if mode == Mode::Overflow {
                        first
                    } else {
                        last
                    }));
                    assert_eq!(b.wires, [[1, 1, 2, 1]]);
                    assert_eq!(b.occ.len(), 11);
                }
            }
        }
        Ok(())
    }

    #[test]
    fn blocked_outboard_pump_does_not_leave_the_tank_installed() -> Answer<()> {
        let mut b = Board::default();
        b.belt(P(3, 1), E)?;
        assert!(install(&mut b, P(0, 0), E, 1, "ammonia", Mode::Overflow, 5000).is_err());
        assert_eq!(b.entities.len(), 1);
        assert!(b.wires.is_empty() && b.openings.is_empty());
        Ok(())
    }
}
