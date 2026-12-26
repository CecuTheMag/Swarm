//! `live-check [URL]`: see the library and spec 0041. Ends with 1 if anything failed.

use clap::Parser;
use live_check::{Check, Options, Outcome, run};
use std::{path::PathBuf, process::ExitCode, sync::Arc, time::Duration};

#[derive(Parser)]
#[command(about = "Checks a running Рояк from outside, the way people use it")]
struct Args {
    /// The site to check.
    #[arg(env = "SWARM_URL")]
    url: String,
    /// The test accounts, an "email password" pair per line. Only from the environment, so
    /// they are never in a list of processes.
    #[arg(
        env = "JURY_ACCOUNTS",
        hide = true,
        hide_env_values = true,
        long,
        default_value = ""
    )]
    accounts: String,
    /// CPython for WASI (scripts/fetch-python-wasi.sh), for the jobs that run Python.
    #[arg(long, env = "SWARM_PYTHON_WASI")]
    python_wasi: Option<PathBuf>,
    /// Only the coordinator is here, not the site's pages.
    #[arg(long)]
    no_pages: bool,
    /// Connections opened from this address within half a minute, as a computer room would;
    /// 0 leaves it out.
    #[arg(long, default_value_t = 30)]
    room: u32,
    /// The longest a job may take, in seconds.
    #[arg(long, default_value_t = 90)]
    patience: u64,
    /// Also writes the outcome here, as Markdown.
    #[arg(long)]
    markdown: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> anyhow::Result<ExitCode> {
    let args = Args::parse();
    let accounts = args
        .accounts
        .lines()
        .filter_map(|l| l.trim().split_once(char::is_whitespace))
        .map(|(e, p)| (e.to_owned(), p.trim().to_owned()))
        .collect();
    let python = match args.python_wasi {
        Some(dir) => Some(Arc::new(sim_worker::load_python(&dir)?)),
        None => None,
    };
    let checks = run(&Options {
        base: args.url,
        accounts,
        python,
        pages: !args.no_pages,
        room: args.room,
        patience: Duration::from_secs(args.patience),
    })
    .await;
    if let Some(path) = args.markdown {
        std::fs::write(path, markdown(&checks))?;
    }
    let failed = checks.iter().filter(|c| c.failed()).count();
    println!("{} checks, {failed} failed", checks.len());
    Ok(if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// What failed first, then the rest.
fn markdown(checks: &[Check]) -> String {
    let mut out = String::from("| | Check | |\n|---|---|---|\n");
    for wanted in [true, false] {
        for c in checks.iter().filter(|c| c.failed() == wanted) {
            let (mark, text) = match &c.outcome {
                Outcome::Ok(t) => ("✅", t),
                Outcome::Skipped(t) => ("➖", t),
                Outcome::Failed(t) => ("❌", t),
            };
            out += &format!(
                "| {mark} | {} | {} |\n",
                c.name,
                text.replace(['|', '\n'], " ")
            );
        }
    }
    out
}
