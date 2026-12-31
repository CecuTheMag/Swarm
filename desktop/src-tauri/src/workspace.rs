//! The coding agent's hands (spec 0032): files and commands in a project folder the
//! person chose. Every path is resolved inside the project, and only folders chosen in
//! this app (kept in `projects.json`) are projects. Conversations are kept beside them.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    path::{Component, Path, PathBuf},
    process::Stdio,
    sync::{Mutex, OnceLock},
    time::Duration,
};
use tauri::Manager;
use tokio::io::AsyncReadExt;

/// What a tool's answer may hold of a file or an output.
const MAX_READ: usize = 200_000;
const MAX_OUTPUT: usize = 64 * 1024;
const COMMAND_LIMIT: Duration = Duration::from_secs(120);
/// Windows: start a console program without a console window (a window app has none).
#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Folders nobody wants listed or searched.
const SKIP: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    ".venv",
    "venv",
    "__pycache__",
    "dist",
    "build",
    ".svelte-kit",
    ".next",
    ".idea",
    ".DS_Store",
];

fn data_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let d = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    Ok(d)
}

fn projects(app: &tauri::AppHandle) -> &'static Mutex<Vec<PathBuf>> {
    static P: OnceLock<Mutex<Vec<PathBuf>>> = OnceLock::new();
    P.get_or_init(|| {
        let list = data_dir(app)
            .ok()
            .and_then(|d| std::fs::read(d.join("projects.json")).ok())
            .and_then(|b| serde_json::from_slice::<Vec<PathBuf>>(&b).ok())
            .unwrap_or_default();
        Mutex::new(list)
    })
}

fn save_projects(app: &tauri::AppHandle, list: &[PathBuf]) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(list).map_err(|e| e.to_string())?;
    std::fs::write(data_dir(app)?.join("projects.json"), bytes).map_err(|e| e.to_string())
}

