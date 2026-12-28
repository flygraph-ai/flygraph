use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_DIR: AtomicU64 = AtomicU64::new(1);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> Self {
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("flygraph-cli-bin-{}-{}", std::process::id(), id));
        let _ = fs::remove_dir_all(&path);
        if fs::create_dir_all(&path).is_err() {
            panic!("temp dir");
        }
        Self { path }
    }

    fn store(&self) -> PathBuf {
        self.path.join("store")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn flygraph_bin() -> &'static str {
    env!("CARGO_BIN_EXE_flygraph")
}

fn run(dir: &Path, args: &[&str]) -> Output {
    let mut command = Command::new(flygraph_bin());
    command.arg("--dir").arg(dir);
    command.args(args);
    command.env("FLYGRAPH_NOW", "10");
    match command.output() {
        Ok(output) => output,
        Err(_) => panic!("spawn"),
    }
}

fn run_plain(args: &[&str]) -> Output {
    match Command::new(flygraph_bin()).args(args).output() {
        Ok(output) => output,
        Err(_) => panic!("spawn"),
    }
}

fn stdout_text(output: &Output) -> String {
    match String::from_utf8(output.stdout.clone()) {
        Ok(text) => text,
        Err(_) => panic!("stdout"),
    }
}

fn stderr_text(output: &Output) -> String {
    match String::from_utf8(output.stderr.clone()) {
        Ok(text) => text,
        Err(_) => panic!("stderr"),
    }
}

fn exit_code(output: &Output) -> i32 {
    match output.status.code() {
        Some(code) => code,
        None => panic!("exit"),
    }
}

fn assert_ok(output: &Output) {
    if exit_code(output) != 0 {
        panic!("ok {} {}", stdout_text(output), stderr_text(output));
    }
}

fn assert_fail(output: &Output, exit: i32, code: &str) {
    assert_eq!(exit_code(output), exit);
    if !stderr_text(output).contains(&format!("\"code\":\"{code}\"")) {
        panic!("code {}", stderr_text(output));
    }
}

fn event_ids(text: &str) -> Vec<u64> {
    let mut ids = Vec::new();
    let mut rest = text;
    while let Some(index) = rest.find("\"id\":") {
        rest = &rest[index + 5..];
        let end = rest
            .find(|ch: char| !ch.is_ascii_digit())
            .unwrap_or(rest.len());
        if let Ok(id) = rest[..end].parse::<u64>() {
            ids.push(id);
        }
        rest = &rest[end..];
    }
    ids
}

fn seed_events(dir: &Path) {
    assert_ok(&run(dir, &["init"]));
    assert_ok(&run(dir, &["vocab", "add", "task"]));
    assert_ok(&run(dir, &["vocab", "add", "depends"]));
    assert_ok(&run(dir, &["node", "create", "--kind", "task"]));
    assert_ok(&run(dir, &["node", "create", "--kind", "task"]));
}

#[test]
fn version_flag_writes_json() {
    let output = match Command::new(flygraph_bin()).arg("--version").output() {
        Ok(output) => output,
        Err(_) => panic!("spawn"),
    };
    assert_eq!(output.status.code(), Some(0));
    let stdout = match String::from_utf8(output.stdout) {
        Ok(text) => text,
        Err(_) => panic!("utf8"),
    };
    if !stdout.contains("\"ok\":true") {
        panic!("version {stdout}");
    }
    if !stdout.contains("flygraph") {
        panic!("name {stdout}");
    }
    if !stdout.contains("\"version\":\"2.2.1\"") {
        panic!("version {stdout}");
    }
}

