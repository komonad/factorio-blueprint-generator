//! Each equipment plan owns a sequence of independent search branches.
//! The first branch has an opening placement and two follow-up trials.
//! After that, every layer starts a branch and advances each existing branch
//! once, newest first. Both the number of branches and their depth grow as
//! the square root of the number of trials. A prefix never needs a final budget.

use super::Search;

const OPENING_MOVES: usize = 2;

fn layer(round: usize) -> usize {
    let n = round.saturating_sub(OPENING_MOVES) as u128;
    (((8 * n + 1).isqrt() - 1) / 2) as usize
}

/// Interleave the head of the current layer with all active search branches.
pub(crate) fn branch_index(round: usize) -> usize {
    let n = round.saturating_sub(OPENING_MOVES);
    let k = layer(round);
    ((k as u128 + 1) * (k as u128 + 2) / 2 - 1 - n as u128) as usize
}

pub(super) fn capacity(rounds: usize) -> usize {
    rounds.checked_sub(1).map_or(0, |r| layer(r) + 1)
}

/// Distance in trials of this plan, independent of the order in which its
/// workers finish. An initial position in a layer starts a new branch.
fn previous(round: usize) -> Option<usize> {
    if round <= OPENING_MOVES {
        return round.checked_sub(1);
    }
    let k = layer(round);
    let first = k as u128 * (k as u128 + 1) / 2 + OPENING_MOVES as u128;
    (round as u128 != first).then(|| round - k - 1)
}

fn next(round: usize) -> Option<usize> {
    let delta = if round < OPENING_MOVES {
        1
    } else {
        layer(round) + 2
    };
    round.checked_add(delta)
}

impl Search {
    pub(super) fn predecessor(&self, trial: usize) -> Option<usize> {
        let count = self.plans.len();
        let plan = trial % count;
        self.dependent[plan].then_some(())?;
        Some(previous(trial / count)? * count + plan)
    }

    pub(super) fn successor(&self, trial: usize) -> Option<usize> {
        let count = self.plans.len();
        let plan = trial % count;
        self.dependent[plan].then_some(())?;
        next(trial / count)?.checked_mul(count)?.checked_add(plan)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_branch_has_one_successor_and_a_budget_independent_history() {
        let mut roots = 0;
        for r in 0..65536 {
            if let Some(p) = previous(r) {
                assert!(p < r);
                assert_eq!(next(p), Some(r));
            } else {
                roots += 1;
            }
            assert_eq!(capacity(r + 1), roots);
            assert_eq!(previous(next(r).unwrap()), Some(r));
        }
        assert_eq!(capacity(0), 0);
        assert_eq!(next(usize::MAX), None);
    }
}