/// The projects, most recent first.
#[tauri::command]
pub fn project_list(app: tauri::AppHandle) -> Vec<String> {
    projects(&app)
        .lock()
        .map(|p| {
            p.iter()
                .filter(|d| d.is_dir())
                .map(|d| d.display().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Adds a folder the person picked (or moves it to the top).
#[tauri::command]
pub fn project_add(app: tauri::AppHandle, path: String) -> Result<String, String> {
    let dir = PathBuf::from(&path)
        .canonicalize()
        .map_err(|e| format!("{path}: {e}"))?;
    if !dir.is_dir() {
        return Err("not a folder".into());
    }
    if dir.parent().is_none() || Some(dir.as_path()) == home().as_deref() {
        return Err("choose a project's folder, not the whole disk or home folder".into());
    }
    let mut p = projects(&app).lock().map_err(|e| e.to_string())?;
    p.retain(|d| d != &dir);
    p.insert(0, dir.clone());
    p.truncate(20);
    save_projects(&app, &p)?;
    Ok(dir.display().to_string())
}

#[tauri::command]
pub fn project_remove(app: tauri::AppHandle, path: String) -> Result<(), String> {
    let mut p = projects(&app).lock().map_err(|e| e.to_string())?;
    p.retain(|d| d.display().to_string() != path);
    save_projects(&app, &p)
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .and_then(|h| h.canonicalize().ok())
}

/// The project's folder, if it is one chosen in this app.
fn root(app: &tauri::AppHandle, project: &str) -> Result<PathBuf, String> {
    let dir = PathBuf::from(project)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if projects(app)
        .lock()
        .map_err(|e| e.to_string())?
        .contains(&dir)
    {
        Ok(dir)
    } else {
        Err("not a project of this app".into())
    }
}

/// `rel` inside `root`: no absolute paths, no `..`, and no link that leads out. The file
/// itself need not exist yet (a write); its nearest existing folder must be inside.
pub fn inside(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let rel = rel.trim();
    let rel = rel.strip_prefix("./").unwrap_or(rel);
    let p = Path::new(rel);
    if p.is_absolute()
        || p.components()
            .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return Err(format!("{rel}: only paths inside the project"));
    }
    let full = root.join(p);
    let mut existing = full.as_path();
    // A link to something that is not there counts as there: writing to it would make
    // the file it names, wherever that is, so canonicalizing it has to fail.
    while existing.symlink_metadata().is_err() {
        existing = existing
            .parent()
            .ok_or_else(|| format!("{rel}: only paths inside the project"))?;
    }
    let real = existing.canonicalize().map_err(|e| e.to_string())?;
    if !real.starts_with(root) {
        return Err(format!("{rel}: leads out of the project"));
    }
    Ok(full)
}

fn skipped(name: &str) -> bool {
    SKIP.contains(&name)
}

/// The project's files under `path`, as relative paths, folders ending in `/`.
pub fn list(root: &Path, path: &str, depth: usize) -> Result<Vec<String>, String> {
    let base = if path.trim().is_empty() || path.trim() == "." {
        root.to_path_buf()
    } else {
        inside(root, path)?
    };
    let mut out = vec![];
    let walk = walkdir::WalkDir::new(&base)
        .min_depth(1)
        .max_depth(depth.clamp(1, 8))
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| !skipped(&e.file_name().to_string_lossy()));
    for e in walk.flatten() {
        let rel = e
            .path()
            .strip_prefix(root)
            .unwrap_or(e.path())
            .to_string_lossy()
            .replace('\\', "/");
        out.push(if e.file_type().is_dir() {
            format!("{rel}/")
        } else {
            rel
        });
        if out.len() >= 2000 {
            out.push("… (more files not shown)".into());
            break;
        }
    }
    Ok(out)
}

/// A file with line numbers, `start`..=`end` (1-based) when given.
pub fn read(
    root: &Path,
    path: &str,
    start: Option<usize>,
    end: Option<usize>,
) -> Result<String, String> {
    let full = inside(root, path)?;
    let bytes = std::fs::read(&full).map_err(|e| format!("{path}: {e}"))?;
    let text = String::from_utf8(bytes).map_err(|_| format!("{path}: not a text file"))?;
    let lines: Vec<&str> = text.lines().collect();
    let from = start.unwrap_or(1).max(1);
    let to = end.unwrap_or(lines.len()).min(lines.len());
    let mut out = String::new();
    for (i, line) in lines.iter().enumerate().take(to).skip(from - 1) {
        out.push_str(&format!("{:>5}  {line}\n", i + 1));
        if out.len() > MAX_READ {
            out.push_str(&format!(
                "… (shortened; read lines from {} on with start/end)\n",
                i + 2
            ));
            break;
        }
    }
    if lines.is_empty() {
        out.push_str("(empty file)\n");
    }
    Ok(out)
}

/// What a file was before a change: its text, or None when it did not exist.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Before {
    pub path: String,
    pub text: Option<String>,
}

/// Git's own folder is not written: a hook or a setting there runs a program later, which
/// the mode that lets edits through without asking does not ask about.
fn writable(root: &Path, path: &str) -> Result<PathBuf, String> {
    let full = inside(root, path)?;
    let real = full.canonicalize().unwrap_or_else(|_| full.clone());
    let git = |p: &Path| {
        p.strip_prefix(root).is_ok_and(|rel| {
            rel.components()
                .any(|c| c.as_os_str().eq_ignore_ascii_case(".git"))
        })
    };
    if git(&full) || git(&real) {
        return Err(format!("{path}: git's own files are not written"));
    }
    Ok(full)
}

fn current(full: &Path) -> Result<Option<String>, String> {
    match std::fs::read(full) {
        Ok(b) => String::from_utf8(b)
            .map(Some)
            .map_err(|_| "not a text file".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

pub fn write(root: &Path, path: &str, content: &str) -> Result<Before, String> {
    let full = writable(root, path)?;
    if full.is_dir() {
        return Err(format!("{path}: is a folder"));
    }
    let before = current(&full)?;
    if let Some(dir) = full.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&full, content).map_err(|e| format!("{path}: {e}"))?;
    Ok(Before {
        path: path.to_string(),
        text: before,
    })
}

/// Replaces the one place `old` stands in the file with `new`.
pub fn edit(root: &Path, path: &str, old: &str, new: &str) -> Result<Before, String> {
    let full = writable(root, path)?;
    let text = current(&full)?.ok_or_else(|| format!("{path}: no such file"))?;
    if old.is_empty() {
        return Err("old_text is empty".into());
    }
    match text.matches(old).count() {
        0 => {
            return Err(format!(
                "{path}: old_text is not in the file; read it again"
            ));
        }
        1 => {}
        n => {
            return Err(format!(
                "{path}: old_text stands {n} times; include more lines around it"
            ));
        }
    }
    std::fs::write(&full, text.replacen(old, new, 1)).map_err(|e| e.to_string())?;
    Ok(Before {
        path: path.to_string(),
        text: Some(text),
    })
}

/// Puts a file back as it was: its old text, or no file.
pub fn restore(root: &Path, before: &Before) -> Result<(), String> {
    let full = inside(root, &before.path)?;
    match &before.text {
        Some(t) => std::fs::write(&full, t).map_err(|e| e.to_string()),
        None => match std::fs::remove_file(&full) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        },
    }
}

/// Lines with `query` (plain text, case-insensitive), as `path:line: text`.
pub fn search(root: &Path, query: &str) -> Result<String, String> {
    if query.trim().is_empty() {
        return Err("an empty search".into());
    }
    let q = query.to_lowercase();
    let mut out = String::new();
    let mut hits = 0;
    let walk = walkdir::WalkDir::new(root)
        .into_iter()
        .filter_entry(|e| !skipped(&e.file_name().to_string_lossy()));
    for e in walk.flatten().filter(|e| e.file_type().is_file()) {
        if e.metadata().map(|m| m.len() > 2_000_000).unwrap_or(true) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(e.path()) else {
            continue;
        };
        let rel = e
            .path()
            .strip_prefix(root)
            .unwrap_or(e.path())
            .to_string_lossy()
            .replace('\\', "/");
        for (i, line) in text.lines().enumerate() {
            if line.to_lowercase().contains(&q) {
                out.push_str(&format!("{rel}:{}: {}\n", i + 1, line.trim()));
                hits += 1;
                if hits >= 200 {
                    out.push_str("… (more matches not shown)\n");
                    return Ok(out);
                }
            }
        }
    }
    if hits == 0 {
        out.push_str("no matches\n");
    }
    Ok(out)
}

/// Keeps the start and the end of a long output.
fn shorten(mut s: String) -> (String, bool) {
    if s.len() <= MAX_OUTPUT {
        return (s, false);
    }
    let mut head = MAX_OUTPUT / 4;
    while !s.is_char_boundary(head) {
        head -= 1;
    }
    let mut tail = s.len() - MAX_OUTPUT * 3 / 4;
    while !s.is_char_boundary(tail) {
        tail += 1;
    }
    let cut = s.len() - MAX_OUTPUT;
    let end = s.split_off(tail);
    s.truncate(head);
    (format!("{s}\n… ({cut} bytes left out) …\n{end}"), true)
}

#[derive(Debug, Serialize)]
pub struct Ran {
    pub code: Option<i32>,
    pub output: String,
    pub shortened: bool,
    pub timed_out: bool,
    pub stopped: bool,
    pub millis: u64,
}

fn running() -> &'static Mutex<HashSet<String>> {
    static R: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    R.get_or_init(Mutex::default)
}

fn stops() -> &'static Mutex<HashMap<String, tokio::sync::oneshot::Sender<()>>> {
    static S: OnceLock<Mutex<HashMap<String, tokio::sync::oneshot::Sender<()>>>> = OnceLock::new();
    S.get_or_init(Mutex::default)
}

