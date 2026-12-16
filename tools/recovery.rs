use std::{env, fs};

fn main() -> Result<(), String> {
    let path = env::args_os()
        .nth(1)
        .ok_or("usage: recovery-study JOB.json")?;
    let input = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let report = fbg_core::recovery_study(&input)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
    );
    Ok(())
}
