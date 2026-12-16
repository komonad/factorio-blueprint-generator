//! Geometric measurements for substation grids and contiguous beacon rows.
//! Coordinates are integer half-tiles, independent of the blueprint origin.

use crate::board::{Board, BEACON, P, POLE};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const REACH: i32 = 2 * 18;
const PITCH: i32 = 2 * 3;

#[derive(Default)]
struct Layout {
    stations: BTreeMap<u64, P>,
    arms: BTreeSet<(P, u8)>,
    beacons: BTreeSet<P>,
    wires: BTreeSet<(u64, u64)>,
}

impl Layout {
    fn insert(&mut self, id: u64, name: &str, p: P) {
        match name {
            POLE => {
                self.stations.insert(id, p);
            }
            BEACON => {
                self.beacons.insert(p);
            }
            _ => {}
        }
    }

    fn connect(&mut self, [a, ac, b, bc]: [u64; 4]) {
        if ac == 5
            && bc == 5
            && a != b
            && self.stations.contains_key(&a)
            && self.stations.contains_key(&b)
        {
            self.wires.insert((a.min(b), a.max(b)));
        }
    }

    fn summarize(&self) -> Value {
        let mut columns = BTreeSet::new();
        let mut rows = BTreeSet::new();
        let mut along_x = BTreeSet::new();
        let mut along_y = BTreeSet::new();
        for &p in self.stations.values() {
            columns.insert(p.0);
            rows.insert(p.1);
            along_x.insert(p);
            along_y.insert(P(p.1, p.0));
        }
        let nearby = |axis: &BTreeSet<P>, P(x, y): P| {
            axis.range(P(x, y - REACH)..=P(x, y + REACH))
                .nth(1)
                .is_some()
        };
        let both = along_x
            .iter()
            .filter(|&&p| nearby(&along_x, p) && nearby(&along_y, P(p.1, p.0)))
            .count();
        let straight = self
            .wires
            .iter()
            .filter(|(a, b)| {
                let p = self.stations[a];
                let q = self.stations[b];
                p.0 == q.0 || p.1 == q.1
            })
            .count();

        let mut row = BTreeSet::new();
        let mut centers = 0;
        for &p in &self.beacons {
            let mut interior = false;
            for step in [P(PITCH, 0), P(0, PITCH)] {
                if self.beacons.contains(&(p - step)) && self.beacons.contains(&(p + step)) {
                    row.extend([p - step, p, p + step]);
                    interior = true;
                }
            }
            centers += usize::from(interior);
        }
        let pairs = arm_pairs(&self.arms);
        json!({"arm_pairs":pairs, "unpaired_arms":self.arms.len()-pairs*2,
               "substations":self.stations.len(),"two_axes":both,
               "grid_columns":columns.len(),"grid_rows":rows.len(),
               "power_links":self.wires.len(),"axial_links":straight,
               "beacons":self.beacons.len(),"interior":centers,"in_run":row.len()})
    }
}

// Parallel hands form paths. Matching from one end counts each arm once.
fn arm_pairs(arms: &BTreeSet<(P, u8)>) -> usize {
    let mut paired = BTreeSet::new();
    for &(p, d) in arms {
        let q = p + if d % 2 == 0 { P(2, 0) } else { P(0, 2) };
        if !paired.contains(&p) && arms.contains(&(q, d)) {
            paired.extend([p, q]);
        }
    }
    paired.len() / 2
}

/// Recipe identities are available on the planned board, including furnaces
/// whose recipe is selected by their inputs in the game.
pub(crate) fn output_arms(b: &Board) -> (usize, usize) {
    let mut drops = BTreeSet::new();
    for e in &b.entities {
        if e.name.ends_with("inserter") {
            let arm = (e.pos + e.pos + P(1, 1), e.d);
            let reach = if e.name == crate::inserters::LONG {
                2
            } else {
                1
            };
            if b.get(e.pos.step(e.d, reach))
                .is_some_and(|m| !m.recipe.is_empty())
                && b.get(e.pos.step(e.d, -reach))
                    .is_some_and(|t| crate::board::BeltTier::component(&t.name).is_some())
            {
                drops.insert(arm);
            }
        }
    }
    let pairs = arm_pairs(&drops);
    (pairs, drops.len() - 2 * pairs)
}

