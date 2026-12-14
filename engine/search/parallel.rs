//! Workers evaluate complete trials without touching the ordered frontier.
//! A speculative baseline is valid only if the preceding trial on the same
//! equipment plan did not request a local move.

use super::{attempt, resolve, Answer, Candidate, Job, Pending, Plan, Refinement, Score, Search};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const MAX_THREADS: usize = 128;

#[derive(Serialize, Deserialize)]
pub(super) struct Outcome {
    pub result: Answer<Score>,
    pub next: Option<Pending>,
}

pub(super) fn evaluate(
    job: &Job,
    plans: &[Plan],
    trial: usize,
    parent: Option<&Pending>,
) -> (Outcome, Option<Candidate>) {
    let plan = &plans[trial % plans.len()];
    let mut next = None;
    let mut cached = None;
    let mut run = || -> Answer<Score> {
        let mut v = if let Some(p) = parent {
            let mut proposal = resolve(job, &p.replay)?;
            p.movement.apply(&mut proposal);
            attempt(&proposal, plan, 0)?
        } else {
            attempt(job, plan, trial / plans.len())?
        };
        v.trial = trial;
        // An over-limit candidate can still yield a feasible descendant.
        let source = parent.map(|p| (p.area, p.movement));
        if let Some(movement) = Refinement::next(job, plan, &v, source) {
            next = Some(Pending {
                replay: v.replay.clone(),
                movement,
                area: v.metrics["area"].as_u64().ok_or("候选缺少面积")?,
            });
        }
        v.check(job, plan)?;
        let mut metrics = v.metrics.clone();
        if let Some(obj) = metrics.as_object_mut() {
            obj.retain(|_, v| v.is_number());
        }
        let score = Score {
            #[cfg(any(target_arch = "wasm32", test))]
            task_id: None,
            trial,
            metrics,
            replay: v.replay.clone(),
        };
        cached = Some(v);
        Ok(score)
    };
    let result = run();
    (Outcome { result, next }, cached)
}

struct Task {
    id: u64,
    trial: usize,
    parent: Option<Pending>,
}

#[derive(Clone, Copy)]
struct Ticket {
    trial: usize,
    refinement: bool,
}

#[derive(Default)]
pub(crate) struct Queue {
    sequence: u64,
    running: BTreeMap<u64, Ticket>,
    ready: BTreeMap<usize, (bool, Outcome)>,
    #[cfg(any(target_arch = "wasm32", test))]
    observed: std::collections::BTreeSet<usize>,
    #[cfg(any(target_arch = "wasm32", test))]
    remote: Option<(u64, Candidate)>,
    boards: BTreeMap<usize, Candidate>,
    capacity: usize,
}

impl Queue {
    fn issue(&mut self, search: &Search, slots: usize) -> Answer<Vec<Task>> {
        if slots > MAX_THREADS - self.running.len() {
            return Err(format!("最多允许 {MAX_THREADS} 个并发任务"));
        }
        let mut tasks = Vec::with_capacity(slots);
        let count = search.plans.len();
        // Bound out-of-order memory when the first placement is much harder
        // than later ones. Short repairs have priority over new baselines.
        self.capacity = self.capacity.max(self.running.len() + slots);
        let window = 4 * self.capacity;
        let stop = search.steps.min(search.n.saturating_add(window));
        for trial in search.n..stop {
            if tasks.len() == slots {
                break;
            }
            let parent = if trial - search.n < count {
                search.pending.get(&(trial % count))
            } else {
                None
            };
            let refinement = parent.is_some();
            if self
                .ready
                .get(&trial)
                .is_some_and(|(kind, _)| *kind == refinement)
                || self
                    .running
                    .values()
                    .any(|t| t.trial == trial && t.refinement == refinement)
            {
                continue;
            }
            let id = self.sequence;
            self.sequence = self.sequence.checked_add(1).ok_or("并发任务编号超出范围")?;
            self.running.insert(id, Ticket { trial, refinement });
            tasks.push(Task {
                id,
                trial,
                parent: parent.cloned(),
            });
        }
        Ok(tasks)
    }

