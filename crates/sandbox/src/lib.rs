//! Runs Python in WebAssembly for the coding agent (spec 0025): CPython compiled to WASI
//! preview 1 (Brett Cannon's builds, `scripts/fetch-python-wasi.sh`), under wasmtime.
//!
//! What a program run here can reach: its own folder (a fresh temporary one per run, the
//! only writable place) and the standard library (read-only). No network (WASI preview 1
//! has no sockets, and none are granted), no other file, no environment. The clock and
//! the random generator it sees are fixed, so the same program gives the same output on
//! every machine. Memory, CPU work (fuel) and output are capped.
//!
//! The host's file system must not show through either: Linux lists a folder in another
//! order than macOS, which would change what `os.listdir` returns and even where objects
//! land in memory (`id`, the order of a set of objects). So the standard library is
//! given as one zip built in a fixed order (imports read its index, not a folder), the
//! runner sorts every folder listing, and the run's files carry a fixed time.

use anyhow::bail;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;
use wasmtime::{CallHook, Config, Engine, Linker, Module, Store, StoreLimits, StoreLimitsBuilder};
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

impl std::fmt::Debug for Python {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Python({})", self.stdlib.display())
    }
}

/// The time the program sees: always 2026-01-01 00:00:00 UTC.
const FIXED_TIME: u64 = 1_767_225_600;

/// The program's wall clock: always [`FIXED_TIME`].
struct FixedWallClock;
impl HostWallClock for FixedWallClock {
    fn resolution(&self) -> Duration {
        Duration::from_secs(1)
    }
    fn now(&self) -> Duration {
        Duration::from_secs(FIXED_TIME)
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

/// What a program may leave in its folder, checked as it returns from each call to the
/// host: memory, instructions and output are limited, the disk would not be.
const MAX_WORK_BYTES: u64 = 64 << 20;
const MAX_WORK_ENTRIES: usize = 256;

#[derive(Debug, thiserror::Error)]
#[error("the program's folder is over its limit")]
struct FolderFull;

/// Whether the folder and what is under it are within the limits. Links are not followed.
fn within(dir: &Path, bytes: &mut u64, entries: &mut usize) -> bool {
    let Ok(list) = std::fs::read_dir(dir) else {
        return true;
    };
    for entry in list.flatten() {
        *entries += 1;
        // Asked of the file itself: on Windows the listing's size of a file still open
        // is stale, often zero.
        let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
            continue;
        };
        *bytes = bytes.saturating_add(meta.len());
        if *entries > MAX_WORK_ENTRIES
            || *bytes > MAX_WORK_BYTES
            || (meta.is_dir() && !within(&entry.path(), bytes, entries))
        {
            return false;
        }
    }
    true
}

struct State {
    wasi: WasiP1Ctx,
    limits: StoreLimits,
}

/// The folder the guest sees as `/lib`, made once next to the runtime (`dir/guest-lib`):
/// `python3XY.zip`, the whole standard library stored in path order, which CPython reads
/// before any folder, and `python3.XY/os.py` alone, the landmark CPython looks for to find
/// its prefix. Nothing in it depends on how the host lists folders.
fn guest_lib(dir: &Path) -> anyhow::Result<PathBuf> {
    use std::io::Write;
    let lib = dir.join("lib");
    let mut versions = Vec::new();
    for entry in std::fs::read_dir(&lib)
        .map_err(|e| anyhow::anyhow!("no standard library at {}: {e}", lib.display()))?
    {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if name.starts_with("python3.") {
            versions.push(name);
        }
    }
    let [version] = versions.as_slice() else {
        bail!(
            "{} holds {} python3.* folders, not one",
            lib.display(),
            versions.len()
        );
    };
    let guest = dir.join("guest-lib");
    let zip_name = format!("{}.zip", version.replace('.', ""));
    if guest.join(&zip_name).is_file() {
        return Ok(guest);
    }
    let stdlib = lib.join(version);
    let mut files = Vec::new();
    let mut folders = vec![stdlib.clone()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                folders.push(entry.path());
            } else if kind.is_file() {
                files.push(entry.path());
            }
        }
    }
    let mut names: Vec<(String, PathBuf)> = files
        .into_iter()
        .map(|p| {
            let rel = p.strip_prefix(&stdlib).expect("under the library");
            let name = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            (name, p)
        })
        .collect();
    names.sort();
    let tmp = dir.join("guest-lib.new");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(tmp.join(version))?;
    std::fs::copy(stdlib.join("os.py"), tmp.join(version).join("os.py"))?;
    let mut zip = zip::ZipWriter::new(std::fs::File::create(tmp.join(&zip_name))?);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .last_modified_time(zip::DateTime::default());
    for (name, path) in &names {
        zip.start_file(name.as_str(), options)?;
        zip.write_all(&std::fs::read(path)?)?;
    }
    zip.finish()?;
    let _ = std::fs::remove_dir_all(&guest);
    std::fs::rename(&tmp, &guest)?;
    Ok(guest)
}