pub(crate) fn from_board(b: &Board) -> Value {
    let mut layout = Layout::default();
    for (i, e) in b.entities.iter().enumerate() {
        if e.name.ends_with("inserter") {
            layout.arms.insert((e.pos + e.pos + P(1, 1), e.d));
        }
        if matches!(e.name.as_str(), POLE | BEACON) {
            let (x, y) = e.center();
            layout.insert((i + 1) as u64, &e.name, P((x * 2.) as i32, (y * 2.) as i32));
        }
    }
    for &w in &b.wires {
        layout.connect(w.map(|v| v as u64));
    }
    layout.summarize()
}

/// Counts use the normal substation's reach, including on layouts with upgraded poles.
/// Only copper connections explicitly recorded between substations enter the wire counts.
pub fn measure(blueprint: &Value) -> Result<Value, String> {
    let mut layout = Layout::default();
    let entities = blueprint["entities"].as_array().ok_or("缺少蓝图实体数组")?;
    for e in entities {
        let name = e["name"].as_str().ok_or("蓝图实体缺少名称")?;
        if !matches!(name, POLE | BEACON) && !name.ends_with("inserter") {
            continue;
        }
        let id = e["entity_number"].as_u64().ok_or("缺少实体编号")?;
        let coord = |key: &str| -> Result<i32, String> {
            let raw = e["position"][key].as_f64().ok_or("缺少实体坐标")? * 2.;
            if raw.fract() != 0. || raw.abs() > (i32::MAX - REACH) as f64 {
                return Err("实体坐标不在半格网格内".into());
            }
            Ok(raw as i32)
        };
        let p = P(coord("x")?, coord("y")?);
        if name.ends_with("inserter") {
            layout
                .arms
                .insert((p, (e["direction"].as_u64().unwrap_or(0) / 4) as u8));
        }
        layout.insert(id, name, p);
    }
    if let Some(wires) = blueprint.get("wires") {
        for w in wires.as_array().ok_or("导线记录格式错误")? {
            layout.connect(serde_json::from_value(w.clone()).map_err(|_| "导线端点格式错误")?);
        }
    }
    Ok(layout.summarize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_reach_and_deduplication() {
        let mut layout = Layout::default();
        for (i, p) in [P(0, 0), P(36, 0), P(0, -36), P(36, 38)]
            .into_iter()
            .enumerate()
        {
            layout.insert(i as u64 + 1, POLE, p);
        }
        for wire in [
            [1, 5, 2, 5],
            [2, 5, 1, 5],
            [1, 1, 3, 1],
            [2, 5, 3, 5],
            [2, 5, 5, 5],
        ] {
            layout.connect(wire);
        }
        let value = layout.summarize();
        assert_eq!(value["two_axes"], 1);
        assert_eq!(value["power_links"], 2);
        assert_eq!(value["axial_links"], 1);
    }

    #[test]
    fn beacon_cross_has_one_interior_and_five_members() {
        let mut b = Board::default();
        for p in [P(0, 0), P(0, -3), P(0, 3), P(3, 0), P(-3, 0), P(6, 1)] {
            b.beacon(p).unwrap();
        }
        let summary = from_board(&b);
        assert_eq!(summary["interior"], 1);
        assert_eq!(summary["in_run"], 5);
    }

    #[test]
    fn archived_geometry() {
        let v = crate::exchange::decode(include_str!("../docs/figures/compact.txt")).unwrap();
        let summary = measure(&v["blueprint"]).unwrap();
        assert_eq!(summary["axial_links"], 9);
        assert_eq!(summary["power_links"], 74);
        assert_eq!(summary["in_run"], 244);
        assert_eq!(summary["beacons"], 411);
    }
}
