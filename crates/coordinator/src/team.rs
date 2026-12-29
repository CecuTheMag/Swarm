//! One agent made of many computers (spec 0035): a goal split by a model into parts, the
//! parts written in waves on the network's writers at the same time, each checked by two
//! sandboxes, merged into one module and tested as a whole; one repair when the whole
//! fails. Every phase is an ordinary job of the network; the run keeps the plan, the jobs
//! it started and the result.

use crate::seal::{self, Kept, KeptText};
use crate::{
    api::AppError,
    auth::{self, Access, PUBLIC_NETWORK},
    db, networks,
    state::AppState,
    templates,
};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, Method, StatusCode},
};
use protocol::{
    CreateJob, DashboardEvent, JobStatus, JobSummary,
    api::{
        CreateTeam, Role, TeamFailure, TeamPart, TeamPartResult, TeamResult, TeamRun, TeamStatus,
        TeamStep,
    },
    templates::{code, pytest},
};
use serde_json::{Value, json};
use sqlx::{PgPool, types::Json as Jsonb};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::{Duration, Instant};
use uuid::Uuid;

pub const MAX_PARTS: usize = 6;
pub const MAX_GOAL_BYTES: usize = 4 << 10;
pub const MAX_TESTS_BYTES: usize = 32 << 10;
const MAX_PART_TESTS_BYTES: usize = 16 << 10;
/// Rounds of a part's writer (spec 0025's `rounds`).
const ROUNDS: u32 = 4;
const PLAN_WAIT: Duration = Duration::from_secs(600);
const WRITE_WAIT: Duration = Duration::from_secs(1800);
const TEST_WAIT: Duration = Duration::from_secs(600);
const POLL: Duration = Duration::from_millis(500);
/// Error of a run its owner stopped.
pub const CANCELLED: &str = "cancelled";
/// Error of a run that was in progress when the coordinator stopped.
pub const INTERRUPTED: &str = "the coordinator restarted while this run was in progress";

const PLANNER: &str = "You plan a Python module for a team of programmers who work at the same time, each on a different computer. Split the goal into 2 to 6 parts. A part is one or a few functions that one programmer writes; parts that do not depend on each other are written at the same time, so prefer independent parts, and let a part use other parts only when it must call them. Answer with JSON only, in this shape:\n{\"parts\": [{\"name\": \"short_name\", \"functions\": [\"function_name\"], \"description\": \"what the functions do, their arguments and what they return\", \"uses\": [\"names of other parts whose functions this part calls\"], \"tests\": \"def test_...():\\n    assert ...\\n\", \"checks\": \"def test_...():\\n    assert ...\\n\"}]}\n`tests` are pytest-style functions the part's programmer runs while working; `checks` are other test functions, with other names, that only the reviewers see. Both call only the part's own functions and those of the parts it uses, without importing anything from the module: the names are already there. Use only the standard library.";

/// Where a run's jobs are made: the network, as its own admins would.
fn access(network_id: Uuid) -> Access {
    Access {
        network_id,
        role: Role::Admin,
        account: None,
        key: None,
    }
}

/// Computers that must agree on a check, at least (as `run_tests`, spec 0027).
fn checks(state: &AppState) -> u32 {
    state.config.redundancy.clamp(2, crate::catalog::MAX_QUORUM)
}

// ---------------------------------------------------------------------------------------
// The plan

#[derive(serde::Deserialize)]
struct PlanAnswer {
    parts: Vec<TeamPart>,
}

/// The JSON object in a model's answer, fenced or not.
fn json_in(content: &str) -> Option<&str> {
    let start = content.find('{')?;
    let end = content.rfind('}')?;
    (end > start).then(|| &content[start..=end])
}

fn has_tests(source: &str) -> bool {
    source.lines().any(|l| l.starts_with("def test_"))
}

fn is_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// A model's plan, checked: what is wrong with it otherwise, in words the model is shown.
pub fn parse_plan(content: &str) -> Result<Vec<TeamPart>, String> {
    let json = json_in(content).ok_or("the answer has no JSON object")?;
    let answer: PlanAnswer =
        serde_json::from_str(json).map_err(|e| format!("the JSON is not a plan: {e}"))?;
    let parts = answer.parts;
    if parts.is_empty() || parts.len() > MAX_PARTS {
        return Err(format!("a plan has 1 to {MAX_PARTS} parts"));
    }
    let names: HashSet<&str> = parts.iter().map(|p| p.name.as_str()).collect();
    if names.len() != parts.len() {
        return Err("two parts have the same name".into());
    }
    let mut functions = HashSet::new();
    for p in &parts {
        if !is_identifier(&p.name) || p.name.len() > 60 {
            return Err(format!(
                "the part name {:?} is not a short identifier",
                p.name
            ));
        }
        if p.functions.is_empty() || !p.functions.iter().all(|f| is_identifier(f)) {
            return Err(format!(
                "part {}: functions must be a non-empty list of names",
                p.name
            ));
        }
        for f in &p.functions {
            if !functions.insert(f.as_str()) {
                return Err(format!("the function {f} is in two parts"));
            }
        }
        if p.description.trim().is_empty() {
            return Err(format!("part {}: no description", p.name));
        }
        for u in &p.uses {
            if u == &p.name || !names.contains(u.as_str()) {
                return Err(format!(
                    "part {} uses {u:?}, which is no other part",
                    p.name
                ));
            }
        }
        if !has_tests(&p.tests) || !has_tests(&p.checks) {
            return Err(format!(
                "part {}: tests and checks must each have test_ functions",
                p.name
            ));
        }
        if p.tests.len() > MAX_PART_TESTS_BYTES || p.checks.len() > MAX_PART_TESTS_BYTES {
            return Err(format!("part {}: tests over 16 KB", p.name));
        }
    }
    waves(&parts)?;
    Ok(parts)
}