/// Runs `command` in the project with the system's shell, no input, a time limit, and
/// stdout and stderr together.
pub async fn run(root: &Path, command: &str, id: &str, limit: Duration) -> Result<Ran, String> {
    let started = std::time::Instant::now();
    let mut cmd = if cfg!(windows) {
        let mut c = tokio::process::Command::new("cmd");
        c.args(["/C", command]);
        c
    } else {
        let mut c = tokio::process::Command::new("/bin/sh");
        c.args(["-c", &format!("exec 2>&1; {command}")]);
        c
    };
    cmd.current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    cmd.process_group(0);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let (tx, mut rx) = tokio::sync::oneshot::channel();
    stops()
        .lock()
        .map_err(|e| e.to_string())?
        .insert(id.to_owned(), tx);
    running()
        .lock()
        .map_err(|e| e.to_string())?
        .insert(id.to_owned());
    let mut out = child.stdout.take().expect("piped");
    let mut err = child.stderr.take().expect("piped");
    let reader = tokio::spawn(async move {
        let mut a = Vec::new();
        let mut b = Vec::new();
        let _ = tokio::join!(out.read_to_end(&mut a), err.read_to_end(&mut b));
        a.extend(b);
        a
    });
    let pid = child.id();
    let (code, timed_out, stopped) = tokio::select! {
        s = child.wait() => (s.ok().and_then(|s| s.code()), false, false),
        _ = tokio::time::sleep(limit) => (None, true, false),
        _ = &mut rx => (None, false, true),
    };
    let millis = started.elapsed().as_millis() as u64;
    if timed_out || stopped {
        kill_group(pid);
        let _ = child.kill().await;
    }
    if let Ok(mut s) = stops().lock() {
        s.remove(id);
    }
    if let Ok(mut r) = running().lock() {
        r.remove(id);
    }
    let bytes = tokio::time::timeout(Duration::from_secs(5), reader)
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default();
    let (output, shortened) = shorten(String::from_utf8_lossy(&bytes).into_owned());
    Ok(Ran {
        code,
        output,
        shortened,
        timed_out,
        stopped,
        millis,
    })
}

