//! Inserter and belt access across occupied machine faces.
use super::{materialize, schedule_access, ENDED};
use crate::board::{Board, E, P};
use crate::plan::Answer;

/// Preserve access on both sides of a fluid socket when a more distant
/// inserter can reach the same machine and belt.
pub(crate) fn pads(b: &Board, points: impl Iterator<Item = i32>, center: i32, y: i32) -> Vec<P> {
    let mut xs = points
        .map(|x| P(x, y))
        .filter(|p| !b.occ.contains_key(p) && !b.reserved.contains(p))
        .collect::<Vec<_>>();
    xs.sort_by_key(|p| {
        let crowded = [-1, 1]
            .into_iter()
            .filter(|dx| {
                let q = P(p.0 + dx, y);
                b.get(q).is_some_and(|e| e.name == "pipe")
            })
            .count();
        (crowded, (p.0 - center).abs(), p.0)
    });
    xs
}

pub(crate) fn feed(
    b: &mut Board,
    y: i32,
    left: i32,
    right: i32,
    windows: &[(i32, i32, usize, usize)],
) -> Answer<Vec<i32>> {
    let initial = [0, ENDED];
    let path = schedule_access(left, right, windows, initial, None, |x| {
        (b.get(P(x, y)).is_none(), b.get(P(x, y + 1)).is_none())
    })
    .ok_or("进料带无法穿过管口并满足机械臂取料格数")?;
    let [xs, _] = materialize(b, left, y, &path, initial, [E, E])?;
    Ok(xs)
}

pub(crate) fn collect(b: &mut Board, y: i32, item: &str, mut contacts: Vec<i32>) -> Answer<P> {
    contacts.sort_unstable();
    let (&a, &z) = contacts
        .first()
        .zip(contacts.last())
        .ok_or("出料带缺少机械臂")?;
    if (a..=z).all(|x| b.get(P(x, y)).is_none()) {
        for x in a..=z {
            b.belt(P(x, y), E)?;
            b.tag(P(x, y), item);
        }
    } else {
        let windows = contacts.iter().map(|&x| (x, x, 1, 0)).collect::<Vec<_>>();
        let initial = [0, ENDED];
        let path = schedule_access(a, z, &windows, initial, Some(0), |x| {
            (b.get(P(x, y)).is_none(), true)
        })
        .ok_or("出料带无法穿过管口并连接机械臂")?;
        let [xs, _] = materialize(b, a, y, &path, initial, [E, E])?;
        for x in xs {
            b.tag(P(x, y), item);
        }
    }
    Ok(P(z, y))
}