/// The parts in waves: a part comes in the wave after the last part it uses.
pub fn waves(parts: &[TeamPart]) -> Result<Vec<Vec<usize>>, String> {
    let index: HashMap<&str, usize> = parts
        .iter()
        .enumerate()
        .map(|(i, p)| (p.name.as_str(), i))
        .collect();
    let mut wave = vec![None::<usize>; parts.len()];
    let mut placed = 0;
    while placed < parts.len() {
        let mut progress = false;
        for (i, p) in parts.iter().enumerate() {
            if wave[i].is_some() {
                continue;
            }
            let deps: Option<Vec<usize>> = p.uses.iter().map(|u| wave[index[u.as_str()]]).collect();
            if let Some(deps) = deps {
                wave[i] = Some(deps.into_iter().max().map_or(0, |w| w + 1));
                placed += 1;
                progress = true;
            }
        }
        if !progress {
            return Err("the parts use each other in a circle".into());
        }
    }
    let count = wave.iter().flatten().max().map_or(0, |w| w + 1);
    let mut out = vec![Vec::new(); count];
    for (i, w) in wave.into_iter().enumerate() {
        out[w.expect("all placed")].push(i);
    }
    Ok(out)
}

/// Every part `part` uses, directly or not, in plan order.
fn all_uses(parts: &[TeamPart], part: usize) -> Vec<usize> {
    let index: HashMap<&str, usize> = parts
        .iter()
        .enumerate()
        .map(|(i, p)| (p.name.as_str(), i))
        .collect();
    let mut seen = BTreeSet::new();
    let mut todo: Vec<usize> = parts[part].uses.iter().map(|u| index[u.as_str()]).collect();
    while let Some(i) = todo.pop() {
        if seen.insert(i) {
            todo.extend(parts[i].uses.iter().map(|u| index[u.as_str()]));
        }
    }
    seen.into_iter().collect()
}

/// What a part's writer is asked: the goal, its part and, when it uses others, their
/// checked code to keep unchanged.
pub fn statement(goal: &str, part: &TeamPart, used: &str, failures: Option<&str>) -> String {
    let mut s = format!(
        "You are one programmer of a team that writes a Python module together; the others work on other parts at the same time.\nThe module's goal: {}\n\nYour part, \"{}\": {}\nWrite these functions: {}.\nWrite only what your part needs; use only the standard library.\n",
        goal.trim(),
        part.name,
        part.description.trim(),
        part.functions.join(", ")
    );
    if !used.trim().is_empty() {
        s.push_str(&format!(
            "\nThese functions are already written by the team and checked. Put them in solution.py unchanged, and call them where your part needs them:\n```python\n{}\n```\n",
            used.trim_end()
        ));
    }
    if let Some(f) = failures {
        s.push_str(&format!(
            "\nAn earlier version of this part failed these checks:\n{}\n",
            f.trim_end()
        ));
    }
    s
}

/// `source` with every `def test_` renamed `def test_<prefix>_`, so tests of several
/// parts can share one file.
fn prefixed(source: &str, prefix: &str) -> String {
    source.replace("def test_", &format!("def test_{prefix}_"))
}

/// The tests of the whole module: the run's own, or every part's tests and checks.
pub fn whole_tests(own: Option<&str>, parts: &[TeamPart]) -> String {
    if let Some(t) = own.filter(|t| has_tests(t)) {
        return t.to_owned();
    }
    let mut out = String::new();
    for p in parts {
        out.push_str(&prefixed(&p.tests, &p.name));
        out.push_str("\n\n");
        out.push_str(&prefixed(&p.checks, &format!("{}_check", p.name)));
        out.push_str("\n\n");
    }
    out
}

/// Every part's checks, for a repair to keep passing.
fn all_checks(parts: &[TeamPart]) -> String {
    let mut out = String::new();
    for p in parts {
        out.push_str(&prefixed(&p.checks, &format!("{}_keep", p.name)));
        out.push_str("\n\n");
    }
    out
}

// ---------------------------------------------------------------------------------------
// The merge

/// A top-level piece of Python source: a function or class with its decorators, an
/// import, an assignment, or anything else at the left margin, with what follows it
/// until the next.
fn chunks(source: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut decorating = false;
    for line in source.lines() {
        let starts = line
            .chars()
            .next()
            .is_some_and(|c| !c.is_whitespace() && !matches!(c, '#' | ')' | ']' | '}'));
        if starts && !decorating && !current.trim().is_empty() {
            out.push(std::mem::take(&mut current));
        }
        if starts {
            decorating = line.starts_with('@');
        }
        current.push_str(line);
        current.push('\n');
    }
    if !current.trim().is_empty() {
        out.push(current);
    }
    out
}

/// What makes a chunk the same as another: the name it defines, or its text.
fn chunk_key(chunk: &str) -> String {
    let head = chunk
        .lines()
        .find(|l| !l.starts_with('@') && !l.trim().is_empty() && !l.starts_with('#'))
        .unwrap_or("")
        .trim_end();
    let name = |rest: &str| {
        rest.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .next()
            .unwrap_or("")
            .to_owned()
    };
    if let Some(rest) = head
        .strip_prefix("async def ")
        .or(head.strip_prefix("def "))
    {
        return format!("def {}", name(rest));
    }
    if let Some(rest) = head.strip_prefix("class ") {
        return format!("class {}", name(rest));
    }
    if head.starts_with("import ") || head.starts_with("from ") {
        return head.to_owned();
    }
    chunk.trim().to_owned()
}

