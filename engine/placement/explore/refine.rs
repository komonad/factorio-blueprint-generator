//! Local moves preserve the production graph and the geometric random stream.
//! Each move occupies a trial in the same equipment sequence as its parent.

use super::{large, layout, prefers, screen, Draft, Graph, Job, Plan};
use crate::board::Board;
use crate::report::Candidate;
use crate::towers::DEFAULT_PRICE;
use serde_json::json;

#[derive(Clone, Copy, Debug, serde::Deserialize, serde::Serialize)]
pub(crate) enum Refinement {
    Contract {
        gap: u64,
        trim: u64,
        price: f64,
    },
    Crop {
        crop: [u64; 4],
        trim: u64,
        price: f64,
    },
}

fn cheaper_edge(b: &Board) -> usize {
    let (lo, hi) = b.bounds();
    let mut north = 0;
    let mut south = 0;
    for e in &b.entities {
        if e.external() || e.size.1 < 2 {
            continue;
        }
        let top = e.pos.1 - e.size.1 / 2;
        if top == lo.1 {
            north += e.size.0;
        }
        if top + e.size.1 == hi.1 {
            south += e.size.0;
        }
    }
    if north <= south {
        1
    } else {
        3
    }
}

/// A strip count can fit the boundary while leaving a production group with
/// too few possible pads. Repartition before spending a routing trial on it.
pub(super) fn repack(plan: &Plan, graph: &Graph, draft: &Draft, trial: usize) -> Option<Draft> {
    let (base, placed, outline) = draft;
    let limit = base.max_interface?;
    let (_, coverage) = screen::headroom(base, plan, placed, outline);
    if coverage >= 1. - crate::plan::EPS {
        return None;
    }
    let mut job = base.clone();
    let gap = job.floor["gap"].as_u64()?;
    let aisle = job.floor["aisle"].as_u64()?;
    let trim = job.floor["trim"].as_u64()?;
    let trunk = job.floor["trunk"].as_u64()?;
    if gap <= 2 || aisle <= 1 {
        return None;
    }
    // One column carries the route itself. Price optional pads by the
    // remaining clearance and pool longer feeds in the narrower aisles.
    Refinement::Contract {
        gap: gap - 1,
        trim: trim / 2,
        price: DEFAULT_PRICE * (gap - 2) as f64 / (gap - 1) as f64,
    }
    .apply(&mut job);
    job.floor.insert("aisle".into(), json!(aisle - 1));
    job.floor
        .insert("trunk".into(), json!(trunk * aisle / (aisle - 1)));
    let reserve = job.design.get("reserve")?.as_f64()?;
    // Use the estimated shortfall on both sides of the route. Quantize the
    // soft target to percentage points before comparing discrete pad gains.
    let margin = (2. * (1. - coverage) * 100.).round() / 100.;
    job.allocation
        .insert("reserve_margin".into(), json!(reserve.min(margin)));
    let place = |settings: &Job| {
        let mut g = graph.clone();
        let p = layout(settings, plan, &mut g, trial).ok()?;
        Some((g, p))
    };
    let (mut g, mut p) = place(&job)?;
    if p.size.1 > limit {
        let mut crop: [i32; 4] = serde_json::from_value(job.floor["crop"].clone()).ok()?;
        crop[cheaper_edge(&outline.b)] += p.size.1 - limit;
        job.floor.insert("crop".into(), json!(crop));
        (g, p) = place(&job)?;
    }
    if !screen::feasible(&job, &p) || screen::headroom(&job, plan, &g, &p).1 < 1. - crate::plan::EPS
    {
        return None;
    }
    Some((job, g, p))
}

impl Refinement {
    pub(crate) fn enabled(base: &Job, plan: &Plan) -> bool {
        large(base, plan)
            && ["area", "interface_width", "occupancy", "used_fraction"]
                .iter()
                .any(|k| prefers(base, k))
    }

    pub(crate) fn next(
        base: &Job,
        plan: &Plan,
        candidate: &Candidate,
        parent: Option<(u64, Self)>,
    ) -> Option<Self> {
        if !Self::enabled(base, plan) {
            return None;
        }
        let replay = &candidate.replay;
        let floor = &replay["floor"];
        let gap = floor["gap"].as_u64()?;
        let trim = floor["trim"].as_u64()?;
        match parent {
            None if gap > 1 => {
                // Narrower channels increase the cost of routing around a reserved pad.
                let price = replay["allocation"]["price"]
                    .as_f64()
                    .unwrap_or(DEFAULT_PRICE);
                Some(Self::Contract {
                    gap: gap - 1,
                    trim: trim / 2,
                    price: price * (gap - 1) as f64 / gap as f64,
                })
            }
            Some((area, Self::Contract { .. })) if candidate.metrics["area"].as_u64()? < area => {
                // Reclaim one more column and the edge with fewer tall footprints.
                // The lost perimeter also reduces the supply of beacon pads.
                let mut crop: [u64; 4] = serde_json::from_value(floor["crop"].clone()).ok()?;
                let edge = cheaper_edge(&candidate.b);
                crop[edge] += 1;
                Some(Self::Crop {
                    crop,
                    trim: trim + 1,
                    price: DEFAULT_PRICE * (gap + 1) as f64 / gap as f64,
                })
            }
            _ => None,
        }
    }

    pub(crate) fn apply(self, proposal: &mut Job) {
        let (trim, price) = match self {
            Self::Contract { gap, trim, price } => {
                proposal.floor.insert("gap".into(), json!(gap));
                (trim, price)
            }
            Self::Crop { crop, trim, price } => {
                proposal.floor.insert("crop".into(), json!(crop));
                (trim, price)
            }
        };
        proposal.floor.insert("trim".into(), json!(trim));
        proposal.allocation.insert("price".into(), json!(price));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{E, P};

    #[test]
    fn compare_boundary_footprints_at_both_edges() {
        let mut b = Board::default();
        b.belt(P(1, 0), E).unwrap();
        b.belt(P(1, 8), E).unwrap();
        b.beacon(P(4, 1)).unwrap();
        assert_eq!(cheaper_edge(&b), 3);
        b.beacon(P(4, 7)).unwrap();
        b.beacon(P(7, 7)).unwrap();
        assert_eq!(cheaper_edge(&b), 1);
    }

    #[test]
    fn contraction_preserves_explicit_layout_and_equipment_choices() {
        let mut job = Job::parse(
            r#"{"per_min":{"iron-gear-wheel":120},"raw":["iron-plate"],
            "floor":{"variant":9,"gap":6,"trim":4,"rows":3},
            "equipment":{"iron-gear-wheel":{"assembling-machine-3":[2]}}}"#,
        )
        .unwrap();
        let before = job.clone();
        Refinement::Contract {
            gap: 5,
            trim: 2,
            price: 200.,
        }
        .apply(&mut job);
        assert_eq!(job.floor["variant"], before.floor["variant"]);
        assert_eq!(job.floor["rows"], before.floor["rows"]);
        assert_eq!(job.floor["gap"], 5);
        assert_eq!(job.floor["trim"], 2);
        assert_eq!(job.allocation["price"], 200.);
        assert_eq!(job.equipment, before.equipment);
        assert_eq!(job.design, before.design);
        assert_eq!(before.floor["gap"], 6);
    }
}