/// Ends the command and whatever it started.
fn kill_group(pid: Option<u32>) {
    // Unix: its process group (it leads one: `process_group(0)`).
    #[cfg(unix)]
    if let Some(pid) = pid.and_then(|p| libc::pid_t::try_from(p).ok()) {
        // SAFETY: killpg only sends a signal; a group that is gone answers ESRCH.
        unsafe {
            libc::killpg(pid, libc::SIGKILL);
        }
    }
    // Windows: the command and every process it started.
    #[cfg(windows)]
    if let Some(pid) = pid {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("taskkill")
            .args(["/T", "/F", "/PID", &pid.to_string()])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }
    #[cfg(not(any(unix, windows)))]
    let _ = pid;
}

/// One call of a tool by the model, run here.
#[tauri::command]
pub async fn tool(
    app: tauri::AppHandle,
    project: String,
    name: String,
    args: Value,
    id: String,
) -> Result<Value, String> {
    let root = root(&app, &project)?;
    let s = |k: &str| {
        args.get(k)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let n = |k: &str| args.get(k).and_then(Value::as_u64).map(|v| v as usize);
    let v = match name.as_str() {
        "list_files" => {
            serde_json::json!({ "files": list(&root, &s("path"), n("depth").unwrap_or(3))? })
        }
        "read_file" => {
            serde_json::json!({ "text": read(&root, &s("path"), n("start_line"), n("end_line"))? })
        }
        "write_file" => serde_json::json!({ "before": write(&root, &s("path"), &s("content"))? }),
        "edit_file" => {
            serde_json::json!({ "before": edit(&root, &s("path"), &s("old_text"), &s("new_text"))? })
        }
        "search" => serde_json::json!({ "text": search(&root, &s("query"))? }),
        "run_command" => {
            let limit = n("timeout_seconds")
                .map(|t| Duration::from_secs(t.clamp(1, 600) as u64))
                .unwrap_or(COMMAND_LIMIT);
            serde_json::to_value(run(&root, &s("command"), &id, limit).await?)
                .map_err(|e| e.to_string())?
        }
        other => return Err(format!("no tool {other}")),
    };
    Ok(v)
}

/// Stops a running command.
#[tauri::command]
pub fn tool_stop(id: String) {
    if let Some(tx) = stops().lock().ok().and_then(|mut s| s.remove(&id)) {
        let _ = tx.send(());
    }
}

/// Undoes writes, newest first.
#[tauri::command]
pub fn undo(app: tauri::AppHandle, project: String, changes: Vec<Before>) -> Result<(), String> {
    let root = root(&app, &project)?;
    for c in changes.iter().rev() {
        restore(&root, c)?;
    }
    Ok(())
}

/// Conversations, one JSON file each, in the app's data folder.
fn conversations(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let d = data_dir(app)?.join("conversations");
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    Ok(d)
}

fn conversation_file(app: &tauri::AppHandle, id: &str) -> Result<PathBuf, String> {
    if id.is_empty() || id.len() > 64 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err("not a conversation id".into());
    }
    Ok(conversations(app)?.join(format!("{id}.json")))
}

