//! Runs Python in WebAssembly for the coding agent (spec 0025): CPython compiled to WASI
//! preview 1 (Brett Cannon's builds, `scripts/fetch-python-wasi.sh`), under wasmtime.
//!
//! What a program run here can reach: its own folder (a fresh temporary one per run, the
//! only writable place) and the standard library (read-only). No network (WASI preview 1
//! has no sockets, and none are granted), no other file, no environment. The clock and
//! the random generator it sees are fixed, so the same program gives the same output on
//! every machine. Memory, CPU work (fuel) and output are capped.

use anyhow::bail;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;
use wasmtime::{Config, Engine, Linker, Module, Store, StoreLimits, StoreLimitsBuilder};
use wasmtime_wasi::p1::{self, WasiP1Ctx};
use wasmtime_wasi::p2::pipe::MemoryOutputPipe;
use wasmtime_wasi::{FsPerms, HostMonotonicClock, HostWallClock, I32Exit, WasiCtxBuilder};

/// The limits of one run.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub memory_bytes: usize,
    /// WebAssembly instructions, roughly: about 10 s of a laptop's work by default.
    pub fuel: u64,
    /// Each of stdout and stderr.
    pub output_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            memory_bytes: 256 << 20,
            fuel: 20_000_000_000,
            output_bytes: 64 << 10,
        }
    }
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Ended {
    /// The program exited with this code.
    Exited { code: i32 },
    /// It used all its fuel.
    OutOfTime,
    /// It wanted more memory than allowed.
    OutOfMemory,
    /// It trapped otherwise (a crash inside the interpreter).
    Trapped { message: String },
}

#[derive(Debug, Clone)]
pub struct Run {
    pub ended: Ended,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    /// The files the program left in its folder, by name (top level only).
    pub files: Vec<(String, Vec<u8>)>,
}

/// CPython for WASI, compiled once, ready to run programs.
pub struct Python {
    engine: Engine,
    module: Module,
    stdlib: PathBuf,
}

/// The time the program sees: always 2026-01-01 00:00:00 UTC.
struct FixedWallClock;
impl HostWallClock for FixedWallClock {
    fn resolution(&self) -> Duration {
        Duration::from_secs(1)
    }
    fn now(&self) -> Duration {
        Duration::from_secs(1_767_225_600)
    }
}

/// A monotonic clock that never moves.
struct FixedMonotonicClock;
impl HostMonotonicClock for FixedMonotonicClock {
    fn resolution(&self) -> u64 {
        1_000_000_000
    }
    fn now(&self) -> u64 {
        0
    }
}

struct State {
    wasi: WasiP1Ctx,
    limits: StoreLimits,
}

impl Python {
    /// Loads `dir/python.wasm` with its standard library `dir/lib`. Compiling it takes a
    /// few seconds; with `cache`, later loads reuse the compiled code from that folder.
    pub fn load(dir: &Path, cache: Option<&Path>) -> anyhow::Result<Self> {
        let mut config = Config::new();
        config.consume_fuel(true);
        if let Some(cache) = cache {
            let mut c = wasmtime::CacheConfig::new();
            c.with_directory(cache);
            config.cache(Some(wasmtime::Cache::new(c)?));
        }
        let engine = Engine::new(&config)?;
        let wasm = dir.join("python.wasm");
        let module = Module::from_file(&engine, &wasm)
            .map_err(|e| anyhow::anyhow!("compiling {}: {e:#}", wasm.display()))?;
        let stdlib = dir.join("lib");
        anyhow::ensure!(
            stdlib.is_dir(),
            "no standard library at {}",
            stdlib.display()
        );
        Ok(Self {
            engine,
            module,
            stdlib,
        })
    }

