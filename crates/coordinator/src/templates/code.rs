//! Code written by a language model (spec 0025): one write unit per task, on a device
//! that holds the job's model; a write is not compared with another (a model's text
//! differs between GPUs), so the checks come after: a `pytest` job runs every solution
//! against its visible and hidden tests on two other agents.

use super::Template;
use protocol::templates::code::{
    Catalog, DEFAULT_ROUNDS, ID, JobParams, JobResult, MAX_ROUNDS, MAX_STATEMENT_BYTES, MAX_TASKS,
    TaskResult, UnitOutput, UnitParams, VERSION, needs,
};
use protocol::templates::pytest;
use serde_json::Value;
use std::sync::LazyLock;

pub struct Code;

pub const CATALOG_JSON: &str = include_str!("../../../../templates/code/catalog.json");
static CATALOG: LazyLock<Catalog> =
    LazyLock::new(|| serde_json::from_str(CATALOG_JSON).expect("the code catalog is valid"));

fn parse<T: serde::de::DeserializeOwned>(v: &Value, what: &str) -> Result<T, String> {
    serde_json::from_value(v.clone()).map_err(|e| format!("invalid {what}: {e}"))
}

fn to_value<T: serde::Serialize>(v: &T) -> Value {
    serde_json::to_value(v).expect("plain structs always serialize")
}

/// The `test_*` functions a source defines.
fn test_names(source: &str) -> Vec<&str> {
    source
        .lines()
        .filter_map(|l| l.strip_prefix("def test_"))
        .filter_map(|rest| rest.split('(').next())
        .collect()
}