    fn receive(
        &mut self,
        search: &mut Search,
        id: u64,
        trial: usize,
        outcome: Outcome,
        candidate: Option<Candidate>,
    ) -> Answer<()> {
        let ticket = self.running.get(&id).ok_or("未知或已合入的搜索任务")?;
        if ticket.trial != trial || outcome.result.as_ref().is_ok_and(|r| r.trial != trial) {
            return Err("试号与分发任务不一致".into());
        }
        let refinement = ticket.refinement;
        self.running.remove(&id);
        if trial < search.n {
            return Ok(());
        }
        #[cfg(any(target_arch = "wasm32", test))]
        self.observed.insert(trial);
        let count = search.plans.len();
        if trial - search.n < count && refinement != search.pending.contains_key(&(trial % count)) {
            return Ok(());
        }
        // Cached boards are optional. Limit the reorder buffer to one board
        // per worker, preferring trials closest to the committed prefix.
        self.boards.remove(&trial);
        if let Some(candidate) = candidate {
            self.boards.insert(trial, candidate);
            if self.boards.len() > self.capacity {
                self.boards.pop_last();
            }
        }
        self.ready.insert(trial, (refinement, outcome));
        let before = search.solved;
        while let Some((kind, result)) = self.ready.remove(&search.n) {
            if kind != search.pending.contains_key(&(search.n % count)) {
                self.boards.remove(&search.n);
                break;
            }
            #[cfg(any(target_arch = "wasm32", test))]
            self.observed.remove(&search.n);
            search.accept(result, None);
        }
        if !self.boards.is_empty() && before != search.solved {
            if let Some(ix) = search.best_index()? {
                if let Some(v) = self.boards.remove(&search.passes[ix].trial) {
                    search.cached = Some(v);
                }
            }
            self.boards.retain(|&trial, _| trial >= search.n);
        }
        Ok(())
    }

    fn done(&self, search: &Search) -> bool {
        search.n == search.steps && self.running.is_empty()
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Search {
    pub(crate) fn run(&mut self, threads: usize) -> Answer<()> {
        use std::sync::{mpsc, Mutex};
        use std::thread;
        if !(1..=MAX_THREADS).contains(&threads) {
            return Err(format!("搜索线程数应在 1 到 {MAX_THREADS} 之间"));
        }
        let count = threads.min(self.steps - self.n);
        if count <= 1 {
            while self.n < self.steps {
                self.step();
            }
            return Ok(());
        }
        let job = self.job.clone();
        let plans = self.plans.clone();
        let (send, requests) = mpsc::channel::<Task>();
        let requests = Mutex::new(requests);
        let (answers, receive) = mpsc::channel();
        thread::scope(|scope| -> Answer<()> {
            // Dropping the last sender wakes idle workers on every error path.
            let send = send;
            for id in 0..count {
                let inbox = &requests;
                let tx = answers.clone();
                let job = &job;
                let plans = &plans;
                thread::Builder::new()
                    .name(format!("fbg-{id}"))
                    .stack_size(8 << 20)
                    .spawn_scoped(scope, move || loop {
                        let request = inbox.lock().unwrap().recv();
                        let Ok(t) = request else { break };
                        let result = std::panic::catch_unwind(|| {
                            evaluate(job, plans, t.trial, t.parent.as_ref())
                        })
                        .map_err(|_| format!("试号 {} 的工作线程异常退出", t.trial));
                        if tx.send((t.id, t.trial, result)).is_err() {
                            break;
                        }
                    })
                    .map_err(|e| format!("启动搜索线程失败 · {e}"))?;
            }
            drop(answers);
            let mut queue = Queue::default();
            while !queue.done(self) {
                for task in queue.issue(self, count - queue.running.len())? {
                    send.send(task).map_err(|_| "没有可用的搜索线程")?;
                }
                let (id, trial, result) = receive.recv().map_err(|_| "工作线程未返回搜索结果")?;
                let (outcome, candidate) = result?;
                queue.receive(self, id, trial, outcome, candidate)?;
            }
            Ok(())
        })
    }
}

#[cfg(any(target_arch = "wasm32", test))]
mod wire;

#[cfg(test)]
mod tests;
