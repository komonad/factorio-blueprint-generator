//! Two facing rectangles admit a band of arm centers. Arm endpoints may
//! reach into a building, so a long arm can bridge a two- or three-tile gap.
use super::*;
use std::collections::BTreeMap;

impl Body {
    /// Signed coordinate of the outermost occupied tile along d.
    pub(super) fn face(self, d: u8) -> i32 {
        match d % 4 {
            N => -self.lo.1,
            E => self.hi.0,
            S => self.hi.1,
            _ => -self.lo.0,
        }
    }

    pub(super) fn beside(self, d: u8, gap: i32, from: i32, side: i32) -> Self {
        let a = P::default()
            .step(d, self.face(d) + gap + 1)
            .step(d + 1, from);
        let b = a.step(d, side - 1).step(d + 1, side - 1);
        Self::new(P(a.0.min(b.0), a.1.min(b.1)), side)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Band {
    pub dir: u8,
    pub long: bool,
    pub count: usize,
    first: i32,
    last: i32,
    low: i32,
    high: i32,
}

impl Band {
    fn sites(self) -> impl Iterator<Item = P> {
        (self.first..=self.last).flat_map(move |x| {
            let p = P::default().step(self.dir, x);
            (self.low..=self.high).map(move |y| p.step(self.dir + 1, y))
        })
    }
}

impl Link {
    pub(super) fn contact(self, src: Body, dst: Body) -> Option<Band> {
        for dir in 0..4 {
            let a = src.face(dir);
            let b = -dst.face(dir + 2);
            let gap = b - a - 1;
            if gap < 1 {
                continue;
            }
            if gap > 3 {
                return None;
            }
            let low = -src.face(dir + 3).min(dst.face(dir + 3));
            let high = src.face(dir + 1).min(dst.face(dir + 1));
            let long = gap != 1 || self.short.is_none();
            let count = if long { self.long? } else { self.short? };
            let reach = if long { 2 } else { 1 };
            // Both endpoints must be inside their assigned machine and the
            // pivot must lie in the intervening open strip.
            let first = (a + 1).max(-src.face(dir + 2) + reach).max(b - reach);
            let last = (b - 1).min(a + reach).min(dst.face(dir) - reach);
            if high < low || last < first || ((high - low + 1) * (last - first + 1)) < count as i32
            {
                return None;
            }
            return Some(Band {
                dir,
                long,
                count,
                first,
                last,
                low,
                high,
            });
        }
        None
    }
}

// Each pad belongs to one edge. Moving a tentative claim is necessary at
// perpendicular crossings where another edge may have only that one site.
fn claim(
    edge: usize,
    choices: &[Vec<usize>],
    owner: &mut [Option<usize>],
    seen: &mut [bool],
) -> bool {
    if std::mem::replace(&mut seen[edge], true) {
        return false;
    }
    for &site in &choices[edge] {
        if owner[site].is_none() {
            owner[site] = Some(edge);
            return true;
        }
    }
    for &site in &choices[edge] {
        if let Some(other) = owner[site] {
            if claim(other, choices, owner, seen) {
                owner[site] = Some(edge);
                return true;
            }
        }
    }
    false
}

impl Graph {
    pub(super) fn assign(&self, boxes: &[Body]) -> Option<(Pose, Vec<P>)> {
        let centers = boxes.iter().map(|b| b.center()).collect::<Vec<_>>();
        let mut sockets = BTreeSet::new();
        for (i, m) in self.machines.iter().enumerate() {
            for p in m.rotations.iter().flatten().flatten() {
                sockets.insert(centers[i] + *p);
            }
        }
        let mut map = BTreeMap::new();
        let mut sites = Vec::new();
        let mut choices = Vec::new();
        let mut bands = Vec::new();
        for &link in &self.links {
            let band = link.contact(boxes[link.src], boxes[link.dst])?;
            let mut available = Vec::new();
            for p in band.sites() {
                if boxes.iter().any(|b| b.contains(p)) {
                    continue;
                }
                available.push(*map.entry(p).or_insert_with(|| {
                    sites.push(p);
                    sites.len() - 1
                }));
            }
            if available.len() < band.count {
                return None;
            }
            available.sort_by_key(|&i| {
                let p = sites[i];
                (
                    sockets.contains(&p),
                    p.square(centers[link.src]) + p.square(centers[link.dst]),
                )
            });
            choices.push(available);
            bands.push(band);
        }
        let mut owner = vec![None; sites.len()];
        let mut seen = vec![false; bands.len()];
        for (i, band) in bands.iter().enumerate() {
            for _ in 0..band.count {
                seen.fill(false);
                if !claim(i, &choices, &mut owner, &mut seen) {
                    return None;
                }
            }
        }
        let active = sites
            .iter()
            .enumerate()
            .filter_map(|(i, &p)| owner[i].is_some().then_some(p))
            .collect();
        let mut transfers = Vec::with_capacity(bands.len());
        for (edge, band) in bands.into_iter().enumerate() {
            let mut pads = choices[edge]
                .iter()
                .filter(|&&i| owner[i] == Some(edge))
                .map(|&i| sites[i])
                .collect::<Vec<_>>();
            debug_assert_eq!(pads.len(), band.count);
            for &i in &choices[edge] {
                if owner[i].is_none() {
                    owner[i] = Some(edge);
                    pads.push(sites[i]);
                }
            }
            transfers.push(Transfer {
                edge,
                direction: band.dir,
                long: band.long,
                pads,
            });
        }
        Some((Pose { centers, transfers }, active))
    }
}
