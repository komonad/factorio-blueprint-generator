//! Quality is fixed for a production job. Item recipes, fuel, transport and
//! control circuits use normal quality. Grid quality belongs to the pole model.

use crate::catalog::Catalog;
use serde::{Deserialize, Serialize};
use std::cell::Cell;

pub(crate) mod modules;
pub(crate) use modules::Modules;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Grade {
    Normal,
    Uncommon,
    Rare,
    Epic,
    #[default]
    Legendary,
}

impl Grade {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Uncommon => "uncommon",
            Self::Rare => "rare",
            Self::Epic => "epic",
            Self::Legendary => "legendary",
        }
    }

    pub(crate) fn level(self, db: &Catalog) -> f64 {
        db.levels[self.name()]
    }

    pub(crate) fn multiplier(self, db: &Catalog) -> f64 {
        1. + 0.3 * self.level(db)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Quality {
    pub machines: Grade,
    pub modules: Grade,
    pub beacons: Grade,
    pub heating_towers: Grade,
    pub inserters: Grade,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub burner_inserters: Option<Grade>,
}

impl Quality {
    pub const fn uniform(grade: Grade) -> Self {
        Self {
            machines: grade,
            modules: grade,
            beacons: grade,
            heating_towers: grade,
            inserters: grade,
            burner_inserters: None,
        }
    }

    pub fn arm(self, name: &str) -> Grade {
        if name == "burner-inserter" {
            self.burner_inserters.unwrap_or(self.inserters)
        } else {
            self.inserters
        }
    }

    pub fn entity(self, name: &str, db: &Catalog) -> Option<Grade> {
        if name == crate::board::BEACON {
            Some(self.beacons)
        } else if name == crate::board::TOWER {
            Some(self.heating_towers)
        } else if name.ends_with("inserter") {
            Some(self.arm(name))
        } else if db.machines.contains_key(name) {
            Some(self.machines)
        } else {
            None
        }
    }

    // A trial builds many transient sub-boards. All entity constructors and
    // inserter service curves must agree, even when a trial is replayed during
    // a different search. The scope never spans a yield to a worker.
    pub fn build<R>(self, modules: Modules, f: impl FnOnce() -> R) -> R {
        struct Restore((Quality, Modules));
        impl Drop for Restore {
            fn drop(&mut self) {
                ACTIVE.set(self.0);
            }
        }
        let _restore = Restore(ACTIVE.replace((self, modules)));
        f()
    }
}

thread_local! {
    static ACTIVE: Cell<(Quality, Modules)> = const {
        Cell::new((Quality::uniform(Grade::Legendary), Modules::uniform(Grade::Legendary)))
    };
}

pub(crate) fn active() -> Quality {
    ACTIVE.get().0
}

pub(crate) fn active_modules() -> Modules {
    ACTIVE.get().1
}

#[cfg(test)]
mod tests;
