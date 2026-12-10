//! Python tests (spec 0025): one unit per task, its solution against its tests in the
//! sandbox of a native agent. The coordinator never runs the code: two agents must give
//! the same results, test for test.

use super::Template;
use protocol::templates::pytest::{
    ID, JobParams, JobResult, MAX_MESSAGE_BYTES, MAX_SOURCE_BYTES, MAX_TASKS, MAX_TESTS, NEEDS,
    TaskResult, UnitOutput, VERSION,
};
use serde_json::Value;

pub struct Pytest;

fn parse<T: serde::de::DeserializeOwned>(v: &Value, what: &str) -> Result<T, String> {
    serde_json::from_value(v.clone()).map_err(|e| format!("invalid {what}: {e}"))
}

fn to_value<T: serde::Serialize>(v: &T) -> Value {
    serde_json::to_value(v).expect("plain structs always serialize")
}

const OUTCOMES: [&str; 4] = ["pass", "fail", "error", "not_run"];
const ENDINGS: [&str; 4] = ["exited", "out_of_time", "out_of_memory", "trapped"];

impl Template for Pytest {
    fn id(&self) -> &'static str {
        ID
    }

    fn version(&self) -> u32 {
        VERSION
    }

    /// The sandbox is the kernel: the pin is its runtime (CPython's build, by its hash),
    /// the runner's hash and the limits.
    fn kernel_source(&self) -> Option<&'static str> {
        Some(include_str!("../../../../templates/pytest/runtime.json"))
    }

    fn needs(&self, _params: &Value) -> Option<String> {
        Some(NEEDS.to_owned())
    }

    fn split(&self, params: &Value) -> Result<Vec<Value>, String> {
        let p: JobParams = parse(params, "params")?;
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
            if t.solution.len() > MAX_SOURCE_BYTES || t.tests.len() > MAX_SOURCE_BYTES {
                return Err(format!(
                    "task {:?}: a solution or its tests is over {MAX_SOURCE_BYTES} bytes",
                    t.id
                ));
            }
            if !t.tests.contains("def test_") {
                return Err(format!("task {:?} has no test_ function", t.id));
            }
        }
        Ok(p.tasks.iter().map(to_value).collect())
    }

    fn validate_output(&self, _unit_params: &Value, output: &Value) -> Result<(), String> {
        let o: UnitOutput = parse(output, "output")?;
        if !ENDINGS.contains(&o.ended.as_str()) {
            return Err(format!("unknown ending {:?}", o.ended));
        }
        if o.results.len() > MAX_TESTS {
            return Err(format!("{} results; at most {MAX_TESTS}", o.results.len()));
        }
        for r in &o.results {
            if !OUTCOMES.contains(&r.outcome.as_str()) {
                return Err(format!("unknown outcome {:?}", r.outcome));
            }
            if r.name.len() > 200 || r.message.len() > MAX_MESSAGE_BYTES {
                return Err("a test's name or message is too long".into());
            }
        }
        Ok(())
    }

    /// The two runs agree test for test: the sandbox is deterministic.
    fn agree(&self, _unit_params: &Value, a: &Value, b: &Value) -> bool {
        matches!(
            (parse::<UnitOutput>(a, "output"), parse::<UnitOutput>(b, "output")),
            (Ok(a), Ok(b)) if a == b
        )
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
        let tasks: Vec<TaskResult> = p
            .tasks
            .iter()
            .zip(outputs)
            .map(|(t, o)| {
                let o: UnitOutput = parse(o, "output")?;
                let passed = o.results.iter().filter(|r| r.outcome == "pass").count() as u32;
                // A solution that does not load has one result, "(loading)": an error.
                let total = o.results.len() as u32;
                Ok(TaskResult {
                    id: t.id.clone(),
                    passed,
                    total,
                    solved: total > 0 && passed == total && o.ended == "exited",
                    ended: o.ended,
                    results: o.results,
                })
            })
            .collect::<Result<_, String>>()?;
        Ok(to_value(&JobResult {
            solved: tasks.iter().filter(|t| t.solved).count() as u32,
            tasks,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn job() -> Value {
        json!({"tasks": [
            {"id": "add", "solution": "def add(a, b):\n    return a + b\n",
             "tests": "def test_a():\n    assert add(1, 2) == 3\n"},
            {"id": "sub", "solution": "def sub(a, b):\n    return a + b\n",
             "tests": "def test_b():\n    assert sub(3, 1) == 2\n\ndef test_c():\n    assert sub(1, 1) == 0\n"},
        ]})
    }

    #[test]
    fn splits_checks_and_aggregates() {
        let units = Pytest.split(&job()).unwrap();
        assert_eq!(units.len(), 2);
        assert_eq!(units[0]["id"], "add");
        let ok = json!({"results": [{"name": "test_a", "outcome": "pass", "message": ""}], "ended": "exited"});
        let half = json!({"results": [
            {"name": "test_b", "outcome": "fail", "message": "AssertionError: "},
            {"name": "test_c", "outcome": "fail", "message": "AssertionError: "}], "ended": "exited"});
        Pytest.validate_output(&units[0], &ok).unwrap();
        assert!(Pytest.agree(&units[0], &ok, &ok.clone()));
        assert!(!Pytest.agree(&units[1], &half, &ok));
        let r: JobResult =
            serde_json::from_value(Pytest.aggregate(&job(), &[ok, half]).unwrap()).unwrap();
        assert_eq!(r.solved, 1);
        assert!(r.tasks[0].solved);
        assert_eq!(
            (r.tasks[1].passed, r.tasks[1].total, r.tasks[1].solved),
            (0, 2, false)
        );
    }

    #[test]
    fn refuses_bad_jobs_and_outputs() {
        assert!(Pytest.split(&json!({"tasks": []})).is_err());
        assert!(
            Pytest
                .split(&json!({"tasks": [{"id": "x", "solution": "", "tests": "assert 1"}]}))
                .is_err()
        );
        let twice = json!({"tasks": [
            {"id": "x", "solution": "", "tests": "def test_a(): pass"},
            {"id": "x", "solution": "", "tests": "def test_a(): pass"}]});
        assert!(Pytest.split(&twice).is_err());
        let unit = &Pytest.split(&job()).unwrap()[0];
        for bad in [
            json!({"results": [], "ended": "exploded"}),
            json!({"results": [{"name": "t", "outcome": "maybe", "message": ""}], "ended": "exited"}),
            json!({"results": [{"name": "t", "outcome": "pass", "message": "x".repeat(3000)}], "ended": "exited"}),
        ] {
            assert!(Pytest.validate_output(unit, &bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_run_cut_short_is_not_solved() {
        let unit = Pytest.split(&job()).unwrap();
        let cut = json!({"results": [{"name": "test_a", "outcome": "pass", "message": ""}], "ended": "out_of_time"});
        let ok = json!({"results": [
            {"name": "test_b", "outcome": "pass", "message": ""},
            {"name": "test_c", "outcome": "pass", "message": ""}], "ended": "exited"});
        let r: JobResult =
            serde_json::from_value(Pytest.aggregate(&job(), &[cut, ok]).unwrap()).unwrap();
        assert!(!r.tasks[0].solved);
        assert!(r.tasks[1].solved);
        assert_eq!(unit.len(), 2);
    }
}
