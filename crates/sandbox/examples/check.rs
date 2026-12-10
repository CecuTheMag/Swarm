//! Runs `pytest` tasks in the sandbox and prints their outputs as JSON lines, with the
//! pinned limits: for comparing machines and measuring (spec 0025).
//!
//!     cargo run --release -p sandbox --example check -- PYTHON_WASI_DIR TASKS.json
//!
//! TASKS.json is the `pytest` template's params: `{"tasks": [{id, solution, tests}]}`.

use protocol::templates::pytest::JobParams;
use std::time::Instant;

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let (Some(dir), Some(tasks)) = (args.next(), args.next()) else {
        anyhow::bail!("usage: check PYTHON_WASI_DIR TASKS.json");
    };
    let dir = std::path::PathBuf::from(dir);
    let python = sandbox::Python::load(&dir, Some(&dir.join("compiled")))?;
    let params: JobParams = serde_json::from_slice(&std::fs::read(tasks)?)?;
    for task in &params.tasks {
        let started = Instant::now();
        let out = sandbox::check_task(&python, task)?;
        eprintln!("{}: {} ms", task.id, started.elapsed().as_millis());
        println!("{}", serde_json::json!({ "id": task.id, "output": out }));
    }
    Ok(())
}