/// One module from the parts' code in order: each definition, import and statement once,
/// as it first came (the checked version of the part that defines it), each part headed
/// by its name.
pub fn merge(parts: &[(String, String)]) -> String {
    let mut seen = HashSet::new();
    let mut out = String::new();
    for (name, source) in parts {
        let mut kept = String::new();
        for chunk in chunks(source) {
            if seen.insert(chunk_key(&chunk)) {
                kept.push_str(chunk.trim_end());
                kept.push_str("\n\n");
            }
        }
        if !kept.trim().is_empty() {
            out.push_str(&format!("# part: {name}\n"));
            out.push_str(&kept);
        }
    }
    out.trim_end().to_owned() + "\n"
}

// ---------------------------------------------------------------------------------------
// Storage

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    network_id: Uuid,
    model: String,
    goal: KeptText,
    tests: Option<KeptText>,
    status: String,
    plan: Option<Kept>,
    steps: Jsonb<Vec<TeamStep>>,
    result: Option<Kept>,
    error: Option<String>,
    created_at: time::OffsetDateTime,
    finished_at: Option<time::OffsetDateTime>,
}

fn status_of(s: &str) -> TeamStatus {
    match s {
        "planning" => TeamStatus::Planning,
        "writing" => TeamStatus::Writing,
        "testing" => TeamStatus::Testing,
        "repairing" => TeamStatus::Repairing,
        "done" => TeamStatus::Done,
        _ => TeamStatus::Failed,
    }
}

impl Row {
    fn run(self) -> sqlx::Result<TeamRun> {
        let r = self;
        Ok(TeamRun {
            id: r.id,
            network_id: r.network_id,
            model: r.model,
            goal: r.goal.0,
            tests: r.tests.map(|t| t.0),
            status: status_of(&r.status),
            plan: r.plan.map(Kept::read).transpose()?,
            steps: r.steps.0,
            result: r.result.map(Kept::read).transpose()?,
            error: r.error,
            created_at: db::unix_ms(r.created_at),
            finished_at: r.finished_at.map(db::unix_ms),
        })
    }
}

macro_rules! columns {
    () => {
        "id, network_id, model, goal, tests, status, plan, steps, result, error, created_at, finished_at"
    };
}

pub async fn get(db: &PgPool, id: Uuid) -> sqlx::Result<Option<TeamRun>> {
    let row: Option<Row> = sqlx::query_as(concat!(
        "SELECT ",
        columns!(),
        " FROM team_runs WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(db)
    .await?;
    row.map(Row::run).transpose()
}

async fn list(db: &PgPool, network_id: Uuid) -> sqlx::Result<Vec<TeamRun>> {
    let rows: Vec<Row> = sqlx::query_as(concat!(
        "SELECT ",
        columns!(),
        " FROM team_runs WHERE network_id = $1 ORDER BY created_at DESC LIMIT 100"
    ))
    .bind(network_id)
    .fetch_all(db)
    .await?;
    rows.into_iter().map(Row::run).collect()
}

async fn set_status(db: &PgPool, id: Uuid, status: &str) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE team_runs SET status = $2 WHERE id = $1 AND status NOT IN ('done', 'failed')",
    )
    .bind(id)
    .bind(status)
    .execute(db)
    .await?;
    Ok(())
}

async fn add_step(db: &PgPool, id: Uuid, step: &TeamStep) -> sqlx::Result<()> {
    sqlx::query("UPDATE team_runs SET steps = steps || $2 WHERE id = $1")
        .bind(id)
        .bind(Jsonb(vec![step]))
        .execute(db)
        .await?;
    Ok(())
}

/// What a run holds, as it is stored (spec 0054).
fn sealed(value: &(impl serde::Serialize + ?Sized)) -> sqlx::Result<serde_json::Value> {
    let value = serde_json::to_value(value).map_err(|e| sqlx::Error::Encode(e.into()))?;
    Ok(seal::private(&value).into_owned())
}

async fn set_plan(db: &PgPool, id: Uuid, plan: &[TeamPart]) -> sqlx::Result<()> {
    sqlx::query("UPDATE team_runs SET plan = $2 WHERE id = $1")
        .bind(id)
        .bind(sealed(plan)?)
        .execute(db)
        .await?;
    Ok(())
}

/// Ends a run, unless it already ended (a cancel that came first wins).
async fn finish(
    db: &PgPool,
    id: Uuid,
    result: Option<&TeamResult>,
    error: Option<&str>,
) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE team_runs SET status = $2, result = $3, error = $4, finished_at = now()
         WHERE id = $1 AND status NOT IN ('done', 'failed')",
    )
    .bind(id)
    .bind(if error.is_some() { "failed" } else { "done" })
    .bind(result.map(sealed).transpose()?)
    .bind(error)
    .execute(db)
    .await?;
    Ok(())
}

/// Runs in progress when the coordinator stopped are failed when it starts again: their
/// phase jobs are not resumed.
pub async fn fail_interrupted(db: &PgPool) -> sqlx::Result<u64> {
    let done = sqlx::query(
        "UPDATE team_runs SET status = 'failed', error = $1, finished_at = now()
         WHERE status NOT IN ('done', 'failed')",
    )
    .bind(INTERRUPTED)
    .execute(db)
    .await?;
    Ok(done.rows_affected())
}