#[test]
fn event_list_tail_keeps_last_events() {
    let temp = TempDir::new();
    let store = temp.store();
    seed_events(store.as_path());
    let unbounded = run(store.as_path(), &["event", "list"]);
    assert_ok(&unbounded);
    let ids = event_ids(&stdout_text(&unbounded));
    if ids.len() < 4 {
        panic!("events {}", stdout_text(&unbounded));
    }
    let tail = run(store.as_path(), &["event", "list", "--tail", "2"]);
    assert_ok(&tail);
    let tail_text = stdout_text(&tail);
    let expect = &ids[ids.len() - 2..];
    if event_ids(&tail_text) != expect
        || !tail_text.contains(&format!("\"total\":{}", ids.len()))
        || !tail_text.contains("\"truncated\":true")
    {
        panic!("tail {tail_text}");
    }
    let full = run(
        store.as_path(),
        &["event", "list", "--tail", &ids.len().to_string()],
    );
    assert_ok(&full);
    let full_text = stdout_text(&full);
    if event_ids(&full_text) != ids || !full_text.contains("\"truncated\":false") {
        panic!("full {full_text}");
    }
}

#[test]
fn event_list_after_as_of_and_tail() {
    let temp = TempDir::new();
    let store = temp.store();
    seed_events(store.as_path());
    let after = run(
        store.as_path(),
        &["event", "list", "--after", "1", "--tail", "2"],
    );
    assert_ok(&after);
    let after_text = stdout_text(&after);
    if event_ids(&after_text) != vec![4, 5]
        || !after_text.contains("\"total\":4")
        || !after_text.contains("\"truncated\":true")
    {
        panic!("after {after_text}");
    }
    let as_of = run(
        store.as_path(),
        &["--as-of", "3", "event", "list", "--tail", "2"],
    );
    assert_ok(&as_of);
    let as_of_text = stdout_text(&as_of);
    if event_ids(&as_of_text) != vec![2, 3]
        || !as_of_text.contains("\"total\":3")
        || !as_of_text.contains("\"truncated\":true")
    {
        panic!("as-of {as_of_text}");
    }
    let both = run(
        store.as_path(),
        &[
            "--as-of", "4", "event", "list", "--after", "1", "--tail", "2",
        ],
    );
    assert_ok(&both);
    let both_text = stdout_text(&both);
    if event_ids(&both_text) != vec![3, 4]
        || !both_text.contains("\"total\":3")
        || !both_text.contains("\"truncated\":true")
    {
        panic!("both {both_text}");
    }
}

#[test]
fn event_list_tail_usage_errors() {
    let temp = TempDir::new();
    let store = temp.store();
    seed_events(store.as_path());
    assert_fail(
        &run(
            store.as_path(),
            &["event", "list", "--limit", "1", "--tail", "1"],
        ),
        2,
        "exclusiveFlag",
    );
    assert_fail(
        &run(store.as_path(), &["event", "list", "--tail", "0"]),
        2,
        "tail",
    );
    assert_fail(
        &run(store.as_path(), &["event", "list", "--tail", "nope"]),
        2,
        "tail",
    );
    assert_fail(
        &run(store.as_path(), &["event", "list", "--tail"]),
        2,
        "missingValue",
    );
    assert_fail(
        &run(store.as_path(), &["event", "list", "--ids-only"]),
        2,
        "unexpectedFlag",
    );
}

#[test]
fn global_help_names_agent_skills() {
    let help = run_plain(&["--format", "text", "--help"]);
    assert_eq!(exit_code(&help), 0);
    let text = stdout_text(&help);
    if !text.contains("https://github.com/flygraph-ai/skills") {
        panic!("help {text}");
    }
}

#[test]
fn event_list_help_and_valid_flags() {
    let help = run_plain(&["--format", "text", "event", "list", "--help"]);
    assert_eq!(exit_code(&help), 0);
    let text = stdout_text(&help);
    if !text.contains("[--limit N]") || !text.contains("[--tail N]") {
        panic!("event help {text}");
    }
    let temp = TempDir::new();
    let store = temp.store();
    seed_events(store.as_path());
    let unexpected = run(store.as_path(), &["event", "list", "--ids-only"]);
    assert_fail(&unexpected, 2, "unexpectedFlag");
    let err = stderr_text(&unexpected);
    let flags = match err.split("\"validFlags\":").nth(1) {
        Some(flags) => flags,
        None => panic!("validFlags {err}"),
    };
    if !flags.contains("\"--limit\"")
        || !flags.contains("\"--tail\"")
        || flags.contains("\"--ids-only\"")
    {
        panic!("validFlags {err}");
    }
}
