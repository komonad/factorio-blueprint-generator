//! Constrain the outline after placing the cores and before committing routes.
//! Horizontal trimming acts on the separation graph, so the actual reduction
//! can be smaller than requested. Recheck the measured outline after each move.

use super::{layout, prefers, sample, screen, Draft, Graph, Job, Plan, Twister};
use crate::board::P;
use serde_json::json;

#[derive(Clone, Copy)]
struct Limits {
    height: i32,
    depth: i32,
    area: i64,
}

impl Limits {
    fn new(job: &Job) -> Self {
        Self {
            height: job.max_interface.unwrap_or(i32::MAX),
            depth: job.max_depth.unwrap_or(i32::MAX),
            area: job
                .constraints
                .get("max_area")
                .and_then(|v| v.as_f64())
                .map_or(i64::MAX, |a| a.floor() as i64),
        }
    }

    fn excess(self, size: P) -> P {
        let height = size.1.min(self.height);
        let depth = i64::from(self.depth).min(self.area / i64::from(height.max(1))) as i32;
        // The placement canvas contains two external columns.
        P((size.0 - 2 - depth).max(0), size.1 - height)
    }
}

/// A draft inside the requested bounds takes precedence over proposals
/// that still depend on trimming an unoccupied perimeter after routing.
pub(super) fn fits(job: &Job, size: P) -> bool {
    Limits::new(job).excess(size) == P(0, 0)
}

fn body(mut job: Job, plan: &Plan, graph: &Graph, trial: usize) -> Option<Draft> {
    let limits = Limits::new(&job);
    let border = job.floor.get("border")?.as_i64()? as i32;
    let gap = job.floor.get("gap")?.as_i64()? as i32;
    let reserve = job.design.get("reserve")?.as_f64()?;
    let mut trim = gap;
    let mut crop = [0, 0, border, 0];
    job.allocation
        .insert("reserve_margin".into(), json!(reserve * 2. / 3.));

    let place = |job: &mut Job, trim: i32, crop: [i32; 4]| {
        job.floor.insert("trim".into(), json!(trim));
        job.floor.insert("crop".into(), json!(crop));
        let mut g = graph.clone();
        let p = layout(job, plan, &mut g, trial).ok()?;
        Some((g, p))
    };
    let (mut g, mut p) = place(&mut job, trim, crop)?;
    let P(dx, dy) = limits.excess(p.size);
    if dx > 0 || dy > 0 {
        trim += dx;
        let mut best = None;
        let sides: &[usize] = if dy == 0 { &[1] } else { &[1, 3] };
        for &edge in sides {
            crop[1] = 0;
            crop[3] = 0;
            crop[edge] = dy;
            let mut cfg = job.clone();
            let Some((next, placed)) = place(&mut cfg, trim, crop) else {
                continue;
            };
            if limits.excess(placed.size) != P(0, 0) || !screen::feasible(&cfg, &placed) {
                continue;
            }
            let (_, ratio) = screen::headroom(&cfg, plan, &next, &placed);
            if ratio + crate::plan::EPS < 1. {
                continue;
            }
            let Ok(score) = screen::score(&cfg, plan, &next, &placed, trial) else {
                continue;
            };
            if best.as_ref().is_none_or(|(v, _)| score < *v) {
                best = Some((score, (cfg, next, placed)));
            }
        }
        (job, g, p) = best?.1;
    } else if !screen::feasible(&job, &p)
        || screen::headroom(&job, plan, &g, &p).1 + crate::plan::EPS < 1.
        || !screen::routable(&job, &p)
    {
        return None;
    }
    Some((job, g, p))
}

pub(super) fn draft(job: &Job, plan: &Plan, trial: usize) -> Option<Draft> {
    if !prefers(job, "area") || sample::aligned(job) {
        return None;
    }
    let explicit = job.constraints.contains_key("max_area")
        || job.max_depth.is_some() && job.max_interface.is_some();
    let limited = job.max_depth.is_some() || job.max_interface.is_some();
    if !(explicit || limited && trial > 0 && trial.is_multiple_of(3)) {
        return None;
    }
    let mut rng = Twister::new(job.seed.wrapping_add(trial as u32));
    let (cfg, g) = sample::fresh(job, plan, trial, trial, &mut rng).ok()?;
    body(cfg, plan, &g, trial)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn area_limits_use_the_remaining_height_and_exclude_both_ports() {
        let job =
            Job::parse(r#"{"spm":600,"constraints":{"max_area":126,"max_interface_width":9}}"#)
                .unwrap();
        let limits = Limits::new(&job);
        assert_eq!(limits.excess(P(16, 9)), P(0, 0));
        assert_eq!(limits.excess(P(17, 11)), P(1, 2));
        assert_eq!(limits.excess(P(17, 8)), P(0, 0));
    }

    #[test]
    fn outline_requires_the_area_and_both_dimensions() {
        let job = Job::parse(
            r#"{"spm":600,"constraints":{"max_area":42,"max_depth":8,"max_interface_width":7}}"#,
        )
        .unwrap();
        assert!(fits(&job, P(8, 7)));
        assert!(fits(&job, P(10, 5)));
        assert!(!fits(&job, P(9, 7)));
        assert!(!fits(&job, P(7, 8)));
        assert!(!fits(&job, P(11, 4)));
    }

    #[test]
    fn independent_depth_bound_can_be_stricter_than_area() {
        let job =
            Job::parse(r#"{"spm":600,"constraints":{"max_area":140,"max_depth":12}}"#).unwrap();
        let limits = Limits::new(&job);
        assert_eq!(limits.excess(P(16, 10)), P(2, 0));
        assert_eq!(limits.excess(P(16, 12)), P(3, 0));
    }
}
