//! A compression loop draws selected ingredients from the mixed belt. A
//! second arm brings reclaimed ingredients back from its recycler's chest.

use super::{Answer, Bank, Board, Job, Rates, BIN, BULK, E, EPS, N, P, RECYCLER, S, W};
use crate::board::{modules, Entity};
use crate::inserters::{hand_capacity, throughput};
use crate::linear::{decimal, scalar};
use serde_json::json;

struct Loop {
    fresh: Rates,
    pickups: i32,
    pocket: bool,
    recipe: String,
    output: String,
    reverse: String,
    machine: String,
    assembly: usize,
    recovery: usize,
    capacity: f64,
}

pub(super) struct Layout {
    bank: Bank,
    stage: Option<Loop>,
}

fn setup(job: &Job, key: &str, tool: &str, rate: f64) -> Option<(usize, f64)> {
    if job.buildings.get(key).is_some_and(|fixed| fixed != tool)
        || job.productivity_modules.get(key).is_some_and(|&n| n > 0)
        || job
            .equipment
            .get(key)
            .is_some_and(|options| !options.get(tool).is_some_and(|v| v.contains(&0)))
    {
        return None;
    }
    let db = job.rules();
    let m = &db.machines[tool];
    let fixed = job.speed_override(key);
    (0..=m.slots).find_map(|n| {
        if fixed.is_some_and(|v| v != n) {
            return None;
        }
        let speed =
            m.speed * job.quality.machines.multiplier(db) * job.modules.speed_factor(db, 0, n, 0.);
        let capacity = speed / db.recipes[key].time;
        (capacity * job.utilization.min(0.75) + EPS >= rate).then_some((n, capacity))
    })
}

impl Loop {
    fn candidates(rates: &Rates, job: &Job, stacked: bool) -> Vec<Self> {
        let db = job.rules();
        let site = Some(job.surface.as_str());
        let (swing, single) = job.quality.build(job.modules, || {
            let swing = throughput(BULK, "direct") / hand_capacity(BULK) as f64;
            (swing, throughput(BULK, "feed-running-single"))
        });
        let duty = job.utilization.min(0.75);
        let occupied = rates
            .iter()
            .map(|(k, q)| q / db.stack(k).min(4) as f64)
            .sum::<f64>();
        let free = (db.belts["turbo"].speed * 480. - occupied).max(0.);
        let mut loops = vec![];
        for (name, op) in &db.recipes {
            let [(output, made)] = &op.outputs[..] else {
                continue;
            };
            let mixed = op.inputs.len() > 1;
            // A bulk arm can exclude at most five simultaneous item types.
            if op.inputs.is_empty()
                || (mixed && !stacked)
                || op.inputs.len() > 5
                || op
                    .inputs
                    .iter()
                    .any(|(k, _)| rates.get(k).copied().unwrap_or(0.) <= EPS)
                || op.inputs.iter().map(|(_, q)| q).sum::<f64>() <= *made
                || db.is_fluid(output)
                || db.spoil_ticks.contains_key(output)
                || job.recipes.get(output).is_some_and(|key| key != name)
            {
                continue;
            }
            let tools = db.options(op, site);
            if !db.exclusion(op, site, false, &tools).is_empty() {
                continue;
            }
            let reverse = format!("{output}-recycling");
            let Some(back) = db.recipes.get(&reverse) else {
                continue;
            };
            if back.outputs.is_empty()
                || back
                    .outputs
                    .iter()
                    .any(|(out, _)| !op.inputs.iter().any(|(k, _)| k == out))
            {
                continue;
            }
            let reverse_tools = db.options(back, site);
            if !matches!(&back.inputs[..], [(k, v)] if k == output && *v == 1.)
                || !reverse_tools.contains(&RECYCLER)
                || !db
                    .exclusion_with_recovery(back, site, true, &reverse_tools, true)
                    .is_empty()
            {
                continue;
            }
            let bonus = |recipe: &str, tool: &str| {
                let tech = db.bonus.get(recipe).map_or(0., |(key, n)| {
                    *n * job.levels.get(key).copied().unwrap_or_default() as f64
                });
                decimal(1. + (tech + db.machines[tool].prod).min(db.recipes[recipe].limit))
            };
            let bonus_back = bonus(&reverse, RECYCLER);
            let reclaim = back
                .outputs
                .iter()
                .map(|(k, q)| (k.clone(), scalar(&back.output(k, *q, &bonus_back))))
                .collect::<Rates>();
            let return_moves = reclaim
                .values()
                .map(|q| (q.ceil() / hand_capacity(BULK) as f64).ceil())
                .sum::<f64>();
            for tool in tools {
                let m = &db.machines[tool];
                if m.size != 3 || m.automatic || m.burner.is_some() || m.planning_only {
                    continue;
                }
                let product = scalar(&op.output(output, *made, &bonus(name, tool)));
                // Net feed excludes everything carried back from the return
                // chest. Every product still traverses the recycler.
                let mut fresh = Rates::new();
                let mut supply = f64::INFINITY;
                let mut swings = 0.;
                for (input, qty) in &op.inputs {
                    let net = qty - product * reclaim.get(input).copied().unwrap_or(0.);
                    if net <= EPS {
                        supply = 0.;
                        break;
                    }
                    let rate = rates[input];
                    supply = supply.min(rate / net);
                    // The other items occupy at least their fully stacked
                    // positions. Their remaining space bounds partial stacks.
                    let occupied = rate / db.stack(input).min(4) as f64;
                    let space = if stacked { occupied } else { occupied + free };
                    let stack = (rate / space).max(1.);
                    swings += net / (swing * stack).min(single);
                    fresh.insert(input.clone(), net);
                }
                if supply <= EPS || product <= 0. {
                    continue;
                }
                let pickups = if mixed { 3 } else { 2 };
                let incoming = pickups as f64 / swings;
                let returning = swing / return_moves.max(1.) / product;
                let capacity = incoming.min(returning);
                // Multiple ingredients must all be present in the same
                // machine. Leave pickup slack for random arrival order.
                let runs = if mixed {
                    supply.min(capacity) * duty
                } else if supply <= capacity * duty + EPS {
                    supply
                } else {
                    continue;
                };
                let count = runs * product;
                let Some((assembly, forming)) = setup(job, name, tool, runs) else {
                    continue;
                };
                let Some((recovery, breaking)) = setup(job, &reverse, RECYCLER, count) else {
                    continue;
                };
                let limit = forming.min(breaking / product).min(capacity);
                for q in fresh.values_mut() {
                    *q *= runs;
                }
                loops.push(Self {
                    fresh,
                    pickups,
                    pocket: mixed && job.beacons,
                    recipe: name.clone(),
                    output: output.clone(),
                    reverse: reverse.clone(),
                    machine: tool.into(),
                    assembly,
                    recovery,
                    capacity: limit / runs,
                });
            }
        }
        loops
    }