// ---------------------------------------------------------------------------------------
// Running a run

/// Why a run stopped early.
enum Stop {
    /// Its owner cancelled it.
    Cancelled,
    /// With this reason.
    Failed(String),
}

impl From<sqlx::Error> for Stop {
    fn from(e: sqlx::Error) -> Self {
        Stop::Failed(format!("the database: {e}"))
    }
}

impl From<AppError> for Stop {
    fn from(e: AppError) -> Self {
        Stop::Failed(e.to_string())
    }
}

struct Run {
    state: AppState,
    id: Uuid,
    network_id: Uuid,
    model: String,
    goal: String,
    tests: Option<String>,
}

impl Run {
    async fn cancelled(&self) -> sqlx::Result<bool> {
        let status: Option<String> =
            sqlx::query_scalar("SELECT status FROM team_runs WHERE id = $1")
                .bind(self.id)
                .fetch_optional(&self.state.db)
                .await?;
        Ok(status.as_deref() == Some("failed"))
    }

    /// Waits for `job` to end; stops early if the run is cancelled (the job is then
    /// cancelled too) or the wait runs out.
    async fn wait(&self, job: Uuid, limit: Duration) -> Result<JobSummary, Stop> {
        let started = Instant::now();
        loop {
            if self.cancelled().await? {
                let _ = crate::api::cancel(&self.state, job).await;
                return Err(Stop::Cancelled);
            }
            match db::get_job(&self.state.db, job).await? {
                Some(j) if j.status == JobStatus::Done || j.status == JobStatus::Failed => {
                    return Ok(j);
                }
                Some(_) => {}
                None => return Err(Stop::Failed("a job of the run disappeared".into())),
            }
            if started.elapsed() > limit {
                let _ = crate::api::cancel(&self.state, job).await;
                return Err(Stop::Failed(
                    "the network's computers did not finish a phase in time".into(),
                ));
            }
            tokio::time::sleep(POLL).await;
        }
    }

    async fn step(&self, phase: &str, wave: Option<u32>, job: Uuid) -> sqlx::Result<()> {
        add_step(
            &self.state.db,
            self.id,
            &TeamStep {
                phase: phase.into(),
                wave,
                job_id: job,
            },
        )
        .await
    }

    /// Starts a job of the run's network as its admins would.
    async fn start(&self, template: &str, params: Value) -> Result<JobSummary, Stop> {
        let body = CreateJob {
            template: template.into(),
            params,
            quorum: Some(checks(&self.state)),
            public: None,
        };
        Ok(networks::start_job(&self.state, &access(self.network_id), &body).await?)
    }

    /// The plan, asked for again once if the first answer is not one.
    async fn plan(&self) -> Result<Vec<TeamPart>, Stop> {
        let mut messages = vec![
            json!({"role": "system", "content": PLANNER}),
            json!({"role": "user", "content": match &self.tests {
                Some(t) => format!("The goal: {}\n\nThe finished module must pass these tests:\n```python\n{}\n```", self.goal.trim(), t.trim_end()),
                None => format!("The goal: {}", self.goal.trim()),
            }}),
        ];
        let mut last = String::new();
        for _ in 0..2 {
            let request = json!({
                "model": self.model,
                "messages": messages,
                "temperature": 0.2,
                "max_tokens": 6144,
                "response_format": {"type": "json_object"},
                "chat_template_kwargs": {"enable_thinking": false},
            });
            let template = templates::get(protocol::templates::chat::ID).expect("registered");
            let units = template.template.split(&request).map_err(Stop::Failed)?;
            let job = db::create_job(
                &self.state.db,
                db::NewJob::new(self.network_id, template, &units[0], units.clone(), 1),
            )
            .await?;
            self.state.publish(
                self.network_id,
                DashboardEvent::JobUpdated { job: job.clone() },
            );
            self.step("plan", None, job.id).await?;
            let done = self.wait(job.id, PLAN_WAIT).await?;
            let answer = done.result.ok_or_else(|| {
                Stop::Failed(done.error.unwrap_or_else(|| "no device could plan".into()))
            })?;
            if let Some(e) = answer.get("error") {
                return Err(Stop::Failed(format!("the model refused to plan: {e}")));
            }
            let content = answer
                .pointer("/choices/0/message/content")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            match parse_plan(&content) {
                Ok(parts) => return Ok(parts),
                Err(reason) => {
                    last = reason.clone();
                    messages.push(json!({"role": "assistant", "content": content}));
                    messages.push(json!({"role": "user", "content": format!("That is not a valid plan: {reason}. Answer again with the whole plan as JSON only.")}));
                }
            }
        }
        Err(Stop::Failed(format!(
            "the model gave no valid plan: {last}"
        )))
    }

