//! A saturated discharge lane can miss a slot while its last inserter is swinging.
//! Reserve both paths at the same terminal so a replay can change just one connection.

use crate::board::*;
use crate::catalog::data;
use crate::cell::Cell;
use crate::plan::{Answer, Job, Plan, EPS};

#[derive(Clone, Copy, Debug)]
pub struct Tail {
    pub drop: P,
    pub forward: u8,
    pub toward: u8,
}

impl Tail {
    fn point(self, x: i32, y: i32) -> P {
        self.drop.step(self.forward, x).step(self.toward, y)
    }

    pub fn channel(self) -> impl Iterator<Item = P> {
        (-1..=1).map(move |i| self.point(i, 1))
    }

    pub fn shift(self, by: P) -> Self {
        Self {
            drop: self.drop + by,
            ..self
        }
    }

    fn find(b: &Board, pin: Pin) -> Option<Self> {
        let forward = pin.d;
        for toward in [(forward + 1) % 4, (forward + 3) % 4] {
            let t = Self {
                drop: pin.p,
                forward,
                toward,
            };
            if !b
                .get(t.point(0, 1))
                .is_some_and(|e| e.name.ends_with("inserter") && e.d == toward)
            {
                continue;
            }
            if !(-2..=0).all(|x| {
                b.get(t.point(x, 0)).is_some_and(|e| {
                    e.name == TURBO && e.d == forward && e.attrs.get("control_behavior").is_none()
                })
            }) {
                continue;
            }
            if [-2, -1, 1, 2]
                .into_iter()
                .any(|x| b.get(t.point(x, 1)).is_some())
                || [1, 2].into_iter().any(|x| b.get(t.point(x, 0)).is_some())
            {
                continue;
            }
            if b.tunnels.iter().any(|u| {
                u.layer == 1
                    && u.d % 2 == forward % 2
                    && u.inside().any(|p| t.channel().any(|q| q == p))
            }) {
                continue;
            }
            return Some(t);
        }
        None
    }
}

/// Reserve the final merge in the row footprint before the neighboring
/// blocks are packed. A straight belt can reuse this footprint at delivery.
pub(crate) fn stage(g: &mut crate::synthesis::Graph, job: &Job, plan: &Plan) -> Answer<()> {
    if job.discharge == "straight" || data().heating.contains(&plan.surface) {
        return Ok(());
    }
    for block in &mut g.blocks {
        if block.kind != "row"
            || !block.details["bridge"].is_null()
            || block.details["count"].as_u64().unwrap_or(0) < 2
            || !block.cell.board.wires.is_empty()
        {
            continue;
        }
        let Some(flow) = block
            .cell
            .outputs
            .iter_mut()
            .find(|v| plan.outputs_s.contains_key(&v.name))
        else {
            continue;
        };
        if flow.rate + EPS < data().belt_rate(&flow.name) * 0.5 {
            continue;
        }
        let b = &mut block.cell.board;
        let Some(t) = Tail::find(b, flow.pin) else {
            continue;
        };
        if t.forward != E || t.toward != N {
            continue;
        }
        let target = Pin::new(t.point(2, 1), t.forward);
        if b.get(target.next()).is_some() {
            continue;
        }
        let old = [-2, -1, 0].map(|x| t.point(x, 0));
        b.entities.retain(|e| !old.contains(&e.pos));
        b.occ.clear();
        for (i, e) in b.entities.iter().enumerate() {
            b.occ.extend(e.tiles().map(|p| (p, i)));
        }
        b.belt(old[0], t.toward)?;
        b.belt(t.point(-2, 1), t.forward)?;
        b.underground(t.point(-1, 1), t.point(1, 1), t.forward, 1)?;
        b.reserved.insert(t.point(-1, 0));
        b.belt(target.p, t.forward)?;
        for x in 0..=2 {
            b.belt(t.point(x, 0), if x == 2 { t.toward } else { t.forward })?;
        }
        for (x, y) in [
            (-2, 0),
            (-2, 1),
            (-1, 1),
            (1, 1),
            (2, 1),
            (0, 0),
            (1, 0),
            (2, 0),
        ] {
            b.tag(t.point(x, y), &flow.name);
        }
        flow.pin = target;
        let q = t.point(0, 1);
        block.details["buffer"] = serde_json::json!([q.0, q.1]);
        let (lo, hi) = b.bounds();
        block.cell.origin = lo;
        block.cell.size = hi - lo;
    }
    Ok(())
}

pub fn prepare(cells: &mut [Cell], plan: &Plan, job: &Job) -> Answer<()> {
    if job.discharge == "straight" || data().heating.contains(&plan.surface) {
        return Ok(());
    }
    for cell in cells {
        for flow in &mut cell.outputs {
            if !plan.outputs_s.contains_key(&flow.name)
                || flow.rate + EPS < data().belt_rate(&flow.name) * 0.5
            {
                continue;
            }
            let b = &mut cell.board;
            let Some(t) = Tail::find(b, flow.pin) else {
                continue;
            };
            let end = Pin::new(t.point(2, 1), t.forward);
            if b.get(end.next()).is_some() || b.reserved.contains(&end.next()) {
                continue;
            }
            b.reserved.remove(&flow.pin.next());
            b.reserved.insert(end.next());
            b.reserved.extend([-2, -1, 1].map(|x| t.point(x, 1)));
            for (p, d) in [
                (t.point(1, 0), t.forward),
                (t.point(2, 0), t.toward),
                (end.p, end.d),
            ] {
                b.belt(p, d)?;
                b.tag(p, &flow.name);
            }
            b.tails.push(t);
            flow.pin = end;
            let (lo, hi) = b.bounds();
            cell.origin = lo;
            cell.size = hi - lo;
        }
    }
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
mod priority;
#[cfg(not(target_arch = "wasm32"))]
mod replay;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use replay::repair;

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;
