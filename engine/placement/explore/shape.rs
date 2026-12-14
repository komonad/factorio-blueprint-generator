//! Estimate strip count before annealing. Multi-strip production cores
//! consume their horizontal interval once in each strip they cross.

use super::{strips, Graph, Job};

pub(super) struct Shape {
    pitch: f64,
    area: f64,
    demand: f64,
    widest: i32,
    gap: i32,
    least: usize,
    limit: usize,
}

impl Shape {
    pub(super) fn measure(g: &Graph, gap: i32, aisle: i32) -> Self {
        let mut dims = g
            .blocks
            .iter()
            .filter(|c| !matches!(c.kind, "goal" | "fork" | "join"))
            .map(strips::core)
            .collect::<Vec<_>>();
        dims.sort_unstable_by_key(|d| d.height);
        let n = dims.len();
        let pitch = if n == 0 {
            1.
        } else {
            f64::from(dims[n / 2].height + dims[(n - 1) / 2].height) * 0.5 + 3.
        };
        let span = |h: i32| {
            if h > 11 {
                (h + 2 * aisle + 7) / (8 + aisle)
            } else {
                1
            }
        };
        Self {
            pitch,
            gap,
            area: dims
                .iter()
                .map(|d| f64::from(d.width + gap) * pitch.max(f64::from(d.height + 3)))
                .sum(),
            demand: dims
                .iter()
                .map(|d| f64::from(d.width + gap) * f64::from(span(d.height)))
                .sum(),
            widest: dims.iter().map(|d| d.width).max().unwrap_or(1),
            least: dims.last().map_or(1, |d| span(d.height) as usize),
            limit: n.max(1),
        }
    }

    pub(super) fn outline(&self, job: &Job, border: i32, aspect: f64, tall: bool) -> usize {
        let aspect = job
            .constraints
            .get("max_aspect_ratio")
            .and_then(serde_json::Value::as_f64)
            .map_or(aspect, |v| v.min(aspect));
        let mut rows = (self.area / (self.pitch * self.pitch * aspect))
            .sqrt()
            .round_ties_even() as usize;
        if let Some(h) = job.max_interface {
            rows = rows.min((f64::from(h - 2 * border + 3) / self.pitch).floor().max(1.) as usize);
        }
        if let Some(w) = job.max_depth {
            let demand = if tall {
                self.demand
            } else {
                self.area / self.pitch
            };
            rows = rows.max((demand / f64::from(w)).ceil() as usize);
        }
        rows.max(1).min(self.limit)
    }

    pub(super) fn counts(&self, job: &Job, border: i32, ideal: Option<usize>) -> Vec<usize> {
        let predicted = |n: usize| {
            let width = (self.demand / n as f64 - f64::from(self.gap))
                .ceil()
                .max(f64::from(self.widest))
                + f64::from(2 * border + 2);
            let height = n as f64 * self.pitch + f64::from(2 * border - 3);
            let overflow = job
                .max_interface
                .map_or(0., |h| (height - f64::from(h)).max(0.) * width)
                + job
                    .max_depth
                    .map_or(0., |w| (width - f64::from(w)).max(0.) * height);
            width * height
                + 4. * overflow
                + ideal.map_or(0., |r| n.abs_diff(r) as f64 * self.pitch * 0.5)
        };
        let mut counts: Vec<_> = (self.least..=self.limit.max(self.least)).collect();
        counts.sort_by(|&a, &b| predicted(a).total_cmp(&predicted(b)));
        counts
    }

    pub(super) fn ranked(&self, job: &Job, border: i32, aspect: f64, trial: usize) -> usize {
        let rows = self.outline(job, border, aspect, true);
        if super::prefers(job, "area") || super::prefers(job, "occupancy") {
            let choices = self.counts(job, border, Some(rows));
            choices[trial % shortlist(job, &choices).len()]
        } else {
            rows.max(self.least)
        }
    }
}

pub(super) fn shortlist<'a>(job: &Job, counts: &'a [usize]) -> &'a [usize] {
    let n = if job.max_interface.is_some() || job.max_depth.is_some() {
        3
    } else {
        7
    };
    &counts[..counts.len().min(n)]
}