    /// Writes `which` parts in one code job and checks them; returns, per part, its code
    /// and its check (passed, total, failing messages).
    async fn write(
        &self,
        parts: &[TeamPart],
        which: &[usize],
        code_of: &BTreeMap<usize, String>,
        failures: &BTreeMap<usize, String>,
        wave: u32,
    ) -> Result<BTreeMap<usize, Written>, Stop> {
        let tasks: Vec<code::Task> = which
            .iter()
            .map(|&i| {
                let used: Vec<String> = all_uses(parts, i)
                    .into_iter()
                    .filter_map(|u| code_of.get(&u).cloned())
                    .collect();
                let used = merge(
                    &used
                        .into_iter()
                        .map(|c| (String::new(), c))
                        .collect::<Vec<_>>(),
                )
                .lines()
                .filter(|l| !l.starts_with("# part: "))
                .collect::<Vec<_>>()
                .join("\n");
                code::Task {
                    id: parts[i].name.clone(),
                    statement: statement(
                        &self.goal,
                        &parts[i],
                        &used,
                        failures.get(&i).map(String::as_str),
                    ),
                    visible: parts[i].tests.clone(),
                    hidden: prefixed(&parts[i].checks, "check"),
                }
            })
            .collect();
        let params = serde_json::to_value(code::JobParams {
            model: self.model.clone(),
            tasks,
            rounds: Some(ROUNDS),
        })
        .expect("plain structs serialise");
        let job = self.start(code::ID, params).await?;
        self.step("write", Some(wave), job.id).await?;
        let written = self.wait(job.id, WRITE_WAIT).await?;
        let result: code::JobResult = written
            .result
            .and_then(|r| serde_json::from_value(r).ok())
            .ok_or_else(|| {
                Stop::Failed(format!(
                    "the parts of wave {wave} were not written: {}",
                    written.error.unwrap_or_default()
                ))
            })?;
        let writers = agreed(&self.state.db, job.id).await?;
        let check_job = result
            .check_job
            .ok_or_else(|| Stop::Failed("the written parts were not checked".into()))?;
        self.step("check", Some(wave), check_job).await?;
        let checked = self.wait(check_job, TEST_WAIT).await?;
        let verdicts: pytest::JobResult = checked
            .result
            .and_then(|r| serde_json::from_value(r).ok())
            .ok_or_else(|| {
                Stop::Failed(format!(
                    "the parts of wave {wave} could not be checked: {}",
                    checked.error.unwrap_or_default()
                ))
            })?;
        let checkers = agreed(&self.state.db, check_job).await?;
        let mut out = BTreeMap::new();
        for &i in which {
            let name = &parts[i].name;
            let code = result
                .tasks
                .iter()
                .find(|t| &t.id == name)
                .map(|t| t.solution.clone())
                .unwrap_or_default();
            let verdict = verdicts.tasks.iter().find(|t| &t.id == name);
            out.insert(
                i,
                Written {
                    code,
                    written_by: writers
                        .get(name)
                        .and_then(|w| w.first().cloned())
                        .unwrap_or_default(),
                    checked_by: checkers.get(name).cloned().unwrap_or_default(),
                    passed: verdict.map_or(0, |v| v.passed),
                    total: verdict.map_or(0, |v| v.total),
                    solved: verdict.is_some_and(|v| v.solved),
                    failures: verdict.map(failing).unwrap_or_default(),
                },
            );
        }
        Ok(out)
    }

    /// Tests `module` against `tests` on the network's sandboxes.
    async fn test(
        &self,
        module: &str,
        tests: &str,
        phase: &str,
    ) -> Result<pytest::TaskResult, Stop> {
        let params = json!({"tasks": [{"id": "module", "solution": module, "tests": tests}]});
        let job = self.start(pytest::ID, params).await?;
        self.step(phase, None, job.id).await?;
        let done = self.wait(job.id, TEST_WAIT).await?;
        let result: pytest::JobResult = done
            .result
            .and_then(|r| serde_json::from_value(r).ok())
            .ok_or_else(|| {
                Stop::Failed(format!(
                    "the module could not be tested: {}",
                    done.error.unwrap_or_default()
                ))
            })?;
        result
            .tasks
            .into_iter()
            .next()
            .ok_or_else(|| Stop::Failed("the test job had no verdict".into()))
    }

    async fn go(&self) -> Result<TeamResult, Stop> {
        let parts = self.plan().await?;
        set_plan(&self.state.db, self.id, &parts).await?;
        set_status(&self.state.db, self.id, "writing").await?;
        let waves = waves(&parts).map_err(Stop::Failed)?;
        let mut code_of = BTreeMap::new();
        let mut results: BTreeMap<usize, (Written, u32, bool)> = BTreeMap::new();
        for (w, wave) in waves.iter().enumerate() {
            let w = w as u32 + 1;
            let mut written = self
                .write(&parts, wave, &code_of, &BTreeMap::new(), w)
                .await?;
            let failed: Vec<usize> = written
                .iter()
                .filter(|(_, r)| !r.solved)
                .map(|(i, _)| *i)
                .collect();
            let mut rewritten = HashSet::new();
            if !failed.is_empty() {
                let failures: BTreeMap<usize, String> = failed
                    .iter()
                    .map(|i| (*i, written[i].failures.clone()))
                    .collect();
                let again = self.write(&parts, &failed, &code_of, &failures, w).await?;
                for (i, r) in again {
                    // The second version is kept if it passes more checks.
                    if r.passed > written[&i].passed {
                        rewritten.insert(i);
                        written.insert(i, r);
                    }
                }
            }
            for (i, r) in written {
                code_of.insert(i, r.code.clone());
                results.insert(i, (r, w, rewritten.contains(&i)));
            }
        }
        let ordered: Vec<(String, String)> = waves
            .iter()
            .flatten()
            .map(|&i| (parts[i].name.clone(), code_of[&i].clone()))
            .collect();
        let mut module = merge(&ordered);
        set_status(&self.state.db, self.id, "testing").await?;
        let tests = whole_tests(self.tests.as_deref(), &parts);
        let mut verdict = self.test(&module, &tests, "test").await?;
        let mut repaired = false;
        if !verdict.solved {
            set_status(&self.state.db, self.id, "repairing").await?;
            if let Some(fixed) = self.repair(&module, &tests, &parts, &verdict).await? {
                let again = self.test(&fixed, &tests, "test").await?;
                if again.passed > verdict.passed {
                    module = fixed;
                    verdict = again;
                    repaired = true;
                }
            }
        }
        let parts_out: Vec<TeamPartResult> = waves
            .iter()
            .flatten()
            .map(|&i| {
                let (r, wave, rewritten) = &results[&i];
                TeamPartResult {
                    name: parts[i].name.clone(),
                    wave: *wave,
                    written_by: r.written_by.clone(),
                    checked_by: r.checked_by.clone(),
                    passed: r.passed,
                    total: r.total,
                    rewritten: *rewritten,
                }
            })
            .collect();
        let computers = computers(&self.state.db, self.id).await?;
        Ok(TeamResult {
            module,
            solved: verdict.solved,
            passed: verdict.passed,
            total: verdict.total,
            failures: verdict
                .results
                .iter()
                .filter(|o| o.outcome != "pass")
                .map(|o| TeamFailure {
                    name: o.name.clone(),
                    outcome: o.outcome.clone(),
                    message: o.message.clone(),
                })
                .collect(),
            repaired,
            parts: parts_out,
            computers,
        })
    }