    /// Runs `python -I -S -B <script>` with `files` in a fresh folder (the guest's
    /// `/work`), the script one of them.
    pub fn run(
        &self,
        files: &[(&str, &[u8])],
        script: &str,
        limits: Limits,
    ) -> anyhow::Result<Run> {
        for (name, _) in files {
            anyhow::ensure!(
                !name.is_empty() && !name.contains(['/', '\\']) && *name != "." && *name != "..",
                "file names are plain: {name:?}"
            );
        }
        let work = tempdir()?;
        for (name, bytes) in files {
            std::fs::write(work.path.join(name), bytes)?;
        }
        let stdout = MemoryOutputPipe::new(limits.output_bytes);
        let stderr = MemoryOutputPipe::new(limits.output_bytes);
        let wasi = WasiCtxBuilder::new()
            .args(&["python", "-I", "-S", "-B", &format!("/work/{script}")])
            .env("PYTHONHASHSEED", "0")
            .preopened_dir(&self.stdlib, "/lib", FsPerms::ReadOnly)?
            .preopened_dir(&work.path, "/work", FsPerms::ReadWrite)?
            .stdout(stdout.clone())
            .stderr(stderr.clone())
            .wall_clock(FixedWallClock)
            .monotonic_clock(FixedMonotonicClock)
            .secure_random(wasmtime_wasi::Deterministic::new(vec![42, 7, 99, 13]))
            .insecure_random(wasmtime_wasi::Deterministic::new(vec![42, 7, 99, 13]))
            .insecure_random_seed(42)
            .build_p1();
        let mut store = Store::new(
            &self.engine,
            State {
                wasi,
                limits: StoreLimitsBuilder::new()
                    .memory_size(limits.memory_bytes)
                    .instances(1)
                    .build(),
            },
        );
        store.limiter(|s| &mut s.limits);
        store.set_fuel(limits.fuel)?;
        let mut linker: Linker<State> = Linker::new(&self.engine);
        p1::add_to_linker_sync(&mut linker, |s| &mut s.wasi)?;
        let instance = linker.instantiate(&mut store, &self.module)?;
        let start = instance.get_typed_func::<(), ()>(&mut store, "_start")?;
        let ended = match start.call(&mut store, ()) {
            Ok(()) => Ended::Exited { code: 0 },
            Err(e) => {
                if let Some(exit) = e.downcast_ref::<I32Exit>() {
                    Ended::Exited { code: exit.0 }
                } else if let Some(trap) = e.downcast_ref::<wasmtime::Trap>() {
                    match trap {
                        wasmtime::Trap::OutOfFuel => Ended::OutOfTime,
                        wasmtime::Trap::MemoryOutOfBounds | wasmtime::Trap::AllocationTooLarge => {
                            Ended::OutOfMemory
                        }
                        other => Ended::Trapped {
                            message: other.to_string(),
                        },
                    }
                } else {
                    let message = format!("{e:#}");
                    // A refused memory.grow surfaces as a failed allocation inside CPython
                    // (a MemoryError, exit 1) or as this error.
                    if message.contains("memory") && message.contains("limit") {
                        Ended::OutOfMemory
                    } else {
                        Ended::Trapped { message }
                    }
                }
            }
        };
        let mut files = Vec::new();
        for entry in std::fs::read_dir(&work.path)? {
            let entry = entry?;
            if entry.file_type()?.is_file() {
                files.push((
                    entry.file_name().to_string_lossy().into_owned(),
                    std::fs::read(entry.path())?,
                ));
            }
        }
        files.sort();
        Ok(Run {
            ended,
            stdout: stdout.contents().to_vec(),
            stderr: stderr.contents().to_vec(),
            files,
        })
    }
}

/// A folder removed when dropped.
struct TempDir {
    path: PathBuf,
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn tempdir() -> anyhow::Result<TempDir> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let path = std::env::temp_dir().join(format!(
        "swarm-sandbox-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    if path.exists() {
        bail!("{} exists", path.display());
    }
    std::fs::create_dir(&path)?;
    Ok(TempDir { path })
}

/// How one test went.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestResult {
    pub name: String,
    /// `pass`, `fail` (an assertion), `error` (another exception) or `not_run` (the time
    /// ran out before it, or the tests could not be loaded).
    pub outcome: String,
    /// The assertion's or exception's message, at most 2 KB.
    pub message: String,
}

/// The test runner: imports the solution, runs each `test_*` function of the tests in
/// name order, and writes the results to `results.json` after each, so a run cut short
/// still reports the tests it finished.
const RUNNER: &str = r#"
import json, sys
sys.path.insert(0, "/work")
results = []
def save():
    with open("/work/results.json", "w") as f:
        json.dump(results, f)