    fn build(&self, b: &mut Board, p: P) -> Answer<()> {
        let shift = self.pickups - 2;
        let q = p + P(shift, 0);
        for (tool, recipe, pos, slots) in [
            (self.machine.as_str(), &self.recipe, P(1, 2), self.assembly),
            (RECYCLER, &self.reverse, P(5, 4), self.recovery),
        ] {
            let attrs = if slots == 0 {
                json!({})
            } else {
                json!({"items":modules(0,slots,4)})
            };
            let mut e = Entity::new(tool, q + pos, N, attrs);
            e.recipe = recipe.clone();
            if tool == RECYCLER {
                e.cargo.extend(self.fresh.keys().cloned());
            } else {
                e.cargo.push(self.output.clone());
            }
            b.insert(e)?;
        }
        let chest = b.add(BIN, q + P(4, 1), N, json!({}))?;
        b.add(BULK, q + P(3, 1), E, json!({}))?;
        b.add(BULK, q + P(3, 2), W, json!({}))?;
        b.tag(q + P(3, 2), &self.output);
        for k in self.fresh.keys() {
            b.tag(q + P(4, 1), k);
            b.tag(q + P(3, 1), k);
        }
        // Suppress only the ingredients waiting in the return chest. A
        // missing ingredient can still enter from the moving belt.
        let mixed = self.fresh.len() > 1;
        for x in 1..=self.pickups {
            let pos = p + P(x, 0);
            let attrs = if mixed {
                json!({"use_filters":true,"filter_mode":"blacklist",
                "control_behavior":{"circuit_set_filters":true}})
            } else {
                json!({})
            };
            let id = b.add(BULK, pos, N, attrs)?;
            if mixed {
                b.wire(chest, id, 1);
            }
            for k in self.fresh.keys() {
                b.tag(pos, k);
            }
        }
        Ok(())
    }
}

impl Layout {
    fn offset(&self) -> i32 {
        self.stage.as_ref().map_or(0, |stage| {
            stage.pickups
                + if self.bank.pairs % 2 == 1 && self.bank.gaps == 0 {
                    2
                } else {
                    4
                }
        })
    }

