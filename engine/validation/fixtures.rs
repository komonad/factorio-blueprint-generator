//! Matched pairs of cable and circuit machines isolate transfer costs. Each
//! timing window excludes both production snapshots. Profiling runs do not
//! contribute to whole-update statistics.
use super::{benchmark, data, digest, lab::config_path, near, num, timing, Lab, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;

const PROBE: &str = include_str!("lua/fixtures.lua");

#[derive(Deserialize)]
#[serde(default)]
struct Config {
    methods: Vec<String>,
    job: String,
    fresh: bool,
    side: usize,
    start: u64,
    ticks: usize,
    repeats: usize,
    profiles: usize,
    seed: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            methods: vec![],
            job: "inserters".into(),
            fresh: false,
            side: 24,
            start: 720,
            ticks: 1800,
            repeats: 4,
            profiles: 1,
            seed: 19,
        }
    }
}

fn fixtures() -> Value {
    let mut choices = json!({});
    for (label, kind) in [
        ("bulk", "bulk-inserter"),
        ("stack", "stack-inserter"),
        ("fast", "fast-inserter"),
        ("standard", "inserter"),
        ("long", "long-handed-inserter"),
    ] {
        for (prefix, n) in [("direct", 1), ("dual", 2)] {
            choices[format!("{prefix}-{label}")] = json!({"kind":kind,"count":n});
        }
        if label != "long" {
            choices[format!("belt-{label}")] = json!({"kind":kind,"pick":kind,"belt":true});
        }
    }
    choices["belt-mixed"] = json!({"kind":"stack-inserter","pick":"bulk-inserter","belt":true});
    choices
}

impl Config {
    fn methods(&self, choices: &Value) -> Result<Vec<String>> {
        let selected = if self.methods.is_empty() {
            [
                "direct-bulk",
                "dual-bulk",
                "direct-stack",
                "dual-stack",
                "belt-bulk",
                "belt-stack",
                "belt-mixed",
            ]
            .map(str::to_owned)
            .to_vec()
        } else {
            self.methods.clone()
        };
        let mut unique = BTreeSet::new();
        for name in &selected {
            if choices.get(name).is_none() || !unique.insert(name) {
                return Err(format!("未知或重复的机械臂实验 · {name}"));
            }
        }
        if self.repeats == 0
            || self.repeats.checked_add(self.profiles).is_none()
            || self.side == 0
            || self.side > 1000
            || self.ticks == 0
            || self.start <= 61
            || self
                .start
                .saturating_add(self.ticks as u64)
                .saturating_add(2)
                > u32::MAX as u64
        {
            return Err("机械臂实验需要正整数轮数、时长与边长，起始 tick 须晚于设备建造".into());
        }
        Ok(selected)
    }

    fn sample(
        &self,
        lab: &Lab,
        mut fixture: Value,
        high: bool,
        profile: bool,
        fresh: bool,
    ) -> Result<Value> {
        fixture["side"] = json!(self.side);
        fixture["start"] = json!(self.start);
        fixture["ticks"] = json!(self.ticks);
        fixture["high"] = json!(high);
        lab.configure(PROBE, &fixture)?;
        let save = lab.create(fresh)?;
        lab.clear("throughput.json")?;
        let ticks = self.start + self.ticks as u64 + 2;
        let mode = if profile {
            "all"
        } else {
            "wholeUpdate,entityUpdate,transportLinesUpdate"
        };
        let log = lab.command(
            "fixtures",
            &[
                "--benchmark",
                &config_path(&save)?,
                "--benchmark-ticks",
                &ticks.to_string(),
                "--benchmark-verbose",
                mode,
            ],
            1800,
        )?;
        let output = lab.read("throughput.json")?;
        let mean = num(&output["mean"])?;
        let low = num(&output["minimum"])?;
        let high_rate = num(&output["maximum"])?;
        if output["versions"]["base"] != data().version
            || output["units"] != self.side * self.side
            || num(&output["capacity"])? <= 0.
            || low < 0.
            || mean < 0.
            || (low > mean && !near(low, mean))
            || (high_rate < mean && !near(high_rate, mean))
        {
            return Err("机械臂实验版本、样本数或吞吐量异常".into());
        }
        let (windows, _) = timing::windows(&log, self.start + 1, 1, self.ticks, profile)?;
        Ok(
            json!({"high":high,"profile":profile,"throughput":output,"timing":windows[0],"ticks":self.ticks}),
        )
    }
}