impl Python {
    /// Loads `dir/python.wasm` with its standard library `dir/lib`. Compiling it takes a
    /// few seconds; with `cache`, later loads reuse the compiled code from that folder.
    pub fn load(dir: &Path, cache: Option<&Path>) -> anyhow::Result<Self> {
        let mut config = Config::new();
        config.consume_fuel(true);
        if let Some(cache) = cache {
            let mut c = wasmtime::CacheConfig::new();
            // wasmtime takes only an absolute folder.
            c.with_directory(std::path::absolute(cache)?);
            config.cache(Some(wasmtime::Cache::new(c)?));
        }
        let engine = Engine::new(&config)?;
        let wasm = dir.join("python.wasm");
        let module = Module::from_file(&engine, &wasm)
            .map_err(|e| anyhow::anyhow!("compiling {}: {e:#}", wasm.display()))?;
        let stdlib = guest_lib(dir)?;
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
            let path = work.path.join(name);
            std::fs::write(&path, bytes)?;
            // The run's clock, not the host's.
            std::fs::File::options()
                .write(true)
                .open(&path)?
                .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(FIXED_TIME))?;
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
        let folder = work.path.clone();
        store.call_hook(move |_, hook| {
            if matches!(hook, CallHook::ReturningFromHost) && !within(&folder, &mut 0, &mut 0) {
                return Err(FolderFull.into());
            }
            Ok(())
        });
        store.set_fuel(limits.fuel)?;
        let mut linker: Linker<State> = Linker::new(&self.engine);
        p1::add_to_linker_sync(&mut linker, |s| &mut s.wasi)?;
        let instance = linker.instantiate(&mut store, &self.module)?;
        let start = instance.get_typed_func::<(), ()>(&mut store, "_start")?;
        let ended = match start.call(&mut store, ()) {
            Ok(()) => Ended::Exited { code: 0 },
            Err(e) => {
                if e.downcast_ref::<FolderFull>().is_some() {
                    Ended::Trapped {
                        message: FolderFull.to_string(),
                    }
                } else if let Some(exit) = e.downcast_ref::<I32Exit>() {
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
const RUNNER: &str = include_str!("../../../templates/pytest/runner.py");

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

/// The `pytest` template's pin (spec 0025): CPython's build, the runner and the limits.
pub const RUNTIME_JSON: &str = include_str!("../../../templates/pytest/runtime.json");

#[derive(Debug, Clone, Deserialize)]
pub struct Runtime {
    pub python: PythonBuild,
    pub runner_sha256: String,
    pub limits: RuntimeLimits,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PythonBuild {
    pub version: String,
    /// How the sandbox lays it out for the guest: a change here changes the pin.
    pub layout: String,
    pub zip: String,
    pub url: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct RuntimeLimits {
    pub memory_bytes: usize,
    pub fuel: u64,
    pub output_bytes: usize,
}

/// The pinned runtime.
pub fn runtime() -> Runtime {
    serde_json::from_str(RUNTIME_JSON).expect("templates/pytest/runtime.json is valid")
}

/// One `pytest` unit: the task's solution against its tests, with the pinned limits.
pub fn check_task(
    python: &Python,
    task: &protocol::templates::pytest::Task,
) -> anyhow::Result<protocol::templates::pytest::UnitOutput> {
    use protocol::templates::pytest::{Outcome, UnitOutput};
    let l = runtime().limits;
    let limits = Limits {
        memory_bytes: l.memory_bytes,
        fuel: l.fuel,
        output_bytes: l.output_bytes,
    };
    let (results, ended) = run_tests(python, &task.solution, &task.tests, limits)?;
    Ok(UnitOutput {
        results: results
            .into_iter()
            .map(|r| Outcome {
                name: r.name,
                outcome: r.outcome,
                message: r.message,
            })
            .collect(),
        ended: match ended {
            Ended::Exited { .. } => "exited",
            Ended::OutOfTime => "out_of_time",
            Ended::OutOfMemory => "out_of_memory",
            Ended::Trapped { .. } => "trapped",
        }
        .into(),
    })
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
    fn what_a_program_writes_is_limited() {
        if python().is_none() {
            return;
        }
        let full = Ended::Trapped {
            message: FolderFull.to_string(),
        };
        let r = run_py(
            "f = open('/work/big', 'wb')\nfor i in range(160):\n    f.write(bytes(1 << 20))\n",
        );
        assert_eq!(r.ended, full);
        let written: usize = r.files.iter().map(|(_, b)| b.len()).sum();
        assert!(written < 2 * MAX_WORK_BYTES as usize, "{written}");
        let r = run_py("for i in range(1000):\n    open(f'/work/{i}', 'w').close()\n");
        assert_eq!(r.ended, full);
        assert!(r.files.len() <= MAX_WORK_ENTRIES + 1, "{}", r.files.len());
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

    /// The host's file system does not show through: listings come in name order (Linux
    /// lists by hash, macOS by name), the run's files carry the fixed time, and the
    /// standard library comes from the zip.
    #[test]
    fn listings_and_file_times_are_fixed() {
        let Some(py) = python() else {
            return;
        };
        let mut files: Vec<(String, String)> = ["zeta", "alpha", "mid", "beta", "omega", "kappa"]
            .iter()
            .map(|n| (format!("{n}.txt"), String::new()))
            .collect();
        files.push((
            "solution.py".into(),
            "import os, sys\n\
             def info():\n\
             \x20   return [os.listdir('/work'), [e.name for e in os.scandir('/work')],\n\
             \x20           os.stat('/work/alpha.txt').st_mtime, sys.modules['json'].__file__]\n"
                .into(),
        ));
        files.push((
            "tests.py".into(),
            "def test_info():\n    assert info() == None, repr(info())\n".into(),
        ));
        let solution = &files[files.len() - 2].1.clone();
        let tests = &files[files.len() - 1].1.clone();
        // Through the runner, as units run; the extra files go in beside the solution.
        let refs: Vec<(&str, &[u8])> = files
            .iter()
            .filter(|(n, _)| n.ends_with(".txt"))
            .map(|(n, b)| (n.as_str(), b.as_bytes()))
            .chain([
                ("solution.py", solution.as_bytes()),
                ("tests.py", tests.as_bytes()),
                ("runner.py", RUNNER.as_bytes()),
            ])
            .collect();
        let run = py.run(&refs, "runner.py", Limits::default()).unwrap();
        let results = String::from_utf8_lossy(
            &run.files
                .iter()
                .find(|(n, _)| n == "results.json")
                .unwrap()
                .1,
        )
        .into_owned();
        let names = "['alpha.txt', 'beta.txt', 'kappa.txt', 'mid.txt', 'omega.txt', \
                     'results.json', 'runner.py', 'solution.py', 'tests.py', 'zeta.txt']";
        let want =
            format!("[{names}, {names}, 1767225600.0, '/lib/python315.zip/json/__init__.py']");
        assert!(results.contains(&want), "{results}");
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

    #[test]
    fn the_pin_names_this_runner() {
        use sha2::{Digest, Sha256};
        let hex: String = Sha256::digest(RUNNER.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(runtime().runner_sha256, hex);
    }

    /// The same tasks give the same bytes on every machine (spec 0025, criterion 2): the
    /// outputs are compared with `tests/same-everywhere.out.json`, written on one machine
    /// and checked by CI on Linux, macOS and Windows. `SWARM_BLESS=1` writes it anew.
    #[test]
    fn same_output_on_every_machine() {
        let Some(py) = python() else {
            return;
        };
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
        let tasks: protocol::templates::pytest::JobParams =
            serde_json::from_slice(&std::fs::read(dir.join("same-everywhere.json")).unwrap())
                .unwrap();
        let mut out = String::new();
        for task in &tasks.tasks {
            let o = check_task(py, task).unwrap();
            out +=
                &serde_json::to_string(&serde_json::json!({ "id": task.id, "output": o })).unwrap();
            out.push('\n');
        }
        let expected = dir.join("same-everywhere.out.json");
        if std::env::var("SWARM_BLESS").is_ok_and(|v| v == "1") {
            std::fs::write(&expected, &out).unwrap();
        }
        let want = std::fs::read_to_string(&expected)
            .unwrap()
            .replace("\r\n", "\n");
        for (got, want) in out.lines().zip(want.lines()) {
            assert_eq!(got, want);
        }
        assert_eq!(out.lines().count(), want.lines().count());
    }
}
