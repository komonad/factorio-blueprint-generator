//! Collect adjacent supply pins before allocating long-distance shipments.

use super::*;

// Equal supply and demand multisets admit one straight shipment per pin.
pub(super) fn independent(sources: &[Flow], sinks: &[Flow]) -> bool {
    if sources.len() != sinks.len() {
        return false;
    }
    let rates = |flows: &[Flow]| {
        let mut v = flows.iter().map(|s| s.rate).collect::<Vec<_>>();
        v.sort_by(f64::total_cmp);
        v
    };
    rates(sources)
        .into_iter()
        .zip(rates(sinks))
        .all(|(a, b)| (a - b).abs() <= EPS)
}

fn cut(sources: &[Flow], target: i32, lane: f64) -> usize {
    let total = sources.iter().map(|v| v.rate).sum::<f64>();
    let mut left = 0.;
    let mut best = None;
    for i in 1..sources.len() {
        left += sources[i - 1].rate;
        let right = total - left;
        let a = sources[i - 1].pin.p.0;
        let b = sources[i].pin.p.0;
        let dist = (target - target.clamp(a.min(b), a.max(b))).abs();
        let key = (
            left.max(right) > lane + EPS,
            dist,
            i.abs_diff(sources.len() / 2),
            i,
        );
        if best.is_none_or(|k| key < k) {
            best = Some(key);
        }
    }
    best.unwrap().3
}

impl Hubs<'_> {
    fn gather_pair(&mut self, k: &str, sources: &[Flow], target: i32) -> Answer<Flow> {
        if let [single] = sources {
            return Ok(single.clone());
        }
        let mid = cut(sources, target, data().belt_rate(k) * 0.5);
        let left = self.gather_pair(k, &sources[..mid], target)?;
        let right = self.gather_pair(k, &sources[mid..], target)?;
        let lanes = left.rate.max(right.rate) <= data().belt_rate(k) * 0.5 + EPS;
        let a = left.pin.next();
        let z = right.pin.next();
        let center = P(target.clamp(a.0.min(z.0), a.0.max(z.0)), (a.1 + z.1) / 2);
        let d = if a.1 == z.1 {
            left.pin.d
        } else if target < center.0 {
            W
        } else {
            E
        };
        let node = self.junction(Pin::new(center, d), [a, z], false, lanes)?;
        for (input, to) in [&left, &right].into_iter().zip(node.pair) {
            self.links.push(Link {
                item: k.into(),
                rate: input.rate,
                from: input.pin,
                to,
            });
        }
        Ok(Flow {
            name: k.into(),
            pin: node.trunk,
            rate: left.rate + right.rate,
        })
    }
    pub(super) fn gather(
        &mut self,
        k: &str,
        mut sources: Vec<Flow>,
        sinks: &[Flow],
    ) -> Answer<Vec<Flow>> {
        if sources.is_empty() || sinks.is_empty() {
            return Ok(sources);
        }
        sources.sort_by_key(|f| (f.pin.p.1, f.pin.p.0));
        let mut targets = sinks.iter().collect::<Vec<_>>();
        targets.sort_by_key(|v| v.pin.p.0);
        let cap = data().belt_rate(k);
        let mut result = Vec::new();
        let mut load = 0.;
        for side in sources.chunk_by(|a, b| a.pin.p.1 == b.pin.p.1) {
            let rate = side.iter().map(|v| v.rate).sum::<f64>();
            let n = ((rate / cap - EPS).ceil().max(1.) as usize).min(side.len());
            for group in side.chunks(side.len().div_ceil(n)) {
                if group.iter().map(|v| v.rate).sum::<f64>() > cap + EPS {
                    result.extend_from_slice(group);
                    continue;
                }
                let half = load + group.iter().map(|v| v.rate).sum::<f64>() / 2.;
                let mut q = 0.;
                let x = targets
                    .iter()
                    .find(|v| {
                        q += v.rate;
                        q >= half
                    })
                    .unwrap_or(targets.last().unwrap())
                    .pin
                    .p
                    .0;
                let trunk = self.gather_pair(k, group, x)?;
                load += trunk.rate;
                result.push(trunk);
            }
        }
        Ok(result)
    }
}
/// An active second input lets either supply cover a temporary deficit on
/// either output. A fork followed by a lane merge would isolate one route.
fn partition(k: &str, sinks: &[Flow]) -> Option<(Vec<usize>, [f64; 2])> {
    let cap = data().belt_rate(k);
    let total = sinks.iter().map(|s| s.rate).sum::<f64>();
    let mut ids: Vec<_> = (0..sinks.len()).collect();
    ids.sort_by_key(|&i| sinks[i].pin.p);
    let mut left = 0.;
    let mut best = None;
    for split in 1..ids.len() {
        left += sinks[ids[split - 1]].rate;
        let right = total - left;
        if left.max(right) > cap + EPS {
            continue;
        }
        let loss = (left - right).abs();
        if best.is_none_or(|(_, d, _)| loss < d) {
            best = Some((split, loss, [left, right]));
        }
    }
    let (i, _, rates) = best?;
    Some((ids[..i].to_vec(), rates))
}

