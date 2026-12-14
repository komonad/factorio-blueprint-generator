//! A straight, single-material pickup belt can feed a second row through
//! its unused end. The first segment carries the sum of both demands.

use super::{Flow, Hubs, Pin, Shipment, TURBO};

impl Hubs<'_> {
    pub(super) fn through(
        &mut self,
        flow: &Flow,
        [a, b]: [usize; 2],
        ships: &mut [Shipment],
    ) -> bool {
        if !self
            .b
            .ports
            .iter()
            .any(|(_, k, out)| !out && k == &flow.name)
        {
            return false;
        }
        let track = |p: Pin| {
            self.b.get(p.p).is_some_and(|e| {
                e.name == TURBO
                    && e.d == p.d
                    && e.cargo.len() == 1
                    && e.cargo[0] == flow.name
                    && e.attrs.get("control_behavior").is_none()
            })
        };
        if !track(ships[a].end)
            || !track(ships[b].end)
            || ships
                .iter()
                .filter(|s| s.z == ships[a].z || s.z == ships[b].z)
                .count()
                != 2
        {
            return false;
        }
        let mut best = None;
        for (head, next) in [(a, b), (b, a)] {
            let end = ships[head].end;
            let mut tail = end;
            while track(Pin::new(tail.next(), tail.d)) {
                tail.p = tail.next();
            }
            let gap = tail.next();
            let destination = ships[next].end.before();
            if !self.b.reserved.contains(&gap)
                || self.b.occ.contains_key(&gap)
                || gap != destination && self.guard.contains(&gap)
            {
                continue;
            }
            let root = flow.pin.next();
            let length = root.distance(end.before()) + gap.distance(destination);
            // Half the pairwise Manhattan distance is the three-terminal
            // rectilinear tree length. A fork also needs a body and approaches.
            let bound = (root.distance(end.before())
                + root.distance(destination)
                + end.before().distance(destination))
                / 2;
            if length <= bound + 3 && best.as_ref().is_none_or(|(l, _, _, _)| length < *l) {
                best = Some((length, head, next, tail));
            }
        }
        let Some((_, head, next, tail)) = best else {
            return false;
        };
        self.b.reserved.remove(&tail.next());
        self.guard.insert(tail.next());
        ships[head].q = flow.rate;
        ships[head].start = flow.pin;
        ships[next].start = tail;
        true
    }
}
