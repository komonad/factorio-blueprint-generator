//! A worker applies the job's inserter choices only while building one candidate.
use crate::board::{BULK, STACK};
use crate::plan::Answer;
use serde::{de::Error, Deserialize, Deserializer};
use std::cell::Cell;

const KINDS: [&str; 6] = [
    "inserter",
    "fast-inserter",
    BULK,
    STACK,
    super::LONG,
    "burner-inserter",
];

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Allowed(u8);

fn bit(name: &str) -> Option<u8> {
    KINDS.iter().position(|&k| k == name).map(|i| 1 << i)
}

impl<'de> Deserialize<'de> for Allowed {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let names = Vec::<String>::deserialize(d)
            .map_err(|_| D::Error::custom("inserters 应为机械臂名称数组"))?;
        if names.is_empty() {
            return Err(D::Error::custom("inserters 至少需要一种机械臂"));
        }
        let mut mask = 0;
        for name in names {
            let flag = bit(&name)
                .ok_or_else(|| D::Error::custom(format!("inserters 包含未知机械臂 {name}")))?;
            if mask & flag != 0 {
                return Err(D::Error::custom(format!("inserters 中的机械臂重复 {name}")));
            }
            mask |= flag;
        }
        Ok(Self(mask))
    }
}

impl Allowed {
    const ALL: u8 = (1 << KINDS.len()) - 1;

    pub(crate) fn resolve(&mut self, game: &str) -> Answer<()> {
        let stack = bit(STACK).unwrap();
        if game == "base" && self.0 & stack != 0 {
            return Err("纯本体没有堆叠机械臂，请从 inserters 中移除 stack-inserter".to_owned());
        }
        if self.0 == 0 {
            self.0 = if game == "base" {
                Self::ALL & !stack
            } else {
                Self::ALL
            };
        }
        Ok(())
    }

    pub(crate) fn contains(self, name: &str) -> bool {
        self.0 == 0 || self.0 == Self::ALL || bit(name).is_some_and(|flag| self.0 & flag != 0)
    }

    pub(crate) fn restriction(self) -> Option<Vec<&'static str>> {
        (self.0 != 0 && self.0 != Self::ALL).then(|| {
            KINDS
                .into_iter()
                .filter(|&name| self.contains(name))
                .collect()
        })
    }

    pub(crate) fn issue(self, cold: bool, solids: bool) -> Option<&'static str> {
        if cold && !self.contains("burner-inserter") {
            return Some("低温地表启动供热塔需要热能机械臂，请在 inserters 中加入 burner-inserter");
        }
        if solids
            && ![BULK, STACK, "fast-inserter", "inserter"]
                .iter()
                .any(|name| self.contains(name))
        {
            return Some("固体生产线需要单格电动机械臂，请在 inserters 中至少选择电力、高速、集装或堆叠机械臂之一");
        }
        None
    }

    pub(crate) fn scope<R>(self, f: impl FnOnce() -> R) -> R {
        struct Restore(Allowed);
        impl Drop for Restore {
            fn drop(&mut self) {
                ACTIVE.set(self.0);
            }
        }
        let _restore = Restore(ACTIVE.replace(self));
        f()
    }
}

thread_local! {
    static ACTIVE: Cell<Allowed> = const { Cell::new(Allowed(Allowed::ALL)) };
}

pub(crate) fn allowed(name: &str) -> bool {
    ACTIVE.get().contains(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::Job;
    use serde_json::json;

    #[test]
    fn inserter_names_are_checked_against_the_game_profile() {
        for names in [
            json!(null),
            json!("inserter"),
            json!([]),
            json!(["fast"]),
            json!(["inserter", "inserter"]),
        ] {
            let err = Job::parse(&json!({"inserters":names}).to_string()).unwrap_err();
            assert!(err.contains("inserters"), "{err}");
        }
        let base = Job::parse(r#"{"game":"base"}"#).unwrap();
        assert!(!base.inserters.contains(STACK));
        assert!(base.inserters.contains(BULK));
        let err = Job::parse(r#"{"game":"base","inserters":["stack-inserter"]}"#).unwrap_err();
        assert!(err.contains(STACK));
        let all = Job::parse(&json!({"inserters":KINDS}).to_string()).unwrap();
        assert_eq!(all.inserters, Job::parse("{}").unwrap().inserters);
    }

    #[test]
    fn building_a_restricted_candidate_restores_the_enclosing_choices() {
        let a = Job::parse(r#"{"inserters":["bulk-inserter"]}"#).unwrap();
        let b = Job::parse(r#"{"inserters":["fast-inserter","stack-inserter"]}"#).unwrap();
        a.inserters.scope(|| {
            assert!(allowed(BULK) && !allowed(STACK));
            assert!(!crate::inserters::long_feed(1., 50));
            b.inserters
                .scope(|| assert!(!allowed(BULK) && allowed(STACK)));
            assert!(allowed(BULK) && !allowed(STACK));
        });
        assert!(allowed(BULK) && allowed(STACK));
    }
}
