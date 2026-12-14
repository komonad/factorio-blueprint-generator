//! Reprice eligible beacon sites without changing the production cell's
//! footprint. A remote band can be shared after global placement.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Window<'a> {
    pub board: &'a Board,
    pub size: P,
    pub offset: P,
    pub share: bool,
}

impl Window<'_> {
    fn internal(&self, p: P, lo: P, hi: P) -> bool {
        let y = p.1 - self.offset.1;
        !self.share || (y > lo.1 && y + 1 < hi.1)
    }

    fn costs(&self, block: &Block, variant: usize) -> BTreeMap<P, f64> {
        let c = &block.cell;
        let (lo, hi) = c.board.bounds();
        let mode = (variant - 1) % 8;
        let mut result = BTreeMap::new();
        for x in 2..self.size.0 - 2 {
            for y in 1..self.size.1 - 1 {
                let pos = P(x, y);
                if square(pos, 3)
                    .any(|q| self.board.get(q).is_some() || self.board.reserved.contains(&q))
                {
                    continue;
                }
                let r = pos - self.offset;
                let dx = (2 * x + 1 - self.size.0) as f64 / self.size.0 as f64;
                let dy = (2 * y + 1 - self.size.1) as f64 / self.size.1 as f64;
                let edge = dx.abs().max(dy.abs());
                let outer = if self.internal(pos, lo, hi) { 0. } else { 1. };
                let reach = |p: P| 1. / (1. + (pos.distance(p) - 2).max(0) as f64 / 4.);
                let pressure = c
                    .inputs
                    .iter()
                    .enumerate()
                    .map(|(i, flow)| {
                        let w = if block.full.contains(&i) { 1. } else { 0.5 };
                        w * flow.rate * reach(flow.pin.shift(self.offset).before())
                            / data().belt_rate(&flow.name)
                    })
                    .sum::<f64>();
                let periphery = dx.max(0.);
                let west = (-dx).max(0.);
                let alignment =
                    (i32::from(r.0.rem_euclid(3) != 0) + i32::from(r.1.rem_euclid(3) != 0)) as f64;
                let bias = match mode {
                    0 => pressure + 0.35 * outer,
                    1 => dx * dx + dy * dy,
                    2 => 1. - edge,
                    3 => 0.45 * alignment + 0.30 * outer,
                    4 => west * (1. + dy) + 0.15 * outer,
                    5 => west * (1. - dy) + 0.15 * outer,
                    6 => pressure + 0.5 * periphery,
                    _ => 0.,
                };
                // Reserve loss is expensive relative to a tower. Positive site
                // costs keep redundant anchors unattractive in every orientation.
                let unit = if mode == 7 { 0.065 } else { 0.5 + 0.45 * bias };
                result.insert(pos, unit - 1.);
            }
        }
        result
    }

    pub(super) fn choose(
        &self,
        plan: &Plan,
        block: &Block,
        initial: &Board,
        variant: usize,
    ) -> Vec<P> {
        let c = &block.cell;
        let (lo, hi) = c.board.bounds();
        let inside = |p: P| self.internal(p, lo, hi);
        let bounds = |points: &[P]| {
            let mut a = lo;
            let mut z = hi;
            for &p in points.iter().filter(|&&p| inside(p)) {
                let q = p - self.offset;
                a = P(a.0.min(q.0 - 1), a.1.min(q.1 - 1));
                z = P(z.0.max(q.0 + 2), z.1.max(q.1 + 2));
            }
            (a, z)
        };
        let mut best = initial
            .entities
            .iter()
            .filter(|e| e.name == BEACON)
            .map(|e| e.pos)
            .collect::<Vec<_>>();
        if variant != 0 {
            let anchors = best.iter().copied().collect::<BTreeSet<_>>();
            let costs = self.costs(block, variant);
            let reserve = if self.share { 0.09 } else { 0.03 };
            if let Some(pts) = crate::towers::local(
                self.board,
                self.size,
                plan,
                c,
                self.offset,
                reserve,
                variant,
                &costs,
                &anchors,
            ) {
                if bounds(&pts) == bounds(&best) {
                    best = pts;
                }
            }
        }
        best.into_iter()
            .filter(|&p| inside(p))
            .map(|p| p - self.offset)
            .collect()
    }
}
