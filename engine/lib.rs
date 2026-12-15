//! Factorio Blueprint Generator. All exported operations take UTF-8 JSON.
mod allocation;
mod board;
mod catalog;
mod cell;
mod circulation;
mod discharge;
pub mod exchange;
mod fabric;
mod floor;
mod flow;
pub mod geometry;
mod heat;
mod import;
mod inserters;
mod linear;
pub mod normalize;
mod pack;
mod pipeline;
mod placement;
mod plan;
mod power;
mod quality;
#[cfg(not(target_arch = "wasm32"))]
pub mod ranking;
mod recovery;
pub mod regularity;
mod report;
mod router;
mod salvage;
mod search;
mod switching;
mod synthesis;
mod towers;
#[cfg(not(target_arch = "wasm32"))]
pub mod validation;
#[cfg(target_arch = "wasm32")]
mod wasm;
mod weave;

pub use catalog::recipes;
pub use plan::{network, payload};
use plan::{Answer, Job};

pub fn catalog() -> String {
    catalog::data().display().to_string()
}

/// Feasible equipment for the active production plan and site.
pub fn equipment(config: &str) -> Answer<String> {
    let job = Job::parse(config)?;
    plan::equipment(&job).map(|settings| settings.to_string())
}

pub fn plan(config: &str) -> Answer<String> {
    let p = plan::solve(&Job::parse(config)?)?;
    Ok(plan::overview(&p).to_string())
}

pub fn inspect(blueprint: &str) -> Answer<String> {
    Ok(import::inspect(blueprint)?.to_string())
}

pub fn generate(config: &str) -> Answer<String> {
    let mut task = search::Search::new(config)?;
    while task.n < task.steps {
        task.step();
    }
    task.finish()
}

/// Evaluate a fixed trial budget with at most `threads` native workers.
/// Each branch keeps its own refinement history. Worker count and completion
/// order leave the final trial ranking unchanged.
#[cfg(not(target_arch = "wasm32"))]
pub fn generate_parallel(config: &str, threads: usize) -> Answer<String> {
    generate_with_progress(config, threads, None)
}

/// Invoke the observer on the coordinator after each trial, including failures.
/// The step counts completed trials. Parallel workers may finish out of order.
#[cfg(not(target_arch = "wasm32"))]
pub fn generate_with_progress(
    config: &str,
    threads: usize,
    progress: Option<&mut dyn FnMut(serde_json::Value)>,
) -> Answer<String> {
    let mut task = search::Search::new(config)?;
    task.run(threads, progress)?;
    task.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lower_reference_goals() {
        for (name, s) in [
            ("duo", include_str!("../examples/duo.json")),
            ("circuit", include_str!("../examples/circuit.json")),
            ("science", include_str!("../examples/science.json")),
            ("steel", include_str!("../examples/steel.json")),
            ("aquilo", include_str!("../examples/aquilo.json")),
            ("fulgora", include_str!("../examples/fulgora.json")),
            ("vulcanus", include_str!("../examples/vulcanus.json")),
            ("gleba", include_str!("../examples/gleba.json")),
            ("propellants", include_str!("../examples/propellants.json")),
        ] {
            let job = Job::parse(s).unwrap();
            let plan = plan::for_layout(&job).unwrap();
            let cells = cell::build(&job, &plan, 0).unwrap_or_else(|msg| panic!("{name}: {msg}"));
            assert!(!cells.is_empty());
            println!(
                "{name}: {} cells, {} machines",
                cells.len(),
                cells.iter().map(|c| c.count).sum::<usize>()
            );
            if name != "science" {
                let mut last = String::new();
                for trial in 0..6 {
                    let mut draft = floor::place(&job, &plan, &cells, trial)
                        .unwrap_or_else(|e| panic!("{name} {e}"));
                    last = match fabric::route(
                        &mut draft.b,
                        draft.size,
                        &draft.links,
                        job.seed + trial as u32,
                    ) {
                        Err(msg) => msg,
                        Ok(rounds) => {
                            println!(
                                "{name}: {} nets {rounds} rounds {:?} trial {trial}",
                                draft.links.len(),
                                draft.size
                            );
                            String::new()
                        }
                    };
                    if last.is_empty() {
                        break;
                    }
                }
                assert_eq!(last, "", "{name}");
            }
        }
    }
}
