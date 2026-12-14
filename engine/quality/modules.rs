//! Module effects depend on their tier, quality and installation site.

use super::Grade;
use crate::catalog::Catalog;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub(crate) const PRODUCTIVITY: [&str; 3] = [
    "productivity-module",
    "productivity-module-2",
    "productivity-module-3",
];
pub(crate) const SPEED: [&str; 3] = ["speed-module", "speed-module-2", "speed-module-3"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Module {
    tier: u8,
    pub quality: Grade,
}

impl Default for Module {
    fn default() -> Self {
        Self {
            tier: 3,
            quality: Grade::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Modules {
    pub productivity: Module,
    pub speed: Module,
    pub beacon: Module,
}

impl Modules {
    pub const fn uniform(quality: Grade) -> Self {
        let item = Module { tier: 3, quality };
        Self {
            productivity: item,
            speed: item,
            beacon: item,
        }
    }

    pub fn parse(value: Option<&Value>, inherited: Grade) -> Result<Self, String> {
        let Some(value) = value else {
            return Ok(Self::uniform(inherited));
        };
        if !value
            .as_object()
            .is_some_and(|fields| fields.values().all(Value::is_object))
        {
            return Err("modules 和每组插件设置必须为对象".into());
        }
        let mut modules: Self = serde_json::from_value(value.clone())
            .map_err(|e| format!("插件设置 modules 无效 · {e}"))?;
        for (key, entry) in [
            ("productivity", &mut modules.productivity),
            ("speed", &mut modules.speed),
            ("beacon", &mut modules.beacon),
        ] {
            if !(1..=3).contains(&entry.tier) {
                return Err(format!("modules.{key}.tier 应为 1、2 或 3"));
            }
            if value[key].get("quality").is_none() {
                entry.quality = inherited;
            }
        }
        Ok(modules)
    }

    pub fn productivity_id(self) -> &'static str {
        PRODUCTIVITY[self.productivity.tier as usize - 1]
    }

    pub fn speed_id(self) -> &'static str {
        SPEED[self.speed.tier as usize - 1]
    }

    pub fn beacon_id(self) -> &'static str {
        SPEED[self.beacon.tier as usize - 1]
    }

    pub fn productivity_bonus(self, db: &Catalog) -> f64 {
        positive(
            db,
            self.productivity.quality,
            db.modules[self.productivity_id()]["productivity"],
        )
    }

    pub fn speed_bonus(self, db: &Catalog) -> f64 {
        positive(db, self.speed.quality, db.modules[self.speed_id()]["speed"])
    }

    pub fn beacon_bonus(self, db: &Catalog) -> f64 {
        positive(
            db,
            self.beacon.quality,
            db.modules[self.beacon_id()]["speed"],
        )
    }

    pub fn speed_factor(self, db: &Catalog, prod: usize, speed: usize, transmitted: f64) -> f64 {
        let factor = 1. + prod as f64 * db.modules[self.productivity_id()]["speed"];
        let local = self.speed_bonus(db);
        let remote = self.beacon_bonus(db);
        let bonus = if local == remote {
            (speed as f64 + transmitted) * local
        } else {
            speed as f64 * local + transmitted * remote
        };
        (factor + bonus).max(0.2)
    }
}

// The six base bonuses are whole percentages. Applying the quality multiplier
// in tenths preserves fractional percentages (e.g. 6% × 1.6 = 9.6%) as
// exact decimal inputs for the rational planner.
fn positive(db: &Catalog, grade: Grade, base: f64) -> f64 {
    let pct = (base * 100.).round() as u32;
    (pct * (10 + 3 * grade.level(db) as u32)) as f64 / 1000.
}