impl Template for Code {
    fn id(&self) -> &'static str {
        ID
    }

    fn version(&self) -> u32 {
        VERSION
    }

    /// The models and the prompt: a writer with another catalog refuses the units.
    fn kernel_source(&self) -> Option<&'static str> {
        Some(CATALOG_JSON)
    }

    fn needs(&self, params: &Value) -> Option<String> {
        parse::<JobParams>(params, "params")
            .ok()
            .map(|p| needs(&p.model))
    }

    fn fixed_quorum(&self) -> Option<u32> {
        Some(1)
    }

    fn split(&self, params: &Value) -> Result<Vec<Value>, String> {
        let p: JobParams = parse(params, "params")?;
        if !CATALOG.models.iter().any(|m| m.id == p.model) {
            return Err(format!("unknown model {:?}", p.model));
        }
        let rounds = p.rounds.unwrap_or(DEFAULT_ROUNDS);
        if !(1..=MAX_ROUNDS).contains(&rounds) {
            return Err(format!("rounds between 1 and {MAX_ROUNDS}"));
        }
        if p.tasks.is_empty() || p.tasks.len() > MAX_TASKS {
            return Err(format!("between 1 and {MAX_TASKS} tasks"));
        }
        let mut ids = std::collections::HashSet::new();
        for t in &p.tasks {
            if t.id.is_empty() || t.id.len() > 200 {
                return Err("a task's id is 1 to 200 characters".into());
            }
            if !ids.insert(&t.id) {
                return Err(format!("the task id {:?} is used twice", t.id));
            }
            if t.statement.trim().is_empty() || t.statement.len() > MAX_STATEMENT_BYTES {
                return Err(format!(
                    "task {:?}: the statement is 1 to {MAX_STATEMENT_BYTES} bytes",
                    t.id
                ));
            }
            // Both go into one test file at the checks: together within the limit, and
            // no name twice (the second would hide the first).
            if t.visible.len() + t.hidden.len() + 2 > pytest::MAX_SOURCE_BYTES {
                return Err(format!("task {:?}: the tests are over 64 KB", t.id));
            }
            let visible = test_names(&t.visible);
            let hidden = test_names(&t.hidden);
            if visible.is_empty() || hidden.is_empty() {
                return Err(format!(
                    "task {:?} needs visible and hidden test_ functions",
                    t.id
                ));
            }
            if let Some(name) = hidden.iter().find(|n| visible.contains(n)) {
                return Err(format!(
                    "task {:?}: test_{name} is both visible and hidden",
                    t.id
                ));
            }
        }
        Ok(p.tasks
            .iter()
            .map(|t| {
                to_value(&UnitParams {
                    model: p.model.clone(),
                    id: t.id.clone(),
                    statement: t.statement.clone(),
                    visible: t.visible.clone(),
                    rounds,
                })
            })
            .collect())
    }

    fn validate_output(&self, unit_params: &Value, output: &Value) -> Result<(), String> {
        let unit: UnitParams = parse(unit_params, "unit")?;
        let o: UnitOutput = parse(output, "output")?;
        if o.solution.len() > pytest::MAX_SOURCE_BYTES {
            return Err("the solution is over 64 KB".into());
        }
        if o.rounds == 0 || o.rounds > unit.rounds {
            return Err(format!(
                "{} rounds; the unit allows {}",
                o.rounds, unit.rounds
            ));
        }
        if o.visible.len() > pytest::MAX_TESTS
            || o.visible
                .iter()
                .any(|r| r.name.len() > 200 || r.message.len() > pytest::MAX_MESSAGE_BYTES)
        {
            return Err("the visible tests' outcomes are too long".into());
        }
        Ok(())
    }

    /// Never asked: one device writes each task.
    fn agree(&self, _unit_params: &Value, a: &Value, b: &Value) -> bool {
        a == b
    }

    fn aggregate(&self, job_params: &Value, outputs: &[Value]) -> Result<Value, String> {
        let p: JobParams = parse(job_params, "params")?;
        if p.tasks.len() != outputs.len() {
            return Err(format!(
                "{} results for {} tasks",
                outputs.len(),
                p.tasks.len()
            ));
        }
        let tasks = p
            .tasks
            .iter()
            .zip(outputs)
            .map(|(t, o)| {
                let o: UnitOutput = parse(o, "output")?;
                Ok(TaskResult {
                    id: t.id.clone(),
                    visible_passed: o.visible.iter().filter(|r| r.outcome == "pass").count() as u32,
                    visible_total: o.visible.len() as u32,
                    solution: o.solution,
                    rounds: o.rounds,
                    tokens: o.tokens,
                })
            })
            .collect::<Result<_, String>>()?;
        Ok(to_value(&JobResult {
            tasks,
            check_job: None,
        }))
    }

    /// Every solution against its visible and hidden tests.
    fn follow_up(&self, job_params: &Value, result: &Value) -> Option<(&'static str, Value)> {
        let p: JobParams = parse(job_params, "params").ok()?;
        let r: JobResult = parse(result, "result").ok()?;
        let tasks: Vec<pytest::Task> = p
            .tasks
            .iter()
            .zip(&r.tasks)
            .map(|(t, w)| pytest::Task {
                id: t.id.clone(),
                solution: w.solution.clone(),
                tests: format!("{}\n\n{}", t.visible.trim_end(), t.hidden),
            })
            .collect();
        Some((pytest::ID, to_value(&pytest::JobParams { tasks })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn model() -> String {
        CATALOG.models[0].id.clone()
    }

    fn job() -> Value {
        json!({"model": model(), "tasks": [
            {"id": "add", "statement": "Write add(a, b) returning the sum.",
             "visible": "def test_small():\n    assert add(1, 2) == 3\n",
             "hidden": "def test_big():\n    assert add(10**20, 1) == 10**20 + 1\n"},
        ]})
    }

    #[test]
    fn the_writer_never_sees_the_hidden_tests() {
        let units = Code.split(&job()).unwrap();
        assert_eq!(units.len(), 1);
        let text = units[0].to_string();
        assert!(text.contains("test_small"));
        assert!(!text.contains("test_big"), "{text}");
        assert_eq!(units[0]["rounds"], DEFAULT_ROUNDS);
        assert_eq!(Code.needs(&job()), Some(format!("model:{}", model())));
        assert_eq!(Code.fixed_quorum(), Some(1));
    }

    #[test]
    fn the_checks_get_every_test() {
        let units = Code.split(&job()).unwrap();
        let out = json!({"solution": "def add(a, b):\n    return a + b\n", "rounds": 1,
                         "visible": [{"name": "test_small", "outcome": "pass", "message": ""}],
                         "tokens": 40});
        Code.validate_output(&units[0], &out).unwrap();
        let result = Code.aggregate(&job(), &[out]).unwrap();
        let r: JobResult = serde_json::from_value(result.clone()).unwrap();
        assert_eq!(
            (r.tasks[0].visible_passed, r.tasks[0].visible_total),
            (1, 1)
        );
        let (template, params) = Code.follow_up(&job(), &result).unwrap();
        assert_eq!(template, "pytest");
        let tests = params["tasks"][0]["tests"].as_str().unwrap();
        assert!(
            tests.contains("test_small") && tests.contains("test_big"),
            "{tests}"
        );
        assert_eq!(
            params["tasks"][0]["solution"],
            "def add(a, b):\n    return a + b\n"
        );
        // And the follow-up is a job the pytest template accepts.
        super::super::pytest::Pytest.split(&params).unwrap();
    }

    #[test]
    fn refuses_bad_jobs_and_outputs() {
        let mut bad = job();
        bad["model"] = json!("gpt-unknown");
        assert!(Code.split(&bad).is_err());
        let mut bad = job();
        bad["rounds"] = json!(MAX_ROUNDS + 1);
        assert!(Code.split(&bad).is_err());
        let mut bad = job();
        bad["tasks"][0]["hidden"] = json!("def test_small():\n    assert add(0, 0) == 0\n");
        assert!(
            Code.split(&bad)
                .unwrap_err()
                .contains("both visible and hidden")
        );
        let mut bad = job();
        bad["tasks"][0]["hidden"] = json!("assert add(1, 1) == 2\n");
        assert!(Code.split(&bad).is_err());
        let unit = &Code.split(&job()).unwrap()[0];
        let too_many_rounds = json!({"solution": "", "rounds": DEFAULT_ROUNDS + 1,
                                     "visible": [], "tokens": 0});
        assert!(Code.validate_output(unit, &too_many_rounds).is_err());
    }
}