    /// One repair of the whole module by one writer, told the failing tests; it keeps
    /// every part's checks passing (hidden from it).
    async fn repair(
        &self,
        module: &str,
        tests: &str,
        parts: &[TeamPart],
        verdict: &pytest::TaskResult,
    ) -> Result<Option<String>, Stop> {
        let statement = format!(
            "A team wrote this Python module for the goal: {}\n```python\n{}\n```\nThese tests of the whole module fail:\n{}\nReturn the whole module, fixed, as solution.py. Keep every function's name, and its behaviour where the tests do not show it to be wrong.",
            self.goal.trim(),
            module.trim_end(),
            failing(verdict)
        );
        if statement.len() > code::MAX_STATEMENT_BYTES {
            return Ok(None);
        }
        let params = serde_json::to_value(code::JobParams {
            model: self.model.clone(),
            tasks: vec![code::Task {
                id: "module".into(),
                statement,
                visible: tests.to_owned(),
                hidden: all_checks(parts),
            }],
            rounds: Some(ROUNDS),
        })
        .expect("plain structs serialise");
        let job = self.start(code::ID, params).await?;
        self.step("repair", None, job.id).await?;
        let done = self.wait(job.id, WRITE_WAIT).await?;
        Ok(done
            .result
            .and_then(|r| serde_json::from_value::<code::JobResult>(r).ok())
            .and_then(|r| r.tasks.into_iter().next())
            .map(|t| t.solution)
            .filter(|s| !s.trim().is_empty()))
    }
}

/// A written part and its check.
struct Written {
    code: String,
    written_by: String,
    checked_by: Vec<String>,
    passed: u32,
    total: u32,
    solved: bool,
    failures: String,
}

