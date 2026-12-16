//! Enumerate a two-chest return link from the machine's exposed tiles.
//! The input arrives from the west and the surplus leaves to the east.

use crate::board::{square, E, N, P, S, W};
use std::{collections::BTreeSet, sync::OnceLock};

#[derive(Clone, Copy, Debug)]
pub(super) struct Contact {
    pub hand: P,
    pub outer: P,
    pub dir: u8,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Loop {
    pub from: Contact,
    pub to: Contact,
    pub supply: Contact,
    pub release: Contact,
    pub transfer: u8,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Bounds {
    pub lo: P,
    pub hi: P,
}

impl Bounds {
    pub fn add(&self, p: P, r: i32) -> Self {
        Self {
            lo: P(self.lo.0.min(p.0 - r), self.lo.1.min(p.1 - r)),
            hi: P(self.hi.0.max(p.0 + r), self.hi.1.max(p.1 + r)),
        }
    }
    pub fn size(&self) -> P {
        self.hi - self.lo + P(1, 1)
    }
}

pub(super) struct Row {
    pub shape: Loop,
    pub centers: Vec<P>,
    pub bounds: Bounds,
    pub input: P,
    pub output: P,
    occupied: BTreeSet<P>,
}

impl Loop {
    fn vertices(&self) -> [P; 7] {
        [
            self.from.hand,
            self.from.outer,
            self.from.outer.step(self.transfer, 1),
            self.to.outer,
            self.to.hand,
            self.supply.hand,
            self.release.hand,
        ]
    }

    pub fn row(self, count: i32, pitch: i32) -> Option<Row> {
        let centers: Vec<_> = (0..count).map(|i| P(i * pitch, 0)).collect();
        let input = self.supply.outer + *centers.last()?;
        let output = self.release.outer;
        if input.1 == output.1 {
            return None;
        }
        let mut row = Row {
            shape: self,
            centers,
            input,
            output,
            bounds: Bounds {
                lo: input,
                hi: input,
            }
            .add(output, 0),
            occupied: BTreeSet::new(),
        };
        for &c in &row.centers {
            for p in square(c, 3).chain(self.vertices().map(|v| c + v)) {
                if row.on_belt(p) || !row.occupied.insert(p) {
                    return None;
                }
                row.bounds = row.bounds.add(p, 0);
            }
        }
        Some(row)
    }
}

impl Row {
    fn on_belt(&self, p: P) -> bool {
        p.1 == self.input.1 && p.0 <= self.input.0 || p.1 == self.output.1 && p.0 >= self.output.0
    }

    pub fn sites(&self) -> Vec<P> {
        let mut slots = Vec::new();
        for x in -5..=self.centers.last().unwrap().0 + 5 {
            for y in -5..=5 {
                let p = P(x, y);
                if square(p, 3).all(|q| !self.on_belt(q) && !self.occupied.contains(&q)) {
                    slots.push(p);
                }
            }
        }
        slots
    }
}

fn contacts() -> impl Iterator<Item = Contact> {
    [N, E, S, W].into_iter().flat_map(|dir| {
        (-1..=1).map(move |offset| {
            let edge = P(0, 0).step((dir + 1) % 4, offset);
            Contact {
                hand: edge.step(dir, 2),
                outer: edge.step(dir, 3),
                dir,
            }
        })
    })
}

pub(super) fn layouts() -> &'static [Loop] {
    static ALL: OnceLock<Vec<Loop>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut all = Vec::new();
        for from in contacts() {
            for to in contacts() {
                let Some(transfer) = (0..4).find(|&d| from.outer.step(d, 2) == to.outer) else {
                    continue;
                };
                for supply in contacts() {
                    for dir in [N, E, S, W] {
                        let release = Contact {
                            hand: from.outer.step(dir, 1),
                            outer: from.outer.step(dir, 2),
                            dir,
                        };
                        let pose = Loop {
                            from,
                            to,
                            supply,
                            release,
                            transfer,
                        };
                        if pose.row(1, 0).is_some() {
                            all.push(pose);
                        }
                    }
                }
            }
        }
        all
    })
}