#[tauri::command]
pub fn conversation_save(app: tauri::AppHandle, id: String, value: Value) -> Result<(), String> {
    let f = conversation_file(&app, &id)?;
    let tmp = f.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec(&value).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    std::fs::rename(tmp, f).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn conversation_load(app: tauri::AppHandle, id: String) -> Result<Value, String> {
    let bytes = std::fs::read(conversation_file(&app, &id)?).map_err(|e| e.to_string())?;
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn conversation_delete(app: tauri::AppHandle, id: String) -> Result<(), String> {
    std::fs::remove_file(conversation_file(&app, &id)?).map_err(|e| e.to_string())
}

/// Each conversation's id, title, project and last change, newest first.
#[tauri::command]
pub fn conversation_list(app: tauri::AppHandle) -> Result<Vec<Value>, String> {
    let mut out: Vec<Value> = std::fs::read_dir(conversations(&app)?)
        .map_err(|e| e.to_string())?
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| std::fs::read(e.path()).ok())
        .filter_map(|b| serde_json::from_slice::<Value>(&b).ok())
        .map(|v| {
            serde_json::json!({
                "id": v["id"], "title": v["title"], "project": v["project"],
                "network": v["network"], "updated": v["updated"],
            })
        })
        .collect();
    out.sort_by_key(|v| std::cmp::Reverse(v["updated"].as_i64().unwrap_or(0)));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> PathBuf {
        let d = std::env::temp_dir().join(format!("swarm-ws-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::write(d.join("src/a.py"), "def f():\n    return 1\n").unwrap();
        d.canonicalize().unwrap()
    }

    #[test]
    fn paths_stay_inside_the_project() {
        let root = project();
        assert!(inside(&root, "src/a.py").is_ok());
        assert!(inside(&root, "new/dir/b.py").is_ok());
        assert!(inside(&root, "../x").is_err());
        assert!(inside(&root, "src/../../x").is_err());
        assert!(inside(&root, "/etc/passwd").is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/tmp", root.join("out")).unwrap();
            assert!(inside(&root, "out/x").is_err(), "a link leading out");
            let gone = std::env::temp_dir().join(format!("swarm-gone-{}", uuid::Uuid::new_v4()));
            std::os::unix::fs::symlink(&gone, root.join("dangling")).unwrap();
            assert!(write(&root, "dangling", "x").is_err(), "a link to nothing");
            assert!(!gone.exists());
        }
        assert!(read(&root, "../../etc/passwd", None, None).is_err());
        assert!(write(&root, "../escape.txt", "x").is_err());
        assert!(write(&root, ".git/hooks/pre-commit", "x").is_err());
        assert!(write(&root, "src/.GIT/config", "x").is_err());
    }

    #[test]
    fn writes_and_edits_can_be_undone() {
        let root = project();
        let created = write(&root, "src/b.py", "x = 1\n").unwrap();
        assert_eq!(created.text, None);
        let edited = edit(&root, "src/a.py", "return 1", "return 2").unwrap();
        assert!(
            read(&root, "src/a.py", None, None)
                .unwrap()
                .contains("return 2")
        );
        assert!(edit(&root, "src/a.py", "return 1", "x").is_err(), "gone");
        write(&root, "src/c.py", "a\na\n").unwrap();
        assert!(
            edit(&root, "src/c.py", "a", "b")
                .unwrap_err()
                .contains("2 times")
        );
        restore(&root, &edited).unwrap();
        restore(&root, &created).unwrap();
        assert!(
            read(&root, "src/a.py", None, None)
                .unwrap()
                .contains("return 1")
        );
        assert!(!root.join("src/b.py").exists());
    }

    #[test]
    fn lists_and_searches_without_the_noise() {
        let root = project();
        std::fs::create_dir_all(root.join("node_modules/x")).unwrap();
        std::fs::write(root.join("node_modules/x/y.js"), "def f").unwrap();
        let files = list(&root, "", 3).unwrap();
        assert_eq!(files, vec!["src/", "src/a.py"]);
        let found = search(&root, "DEF F").unwrap();
        assert_eq!(found, "src/a.py:1: def f():\n");
        assert_eq!(
            read(&root, "src/a.py", Some(2), Some(2)).unwrap(),
            "    2      return 1\n"
        );
    }

    // The commands are a Unix shell's; on Windows the same run goes through cmd.
    #[cfg(unix)]
    #[tokio::test]
    async fn commands_run_in_the_project_with_a_limit() {
        let root = project();
        let ok = run(&root, "ls src && echo err >&2", "t1", COMMAND_LIMIT)
            .await
            .unwrap();
        assert_eq!(ok.code, Some(0));
        assert!(ok.output.contains("a.py") && ok.output.contains("err"));
        let wall = std::time::Instant::now();
        let slow = run(&root, "sleep 5", "t2", Duration::from_millis(300))
            .await
            .unwrap();
        assert!(slow.timed_out);
        assert!(slow.millis < 3000);
        // The command is gone, not waited for: the call returns at once.
        assert!(
            wall.elapsed() < Duration::from_secs(3),
            "{:?}",
            wall.elapsed()
        );
        let long = run(&root, "yes | head -c 200000", "t3", COMMAND_LIMIT)
            .await
            .unwrap();
        assert!(long.shortened && long.output.len() < MAX_OUTPUT + 200);
    }
}