/// Compare direct insertion and two-inserter belt transfers at two machine speeds.
pub fn microbenchmark(options: &Value) -> Result<Value> {
    let cfg: Config = serde_json::from_value(options.clone()).map_err(|e| e.to_string())?;
    let catalog = fixtures();
    let methods = cfg.methods(&catalog)?;
    let lab = Lab::new(&cfg.job)?;
    let mut ids = (0..methods.len() * 2).collect::<Vec<_>>();
    let mut seed = cfg.seed;
    let mut samples = Vec::new();
    for block in 0..cfg.repeats + cfg.profiles {
        if block % 2 == 0 {
            benchmark::permute(&mut ids, &mut seed);
        } else {
            ids.reverse();
        }
        for (order, &id) in ids.iter().enumerate() {
            let method = &methods[id / 2];
            let mut record = cfg.sample(
                &lab,
                catalog[method].clone(),
                id % 2 == 1,
                block >= cfg.repeats,
                cfg.fresh && samples.is_empty(),
            )?;
            record["method"] = json!(method);
            record["block"] = json!(block + 1);
            record["order"] = json!(order + 1);
            samples.push(record);
        }
    }
    let mut summary = Vec::new();
    for method in &methods {
        for high in [false, true] {
            let group = samples
                .iter()
                .filter(|r| r["high"] == high && r["method"] == *method)
                .collect::<Vec<_>>();
            let column = |key: &str, profile: bool| {
                group
                    .iter()
                    .filter(|r| r["profile"] == profile)
                    .map(|r| num(&r["timing"][key]["mean_us"]))
                    .collect::<Result<Vec<_>>>()
            };
            let rates = group
                .iter()
                .map(|r| num(&r["throughput"]["mean"]))
                .collect::<Result<Vec<_>>>()?;
            let rate = timing::median(rates);
            let load = rate / num(&group[0]["throughput"]["capacity"])?;
            let times = column("wholeUpdate", false)?;
            let mut row = json!({"method":method,"high":high,"rate":rate,"utilization":load,"equal_output":load>0.997,
                "low_us":times.iter().copied().fold(f64::INFINITY,f64::min),"high_us":times.iter().copied().fold(0.,f64::max),
                "tick_us":timing::median(times),"transport_us":timing::median(column("transportLinesUpdate",false)?)});
            if cfg.profiles > 0 {
                row["inserter_us"] = json!(timing::median(column("Inserter", true)?));
            }
            summary.push(row);
        }
    }
    Ok(
        json!({"samples":samples,"summary":summary,"fixtures":catalog,"seed":cfg.seed,"side":cfg.side,"start":cfg.start,
        "repeats":cfg.repeats,"profiles":cfg.profiles,"ticks":cfg.ticks,"throughput_ticks":cfg.ticks+1,
        "units":{"time":"us/update","rate":"items/s/pair"},"dependencies":lab.dependencies,"control_sha256":digest(PROBE.as_bytes())}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_is_checked_before_game_start() {
        let choices = fixtures();
        assert_eq!(Config::default().methods(&choices).unwrap().len(), 7);
        assert!(microbenchmark(&json!({"start":61})).is_err());
        assert!(microbenchmark(&json!({"methods":["direct-stack","direct-stack"]})).is_err());
        assert!(microbenchmark(&json!({"methods":["absent"]})).is_err());
    }
}
