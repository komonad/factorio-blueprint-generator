//! A mixed input belt can serve two halves of a row from an interior splitter.
//! Both outputs retain both materials. Only pickup-only dead ends may reverse.
use super::*;

pub(super) struct Branch {
    tap: P,
    tier: BeltTier,
    feeds: [(usize, Pin); 2],
    reversed: Vec<P>,
    forward: u8,
    toward: u8,
}

impl Branch {
    fn splitter(&self) -> [P; 2] {
        let left = self.tap.step(self.toward, 1);
        [left, left.step(self.forward, 1)]
    }

    pub(super) fn install(self, draft: &mut Draft) -> bool {
        let b = &mut draft.b;
        let halves = self.splitter();
        if [self.tap, halves[0], halves[1]]
            .iter()
            .any(|p| b.get(*p).is_some())
            || self
                .feeds
                .iter()
                .any(|(_, pin)| b.get(pin.before()).is_some())
        {
            return false;
        }
        let anchor = P(halves[0].0.max(halves[1].0), halves[0].1.max(halves[1].1));
        if b.add(self.tier.splitter, anchor, self.toward, json!({}))
            .is_err()
        {
            return false;
        }
        b.add(self.tier.ground, self.tap, self.toward, json!({}))
            .expect("free tap");
        for (index, pin) in self.feeds {
            let flow = &mut draft.links[index];
            flow.to = pin;
            b.tag(self.tap, &flow.item);
            b.tag(anchor, &flow.item);
        }
        for p in &self.reversed {
            b.entities[b.occ[p]].d = self.forward ^ 2;
        }
        b.reserved.insert(self.reversed[0].step(self.forward, -1));
        true
    }
}

impl Survey<'_> {
    pub(super) fn branch(&self, p: P, ids: [usize; 2]) -> Option<Branch> {
        let b = &self.draft.b;
        let trunk = b.get(p)?;
        let tier = BeltTier::by_name(&trunk.name)?;
        let d = trunk.d;
        let links = ids.map(|i| &self.draft.links[i]);
        if links[0].to.d != (links[1].to.d ^ 2)
            || links[0].to.d % 2 == d % 2
            || links[0].item == links[1].item
            || links.iter().any(|l| {
                l.from.next() == p
                    || l.item.contains('|')
                    || l.rate * 2. > data().belt_rate(&l.item) + EPS
            })
            || !self.free(p.step(d, -1))
        {
            return None;
        }
        let mut row = Vec::new();
        let mut pickups = Vec::new();
        let mut toward = None;
        let mut q = p;
        while let Some(e) = b.get(q) {
            if e.name != tier.ground
                || e.d != d
                || self.protected.contains(&q)
                || e.attrs.get("control_behavior").is_some()
                || q != p && self.incoming.contains_key(&q)
                || DIRS
                    .into_iter()
                    .any(|v| (q == p || v != d) && access::feeds(b, q.step(v, -1), v))
            {
                return None;
            }
            for side in DIRS {
                for reach in 1..=2 {
                    let Some(hand) = b.get(q.step(side, reach)) else {
                        continue;
                    };
                    if !hand.name.ends_with("inserter")
                        || (hand.name == crate::inserters::LONG) != (reach == 2)
                        || hand.d % 2 != side % 2
                    {
                        continue;
                    }
                    if hand.d == side || side % 2 == d % 2 || toward.is_some_and(|v| side != v) {
                        return None;
                    }
                    toward = Some(side);
                    pickups.push(row.len());
                }
            }
            row.push(q);
            q = q.step(d, 1);
        }
        let toward = toward?;
        if pickups.len() < 4
            || self
                .draft
                .links
                .iter()
                .any(|l| row.contains(&l.from.p) || l.from.next() == p.step(d, -1))
        {
            return None;
        }
        let old = links
            .iter()
            .map(|l| l.from.next().distance(l.to.before()))
            .sum::<i32>();
        let mut best = None;
        for k in 1..row.len() - 1 {
            let count = pickups.partition_point(|&i| i <= k);
            if count == 0 || count == pickups.len() {
                continue;
            }
            let tap = row[k].step(toward, -2);
            if !self.free(tap)
                || !self.free(tap.step(toward, 1))
                || !self.free(row[k + 1].step(toward, -1))
                || access::feeds(b, tap.step(toward, -1), toward)
                || self
                    .draft
                    .links
                    .iter()
                    .any(|l| l.from.next() == tap || l.to.before() == tap)
            {
                continue;
            }
            for order in [ids, [ids[1], ids[0]]] {
                let feeds = [
                    (order[0], Pin::new(tap, d)),
                    (order[1], Pin::new(tap, d ^ 2)),
                ];
                if !feeds.iter().all(|&(i, z)| self.port(i, z)) {
                    continue;
                }
                let mut length = 0;
                let mut longest = 0;
                for (i, z) in feeds {
                    let a = self.draft.links[i].from;
                    let distance = a.next().distance(z.before());
                    length += distance;
                    longest = longest.max(distance);
                }
                // Pay for the tap and two splitter tiles before comparing wire length.
                if length + 3 >= old {
                    continue;
                }
                let rank = (length, (2 * count).abs_diff(pickups.len()), longest, k);
                if best.as_ref().is_none_or(|(score, _)| rank < *score) {
                    best = Some((
                        rank,
                        Branch {
                            tap,
                            tier,
                            feeds,
                            reversed: row[..=k].to_vec(),
                            forward: d,
                            toward,
                        },
                    ));
                }
            }
        }
        best.map(|(_, b)| b)
    }
}