/// The failing tests of a verdict, one per line.
fn failing(v: &pytest::TaskResult) -> String {
    v.results
        .iter()
        .filter(|o| o.outcome != "pass")
        .map(|o| {
            let m: String = o.message.chars().take(400).collect();
            format!("- {} {}: {}", o.outcome, o.name, m.trim())
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Per task id of `job`, the computers whose results are the accepted one, the earliest
/// first: the one that wrote it, then those that agreed.
async fn agreed(db: &PgPool, job: Uuid) -> sqlx::Result<HashMap<String, Vec<String>>> {
    let rows: Vec<(Kept, Kept, Kept, String)> = sqlx::query_as(
        "SELECT u.params, u.output, l.output,
                coalesce(nullif(d.name, ''), 'Компютър ' || d.number, d.vendor || ' ' || d.architecture)
         FROM units u JOIN leases l ON l.unit_id = u.id
         JOIN workers w ON w.id = l.worker_id JOIN devices d ON d.id = w.device_id
         WHERE u.job_id = $1 AND NOT l.honeypot
           AND l.completed_at IS NOT NULL AND l.output IS NOT NULL AND u.output IS NOT NULL
         ORDER BY l.completed_at",
    )
    .bind(job)
    .fetch_all(db)
    .await?;
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    // Compared here: sealed, the same result looks different every time.
    for (Kept(params), Kept(accepted), Kept(output), name) in rows {
        if let Some(id) = params["id"].as_str()
            && output == accepted
        {
            out.entry(id.to_owned()).or_default().push(name);
        }
    }
    Ok(out)
}

/// Computers that wrote or checked anything of run `id`.
async fn computers(db: &PgPool, id: Uuid) -> sqlx::Result<u32> {
    let n: i64 = sqlx::query_scalar(
        "SELECT count(DISTINCT w.device_id) FROM team_runs r,
             jsonb_array_elements(r.steps) s
         JOIN units u ON u.job_id = (s->>'job_id')::uuid
         JOIN leases l ON l.unit_id = u.id AND l.completed_at IS NOT NULL
         JOIN workers w ON w.id = l.worker_id
         WHERE r.id = $1",
    )
    .bind(id)
    .fetch_one(db)
    .await?;
    Ok(n as u32)
}

/// Starts a run in `network_id`: stored, then run in the background.
pub async fn start(
    state: &AppState,
    network_id: Uuid,
    body: CreateTeam,
) -> Result<TeamRun, AppError> {
    if network_id == PUBLIC_NETWORK {
        return Err(AppError::Forbidden);
    }
    crate::flags::require(&state.db, crate::flags::AI_JOBS, "language-model jobs").await?;
    if templates::chat::model_of(&json!({"model": body.model})).is_none() {
        return Err(AppError::BadRequest(format!(
            "unknown model {:?}",
            body.model
        )));
    }
    if body.goal.trim().is_empty() || body.goal.len() > MAX_GOAL_BYTES {
        return Err(AppError::BadRequest(format!(
            "the goal is 1 to {MAX_GOAL_BYTES} bytes"
        )));
    }
    if let Some(t) = &body.tests
        && (t.len() > MAX_TESTS_BYTES || !has_tests(t))
    {
        return Err(AppError::BadRequest(format!(
            "tests are test_ functions, at most {MAX_TESTS_BYTES} bytes"
        )));
    }

    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO team_runs (id, network_id, model, goal, tests) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(id)
    .bind(network_id)
    .bind(&body.model)
    .bind(seal::text(&body.goal))
    .bind(body.tests.as_deref().map(seal::text))
    .execute(&state.db)
    .await?;
    let run = Run {
        state: state.clone(),
        id,
        network_id,
        model: body.model,
        goal: body.goal,
        tests: body.tests,
    };
    tokio::spawn(async move {
        tracing::info!(run_id = %run.id, network_id = %run.network_id, "team run started");
        let (result, error) = match run.go().await {
            Ok(r) => (Some(r), None),
            Err(Stop::Cancelled) => (None, Some(CANCELLED.to_owned())),
            Err(Stop::Failed(e)) => (None, Some(e)),
        };
        if let Some(e) = &error {
            tracing::warn!(run_id = %run.id, error = %e, "team run ended without a module");
        } else {
            tracing::info!(run_id = %run.id, "team run done");
        }
        if let Err(e) = finish(&run.state.db, run.id, result.as_ref(), error.as_deref()).await {
            tracing::error!(run_id = %run.id, error = %e, "could not store the team run's end");
        }
    });
    get(&state.db, id).await?.ok_or(AppError::NotFound)
}

/// Cancels a run: marked failed at once; its orchestrator then cancels the phase's job.
pub async fn cancel(state: &AppState, id: Uuid) -> sqlx::Result<()> {
    finish(&state.db, id, None, Some(CANCELLED)).await?;
    // The phase's job, in case the orchestrator is between polls.
    if let Some(run) = get(&state.db, id).await?
        && let Some(step) = run.steps.last()
    {
        let _ = crate::api::cancel(state, step.job_id).await;
    }
    Ok(())
}

pub async fn run_in(state: &AppState, network_id: Uuid, id: Uuid) -> Result<TeamRun, AppError> {
    get(&state.db, id)
        .await?
        .filter(|r| r.network_id == network_id)
        .ok_or(AppError::NotFound)
}

// ---------------------------------------------------------------------------------------
// REST

#[utoipa::path(
    operation_id = "teams_start",
    post,
    path = "/api/networks/{id}/teams",
    tag = "teams",
    params(("id" = uuid::Uuid, Path, description = "Network")),
    request_body = protocol::api::CreateTeam,
    responses((status = 201, description = "Started", body = protocol::api::TeamRun), (status = 400, description = "Invalid request", body = protocol::ApiError), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, the public network, or a change from another site", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []), ("api_key" = []))
)]
pub async fn create(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<CreateTeam>,
) -> Result<(StatusCode, Json<TeamRun>), AppError> {
    let access = auth::network_access(&state, &method, &headers, id, Role::Admin).await?;
    Ok((
        StatusCode::CREATED,
        Json(start(&state, access.network_id, body).await?),
    ))
}

#[utoipa::path(
    operation_id = "teams_list",
    get,
    path = "/api/networks/{id}/teams",
    tag = "teams",
    params(("id" = uuid::Uuid, Path, description = "Network")),
    responses((status = 200, description = "The network's latest team runs", body = Vec<protocol::api::TeamRun>), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []), ("api_key" = []))
)]
pub async fn list_runs(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<TeamRun>>, AppError> {
    let access = auth::network_access(&state, &method, &headers, id, Role::Viewer).await?;
    Ok(Json(list(&state.db, access.network_id).await?))
}

#[utoipa::path(
    operation_id = "teams_get",
    get,
    path = "/api/networks/{id}/teams/{run}",
    tag = "teams",
    params(("id" = uuid::Uuid, Path, description = "Network"), ("run" = uuid::Uuid, Path, description = "Team run")),
    responses((status = 200, description = "The run", body = protocol::api::TeamRun), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []), ("api_key" = []))
)]
pub async fn get_run(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path((id, run)): Path<(Uuid, Uuid)>,
) -> Result<Json<TeamRun>, AppError> {
    let access = auth::network_access(&state, &method, &headers, id, Role::Viewer).await?;
    Ok(Json(run_in(&state, access.network_id, run).await?))
}