impl Hubs<'_> {
    pub(super) fn exchange(
        &mut self,
        k: &str,
        sources: &mut [Flow],
        sinks: &[Flow],
    ) -> Answer<Option<Vec<Shipment>>> {
        let [a, b] = sources else { return Ok(None) };
        let Some((left, rates)) = partition(k, sinks) else {
            return Ok(None);
        };
        lanes::align(self.b, &mut self.links, [a, b], sinks);
        let p = a.pin.next();
        let q = b.pin.next();
        let mid = P((p.0 + q.0) / 2, (p.1 + q.1) / 2);
        let targets = [0, 1].map(|n| {
            let mut v = sinks
                .iter()
                .enumerate()
                .filter(|(idx, _)| usize::from(!left.contains(idx)) == n)
                .map(|(_, s)| s.pin.before())
                .collect::<Vec<_>>();
            v.sort();
            v[v.len() / 2]
        });
        let node = self.junction(Pin::new(mid, a.pin.d), targets, true, false)?;
        let back = node.close.unwrap();
        self.b.reserved.remove(&back);
        self.guard.insert(back);
        self.guard.insert(back.step(node.d, -1));
        let mut inlets = node.pair;
        if p.distance(inlets[0].before()) + q.distance(inlets[1].before())
            > p.distance(inlets[1].before()) + q.distance(inlets[0].before())
        {
            inlets.swap(0, 1)
        }
        for (v, pin) in sources.iter().zip(inlets) {
            self.links.push(Link {
                from: v.pin,
                to: pin,
                item: k.into(),
                rate: v.rate,
            });
        }
        for (i, src) in sources.iter_mut().enumerate() {
            src.pin = node.pair[i];
            src.rate = rates[i];
        }
        Ok(Some(
            sinks
                .iter()
                .enumerate()
                .map(|(z, end)| {
                    let a = usize::from(!left.contains(&z));
                    Shipment {
                        a,
                        z,
                        q: end.rate,
                        start: sources[a].pin,
                        end: end.pin,
                    }
                })
                .collect(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_routes_require_a_bijection_of_rates() {
        let supply = |q| Flow::new("stone", q, P(0, 0), E);
        let pins = [supply(24.), supply(34.), supply(34.)];
        assert!(independent(&pins, &[supply(34.), supply(34.), supply(24.)]));
        assert!(!independent(
            &pins,
            &[supply(34.), supply(29.), supply(29.)]
        ));
        assert!(!independent(&pins, &[supply(58.), supply(34.)]));
    }

    #[test]
    fn supply_cut_prefers_two_lanes_then_the_nearest_gap() {
        let sources = [0, 1, 2, 3].map(|x| Flow::new("stone", 45., P(x, 0), N));
        assert_eq!(cut(&sources, 5, 120.), 2);
        assert_eq!(cut(&sources, 5, 140.), 3);
        assert_eq!(cut(&sources, -3, 140.), 1);
    }
}
