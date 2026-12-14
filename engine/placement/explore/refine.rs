//! Local moves preserve the production graph and the geometric random stream.
//! Each move occupies a trial in the same equipment sequence as its parent.

use super::{large, prefers, Job, Plan};
use crate::board::Board;
use crate::report::Candidate;
use crate::towers::DEFAULT_PRICE;
use serde_json::json;

#[derive(Clone, Copy, Debug)]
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

impl Refinement {
    pub(crate) fn next(
        base: &Job,
        plan: &Plan,
        candidate: &Candidate,
        parent: Option<(u64, Self)>,
    ) -> Option<Self> {
        if !large(base, plan)
            || !["area", "interface_width", "occupancy", "used_fraction"]
                .iter()
                .any(|k| prefers(base, k))
        {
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