    pub(super) fn size(&self) -> P {
        self.bank.size() + P(self.offset(), 0)
    }

    // Each pair or compression loop has two machines. A gated pair wires
    // its two chests and each belt hand in a chain.
    fn score(&self) -> (usize, usize, i32, usize, usize) {
        let n = self.bank.pairs as usize;
        let arms = self.bank.arms as usize;
        let unit = usize::from(self.stage.is_some());
        let extra = self.stage.as_ref().map_or(0, |s| s.assembly + s.recovery);
        let hands = self.stage.as_ref().map_or(0, |s| s.pickups as usize);
        let wires = self
            .stage
            .as_ref()
            .map_or(0, |s| if s.fresh.len() > 1 { hands } else { 0 });
        (
            n + unit,
            n * (arms + 1) + wires,
            self.size().0,
            n * (arms + 2) + 2 * unit + hands,
            n * self.bank.slots.iter().sum::<usize>() + extra,
        )
    }

    pub(super) fn plan(rates: &Rates, job: &Job, stacked: bool) -> Answer<Self> {
        let mut best = Self {
            bank: Bank::plan(rates, job)?,
            stage: None,
        };
        if rates.len() < 2 || best.bank.pairs < 2 {
            return Ok(best);
        }
        let width = best.size().0;
        for stage in Loop::candidates(rates, job, stacked) {
            let mut rest = rates.clone();
            for (k, q) in &stage.fresh {
                *rest.get_mut(k).unwrap() -= q;
            }
            rest.retain(|_, q| *q > EPS);
            let Ok(bank) = Bank::plan(&rest, job) else {
                continue;
            };
            let candidate = Self {
                bank,
                stage: Some(stage),
            };
            let score = candidate.score();
            let limit = |v: &Self| v.stage.as_ref().map_or(f64::INFINITY, |s| s.capacity);
            if candidate.size().0 <= width
                && (score < best.score()
                    || score == best.score() && limit(&candidate) > limit(&best))
            {
                best = candidate;
            }
        }
        Ok(best)
    }