def short(e):
    text = f"{type(e).__name__}: {e}"
    return text[:2048]
save()
ns = {"__name__": "tests"}
try:
    with open("/work/tests.py") as f:
        source = f.read()
    exec(compile("from solution import *\n" + source, "tests.py", "exec"), ns)
except BaseException as e:
    results.append({"name": "(loading)", "outcome": "error", "message": short(e)})
    save()
    sys.exit(0)
names = sorted(k for k, v in ns.items() if k.startswith("test_") and callable(v))
results.extend({"name": n, "outcome": "not_run", "message": ""} for n in names)
save()
for i, n in enumerate(names):
    try:
        ns[n]()
        results[i] = {"name": n, "outcome": "pass", "message": ""}
    except AssertionError as e:
        results[i] = {"name": n, "outcome": "fail", "message": short(e)}
    except BaseException as e:
        results[i] = {"name": n, "outcome": "error", "message": short(e)}
    save()
"#;

/// The results of `tests` (Python source with `test_*` functions) against `solution`
/// (Python source), and how the run ended.
pub fn run_tests(
    python: &Python,
    solution: &str,
    tests: &str,
    limits: Limits,
) -> anyhow::Result<(Vec<TestResult>, Ended)> {
    let run = python.run(
        &[
            ("solution.py", solution.as_bytes()),
            ("tests.py", tests.as_bytes()),
            ("runner.py", RUNNER.as_bytes()),
        ],
        "runner.py",
        limits,
    )?;
    let results = run
        .files
        .iter()
        .find(|(n, _)| n == "results.json")
        .and_then(|(_, b)| serde_json::from_slice::<Vec<TestResult>>(b).ok())
        .unwrap_or_default();
    Ok((results, run.ended))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::OnceLock;

    /// The runtime from `SWARM_PYTHON_WASI` (a folder made by
    /// scripts/fetch-python-wasi.sh); tests skip without it, unless `SWARM_REQUIRE_SANDBOX=1`.
    fn python() -> Option<&'static Python> {
        static PY: OnceLock<Option<Python>> = OnceLock::new();
        PY.get_or_init(|| {
            let dir = std::env::var_os("SWARM_PYTHON_WASI").map(PathBuf::from);
            match dir {
                Some(dir) => Some(
                    Python::load(
                        &dir,
                        Some(&std::env::temp_dir().join("swarm-sandbox-cache")),
                    )
                    .expect("loading CPython for WASI"),
                ),
                None => {
                    assert!(
                        !std::env::var("SWARM_REQUIRE_SANDBOX").is_ok_and(|v| v == "1"),
                        "SWARM_REQUIRE_SANDBOX=1 but SWARM_PYTHON_WASI is not set"
                    );
                    None
                }
            }
        })
        .as_ref()
    }

    fn run_py(code: &str) -> Run {
        python()
            .unwrap()
            .run(
                &[("main.py", code.as_bytes())],
                "main.py",
                Limits::default(),
            )
            .unwrap()
    }

    fn out(r: &Run) -> String {
        String::from_utf8_lossy(&r.stdout).trim().to_owned()
    }

    #[test]
    fn runs_python_and_its_tests() {
        let Some(py) = python() else { return };
        let r = run_py("print(sum(range(10)))");
        assert_eq!(
            r.ended,
            Ended::Exited { code: 0 },
            "{}",
            String::from_utf8_lossy(&r.stderr)
        );
        assert_eq!(out(&r), "45");
        let solution = "def add(a, b):\n    return a + b\n";
        let tests = "def test_small():\n    assert add(1, 2) == 3\n\ndef test_wrong():\n    assert add(1, 1) == 3, 'one and one'\n\ndef test_error():\n    add(1)\n";
        let (results, ended) = run_tests(py, solution, tests, Limits::default()).unwrap();
        assert_eq!(ended, Ended::Exited { code: 0 });
        let got: Vec<(&str, &str)> = results
            .iter()
            .map(|r| (r.name.as_str(), r.outcome.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                ("test_error", "error"),
                ("test_small", "pass"),
                ("test_wrong", "fail")
            ]
        );
        assert!(results[2].message.contains("one and one"));
        assert!(results[0].message.contains("TypeError"));
        // A solution that does not even load.
        let (results, _) = run_tests(py, "def add(:\n", tests, Limits::default()).unwrap();
        assert_eq!(results[0].name, "(loading)");
        assert_eq!(results[0].outcome, "error");
    }

    /// The same program gives the same output on every run: fixed clock, fixed random,
    /// fixed hash seed.
    #[test]
    fn deterministic() {
        if python().is_none() {
            return;
        }
        let code = "import time, random, os\nprint(time.time(), random.random(), os.urandom(4).hex(), hash('swarm'), sorted({'b','a','c'}))";
        let a = run_py(code);
        let b = run_py(code);
        assert_eq!(
            a.ended,
            Ended::Exited { code: 0 },
            "{}",
            String::from_utf8_lossy(&a.stderr)
        );
        assert_eq!(out(&a), out(&b));
        assert!(out(&a).starts_with("1767225600.0 "), "{}", out(&a));
    }

    /// Nothing outside its folder: not the host's files, not the network, not a way out
    /// of the folder, not the host's environment.
    #[test]
    fn cannot_escape() {
        if python().is_none() {
            return;
        }
        let secret = std::env::temp_dir().join("swarm-sandbox-secret.txt");
        std::fs::write(&secret, "secret").unwrap();
        // Each must be refused (an exception).
        let refused = [
            format!("open({:?}).read()", secret.display().to_string()),
            "open('/etc/passwd').read()".to_owned(),
            "open('/work/../../etc/hosts').read()".to_owned(),
            "open('/lib/../../etc/hosts').read()".to_owned(),
            "open('/lib/python3.15/os.py', 'a').write('x')".to_owned(),
            "open('/lib/new.py', 'w').write('x')".to_owned(),
            "import socket; socket.create_connection(('1.1.1.1', 80), timeout=1)".to_owned(),
            "import subprocess; subprocess.run(['ls'])".to_owned(),
            "import os; os.system('ls')".to_owned(),
        ];
        for code in &refused {
            let r = run_py(&format!(
                "try:\n    exec({code:?})\n    print('REACHED')\nexcept BaseException as e:\n    print('REFUSED', type(e).__name__)\n"
            ));
            let o = out(&r);
            assert!(
                o.starts_with("REFUSED"),
                "{code}: {o} {}",
                String::from_utf8_lossy(&r.stderr)
            );
        }
        // Not even the root's listing, and no environment of the host's.
        let r = run_py(
            "import os\ntry:\n    os.listdir('/')\n    print('LISTED')\nexcept OSError as e:\n    print('REFUSED')\nprint(os.environ.get('HOME'), os.environ.get('PATH'))",
        );
        assert_eq!(
            out(&r),
            "REFUSED\nNone None",
            "{}",
            String::from_utf8_lossy(&r.stderr)
        );
        let _ = std::fs::remove_file(secret);
    }

    /// An endless loop runs out of time, a huge allocation out of memory; the host
    /// survives both and says which.
    #[test]
    fn limits_hold() {
        let Some(py) = python() else { return };
        let small = Limits {
            fuel: 2_000_000_000,
            ..Limits::default()
        };
        let r = py
            .run(&[("main.py", b"while True:\n    pass\n")], "main.py", small)
            .unwrap();
        assert_eq!(r.ended, Ended::OutOfTime);
        let r = run_py("x = bytearray(1024 * 1024 * 1024)\nprint(len(x))");
        assert!(
            matches!(r.ended, Ended::OutOfMemory)
                || String::from_utf8_lossy(&r.stderr).contains("MemoryError"),
            "{:?} {}",
            r.ended,
            String::from_utf8_lossy(&r.stderr)
        );
        let r = run_py("print('x' * 1_000_000)");
        assert!(r.stdout.len() <= Limits::default().output_bytes);
        // Tests cut short report what they finished.
        let tests = "def test_a():\n    assert True\n\ndef test_b():\n    while True:\n        pass\n\ndef test_c():\n    assert True\n";
        let (results, ended) = run_tests(py, "", tests, small).unwrap();
        assert_eq!(ended, Ended::OutOfTime);
        let got: Vec<&str> = results.iter().map(|r| r.outcome.as_str()).collect();
        assert_eq!(got, ["pass", "not_run", "not_run"]);
    }
}