#[utoipa::path(
    operation_id = "teams_cancel",
    post,
    path = "/api/networks/{id}/teams/{run}/cancel",
    tag = "teams",
    params(("id" = uuid::Uuid, Path, description = "Network"), ("run" = uuid::Uuid, Path, description = "Team run")),
    responses((status = 200, description = "Cancelled (or already ended)", body = protocol::api::TeamRun), (status = 401, description = "Not signed in or unknown API key", body = protocol::ApiError), (status = 403, description = "Role too low, or a change from another site", body = protocol::ApiError), (status = 404, description = "Not found, or not visible to the caller", body = protocol::ApiError)),
    security(("session" = []), ("api_key" = []))
)]
pub async fn cancel_run(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path((id, run)): Path<(Uuid, Uuid)>,
) -> Result<Json<TeamRun>, AppError> {
    let access = auth::network_access(&state, &method, &headers, id, Role::Admin).await?;
    run_in(&state, access.network_id, run).await?;
    cancel(&state, run).await?;
    Ok(Json(run_in(&state, access.network_id, run).await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(name: &str, uses: &[&str]) -> TeamPart {
        TeamPart {
            name: name.into(),
            functions: vec![format!("{name}_f")],
            description: format!("does {name}"),
            uses: uses.iter().map(|s| (*s).into()).collect(),
            tests: format!("def test_{name}():\n    assert {name}_f() == 1\n"),
            checks: format!("def test_{name}_more():\n    assert {name}_f() + 1 == 2\n"),
        }
    }

    fn plan_json(parts: &[TeamPart]) -> String {
        json!({ "parts": parts }).to_string()
    }

    #[test]
    fn a_plan_is_read_from_a_fenced_answer_and_put_in_waves() {
        let parts = [
            part("parse", &[]),
            part("check", &[]),
            part("report", &["parse", "check"]),
        ];
        let answer = format!("Here is the plan:\n```json\n{}\n```", plan_json(&parts));
        let plan = parse_plan(&answer).unwrap();
        assert_eq!(plan.len(), 3);
        assert_eq!(waves(&plan).unwrap(), vec![vec![0, 1], vec![2]]);
        // A chain makes three waves.
        let chain = [part("a", &[]), part("b", &["a"]), part("c", &["b"])];
        assert_eq!(waves(&chain).unwrap(), vec![vec![0], vec![1], vec![2]]);
        assert_eq!(all_uses(&chain, 2), vec![0, 1]);
    }

    #[test]
    fn plans_that_cannot_be_run_are_refused_with_the_reason() {
        let cases: Vec<(String, &str)> = vec![
            ("no json here".into(), "no JSON"),
            (r#"{"parts": []}"#.into(), "1 to 6 parts"),
            (plan_json(&[part("a", &["zzz"])]), "no other part"),
            (plan_json(&[part("a", &["a"])]), "no other part"),
            (plan_json(&[part("a", &["b"]), part("b", &["a"])]), "circle"),
            (plan_json(&[part("a", &[]), part("a", &[])]), "same name"),
            (
                plan_json(&[TeamPart {
                    tests: "assert 1".into(),
                    ..part("a", &[])
                }]),
                "test_ functions",
            ),
            (
                plan_json(&[TeamPart {
                    name: "two words".into(),
                    ..part("a", &[])
                }]),
                "identifier",
            ),
            (
                plan_json(&[
                    part("a", &[]),
                    TeamPart {
                        functions: vec!["a_f".into()],
                        ..part("b", &[])
                    },
                ]),
                "in two parts",
            ),
            (
                plan_json(
                    &vec![part("a", &[]); 1]
                        .iter()
                        .cycle()
                        .take(7)
                        .enumerate()
                        .map(|(i, p)| TeamPart {
                            name: format!("p{i}"),
                            functions: vec![format!("f{i}")],
                            ..p.clone()
                        })
                        .collect::<Vec<_>>(),
                ),
                "1 to 6 parts",
            ),
        ];
        for (answer, why) in cases {
            let e = parse_plan(&answer).unwrap_err();
            assert!(e.contains(why), "{answer}: {e}");
        }
    }

    #[test]
    fn the_merge_keeps_each_definition_once_as_first_written() {
        let parse = "import re\n\ndef parse(s):\n    return re.findall(r'\\d+', s)\n";
        let report = "import re\n\ndef parse(s):\n    return [] # changed by the second writer\n\n@staticmethod\ndef helper():\n    return 1\n\nclass Report:\n    def parse(self):\n        return 2\n\ndef report(s):\n    return len(parse(s))\n";
        let module = merge(&[
            ("parse".into(), parse.into()),
            ("report".into(), report.into()),
        ]);
        assert_eq!(module.matches("def parse(s)").count(), 1);
        assert!(!module.contains("changed by the second writer"));
        assert_eq!(module.matches("import re").count(), 1);
        assert!(module.contains("@staticmethod\ndef helper():"));
        assert!(module.contains("class Report:\n    def parse(self):"));
        assert!(module.contains("# part: parse\n") && module.contains("# part: report\n"));
        assert!(module.find("def report").unwrap() > module.find("def parse").unwrap());
    }

    #[test]
    fn tests_of_several_parts_share_a_file_without_hiding_each_other() {
        let parts = [part("a", &[]), part("b", &[])];
        let whole = whole_tests(None, &parts);
        for name in [
            "test_a_a(",
            "test_a_check_a_more(",
            "test_b_b(",
            "test_b_check_b_more(",
        ] {
            assert!(whole.contains(name), "{name} in {whole}");
        }
        assert_eq!(
            whole_tests(Some("def test_x():\n    pass\n"), &parts),
            "def test_x():\n    pass\n"
        );
        // Tests without test_ functions are not the run's own.
        assert_eq!(whole_tests(Some("x = 1"), &parts), whole);
    }

    #[test]
    fn a_part_that_uses_others_is_given_their_code_to_keep() {
        let p = part("report", &["parse"]);
        let s = statement(
            "summarise timetables",
            &p,
            "def parse_f():\n    return 1\n",
            Some("- fail test_x: AssertionError"),
        );
        assert!(s.contains("summarise timetables"));
        assert!(s.contains("report_f"));
        assert!(s.contains("unchanged") && s.contains("def parse_f()"));
        assert!(s.contains("failed these checks") && s.contains("AssertionError"));
        assert!(!statement("g", &part("a", &[]), "", None).contains("unchanged"));
    }
}