    pub(super) fn build(&self, b: &mut Board, start: P, rates: &Rates) -> Answer<()> {
        let stage = self.stage.is_some();
        let mut belt = |x, y, d| -> Answer<()> {
            let p = start + P(x, y);
            b.belt(p, d)?;
            for (k, &q) in rates {
                if q > 0. {
                    b.tag(p, k);
                }
            }
            Ok(())
        };
        let corner = self.stage.as_ref().map_or(0, |unit| unit.pickups + 1);
        if stage {
            belt(0, 0, N)?;
            for x in 0..=corner {
                belt(x, -1, if x == corner { S } else { E })?;
            }
        }
        for x in corner..self.size().0 {
            belt(x, 0, E)?;
        }
        if let Some(unit) = &self.stage {
            unit.build(b, start)?;
            if unit.pocket {
                b.beacon(start + P(self.offset() - 2, -3))?;
            }
        }
        // The unpaired bank occupies the top side above the return chest.
        self.bank.towers(b, start + P(self.offset(), 0))?;
        let odd = i32::from(stage && self.bank.pairs % 2 == 1 && self.bank.gaps == 0);
        for i in 0..self.bank.pairs {
            let x = self.offset() + self.bank.column((i + odd) / 2);
            self.bank.pair(b, start + P(x, 0), i % 2 == 0, rates)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::data;

    fn blended_feed() -> Rates {
        Rates::from([
            ("processing-unit".into(), 7.),
            ("steel-plate".into(), 14.),
            ("iron-gear-wheel".into(), 50.),
            ("concrete".into(), 20.),
            ("advanced-circuit".into(), 10.),
            ("solid-fuel".into(), 24.),
            ("low-density-structure".into(), 3.),
            ("ice".into(), 12.),
            ("stone".into(), 12.),
        ])
    }

    #[test]
    fn mixed_loops_require_available_ingredients_and_full_stacks() -> Answer<()> {
        let job = Job::parse(r#"{"surface":"fulgora"}"#)?;
        let mut rates = blended_feed();
        assert!(Loop::candidates(&rates, &job, false)
            .iter()
            .all(|u| u.fresh.len() == 1));
        let variants = Loop::candidates(&rates, &job, true);
        for name in ["recycler", "roboport", "centrifuge"] {
            assert!(variants.iter().any(|u| u.recipe == name), "{name}");
        }
        rates.remove("processing-unit");
        assert!(Loop::candidates(&rates, &job, true)
            .iter()
            .all(|u| u.recipe != "recycler"));
        Ok(())
    }

    #[test]
    fn mixed_loop_returns_displace_fresh_feed_and_block_only_matching_pickups() -> Answer<()> {
        let job = Job::parse(r#"{"surface":"fulgora"}"#)?;
        let rates = blended_feed();
        let direct = Bank::plan(&rates, &job)?;
        let layout = Layout::plan(&rates, &job, true)?;
        assert!(layout.size().0 < direct.size().0);
        let stage = layout.stage.as_ref().unwrap();
        assert_eq!(stage.recipe, "recycler");
        assert_eq!(stage.fresh.len(), 4);
        let cycles = stage.fresh["iron-gear-wheel"] / 30.;
        for (k, amount) in [
            ("steel-plate", 15.),
            ("processing-unit", 4.5),
            ("concrete", 15.),
        ] {
            assert!((stage.fresh[k] - cycles * amount).abs() < EPS, "{k}");
        }
        let mut board = Board::default();
        let p = P(-11, -17);
        let size = super::super::stacked_build(&mut board, p, &rates, &job)?;
        assert_eq!(size, super::super::stacked_size(&rates, &job)?);
        assert!(board.occ.keys().all(|&q| {
            let offset = q - p;
            (0..size.0).contains(&offset.0) && offset.1.abs() <= size.1 / 2
        }));
        let mut arms = 0;
        for (i, e) in board.entities.iter().enumerate() {
            if e.attrs["filter_mode"] == "blacklist" {
                assert_eq!(e.attrs["control_behavior"]["circuit_set_filters"], true);
                assert!(board.wires.iter().any(|&[a, k, b, l]| b == i + 1
                    && k == 1
                    && l == 1
                    && board.entities[a - 1].name == BIN));
                arms += 1;
            }
        }
        assert_eq!(arms, stage.pickups);
        Ok(())
    }

    #[test]
    fn single_ingredient_loop_fits_inside_the_mixed_bank() -> Answer<()> {
        let job = Job::parse(r#"{"surface":"fulgora","beacons":false}"#)?;
        let r = &data().recipes["scrap-recycling"];
        let rates = r
            .outputs
            .iter()
            .map(|(k, n)| (k.clone(), scalar(&r.output(k, *n, &decimal(192.)))))
            .collect::<Rates>();
        let direct = Bank::plan(&rates, &job)?;
        let layout = Layout::plan(&rates, &job, false)?;
        let stage = layout.stage.as_ref().unwrap();
        assert!(stage.fresh.contains_key("steel-plate"));
        assert_eq!(stage.recipe, "steel-chest");
        assert_eq!((stage.assembly, stage.recovery), (0, 0));
        assert!(layout.size().0 <= direct.size().0);
        assert!(layout.bank.pairs + 1 < direct.pairs);
        let mut board = Board::default();
        let p = P(-21, 8);
        let size = super::super::build(&mut board, p, &rates, &job)?;
        assert_eq!(size, layout.size());
        assert!(board.occ.keys().all(|&q| {
            let offset = q - p;
            (0..size.0).contains(&offset.0) && offset.1.abs() <= size.1 / 2
        }));
        let tail = p + P(size.0 - 1, 0);
        assert!(board
            .entities
            .iter()
            .any(|e| e.name == BULK && e.pos.step(e.d, 1) == tail));
        Ok(())
    }

    #[test]
    fn loop_adapts_to_recipe_machine_and_ingredient_limits() -> Answer<()> {
        let mut job = Job::parse("{}")?;
        job.machine_modules = false;
        let mut rates = Rates::from([("iron-plate".into(), 10.), ("solid-fuel".into(), 3.)]);
        let layout = Layout::plan(&rates, &job, false)?;
        let stage = layout.stage.as_ref().unwrap();
        assert!(stage.fresh.contains_key("iron-plate"));
        assert_eq!(stage.recipe, "iron-chest");
        job.buildings
            .insert("iron-chest".into(), "assembling-machine-2".into());
        assert_eq!(
            Layout::plan(&rates, &job, false)?.stage.unwrap().machine,
            "assembling-machine-2"
        );
        job.recipes
            .insert("iron-chest".into(), "another-source".into());
        assert!(Layout::plan(&rates, &job, false)?
            .stage
            .is_none_or(|u| u.recipe != "iron-chest"));
        job.recipes.clear();
        rates.insert("iron-plate".into(), 80.);
        assert!(Layout::plan(&rates, &job, false)?.stage.is_none());
        Ok(())
    }
}
