use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_DIR: AtomicU64 = AtomicU64::new(1);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> Self {
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("flygraph-cli-v211-{}-{}", std::process::id(), id));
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

fn bin_name() -> &'static str {
    if cfg!(windows) {
        "flygraph.exe"
    } else {
        "flygraph"
    }
}

fn flygraph_bin() -> PathBuf {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    BIN.get_or_init(resolve_bin).clone()
}

fn resolve_bin() -> PathBuf {
    let candidate = locate_bin();
    if candidate.is_file() {
        return candidate;
    }
    build_bin();
    locate_bin()
}

fn locate_bin() -> PathBuf {
    if let Some(path) = option_env!("CARGO_BIN_EXE_flygraph") {
        let candidate = PathBuf::from(path);
        if candidate.is_file() {
            return candidate;
        }
    }
    if let Ok(mut dir) = std::env::current_exe() {
        while dir.pop() {
            let candidate = dir.join(bin_name());
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    let mut fallback = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    fallback.pop();
    fallback.pop();
    fallback.push("target");
    fallback.push("debug");
    fallback.push(bin_name());
    fallback
}

fn build_bin() {
    let cargo = match std::env::var("CARGO") {
        Ok(path) => path,
        Err(_) => String::from("cargo"),
    };
    let status = Command::new(cargo)
        .args(["build", "-p", "flygraph-cli", "--locked"])
        .status();
    match status {
        Ok(code) if code.success() => {}
        _ => panic!("build flygraph-cli"),
    }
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

fn json_id(output: &Output) -> u64 {
    assert_ok(output);
    let text = stdout_text(output);
    let key = "\"id\":";
    let start = match text.find(key) {
        Some(index) => index + key.len(),
        None => panic!("id {text}"),
    };
    let rest = &text[start..];
    let end = rest
        .find(|ch: char| !ch.is_ascii_digit())
        .unwrap_or(rest.len());
    match rest[..end].parse::<u64>() {
        Ok(id) => id,
        Err(_) => panic!("id parse {text}"),
    }
}

struct Seed {
    a: u64,
    b: u64,
    c: u64,
    e1: u64,
    e2: u64,
    e3: u64,
}

fn seed_edges(dir: &Path) -> Seed {
    assert_ok(&run(dir, &["init"]));
    assert_ok(&run(dir, &["vocab", "add", "task"]));
    assert_ok(&run(dir, &["vocab", "add", "depends"]));
    let a = json_id(&run(dir, &["node", "create", "--kind", "task"]));
    let b = json_id(&run(dir, &["node", "create", "--kind", "task"]));
    let c = json_id(&run(dir, &["node", "create", "--kind", "task"]));
    let e1 = json_id(&run(
        dir,
        &["edge", "record", &a.to_string(), &b.to_string(), "depends"],
    ));
    let e2 = json_id(&run(
        dir,
        &["edge", "record", &b.to_string(), &c.to_string(), "depends"],
    ));
    let e3 = json_id(&run(
        dir,
        &["edge", "record", &a.to_string(), &c.to_string(), "depends"],
    ));
    Seed {
        a,
        b,
        c,
        e1,
        e2,
        e3,
    }
}

fn has_edge(output: &Output, id: u64) -> bool {
    stdout_text(output).contains(&format!("\"edge\":{id}"))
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

#[test]
fn edge_list_limit_and_tail_window() {
    let temp = TempDir::new();
    let store = temp.store();
    let seed = seed_edges(store.as_path());
    let limited = run(store.as_path(), &["edge", "list", "--limit", "2"]);
    assert_ok(&limited);
    let limited_text = stdout_text(&limited);
    if !has_edge(&limited, seed.e1)
        || !has_edge(&limited, seed.e2)
        || has_edge(&limited, seed.e3)
        || !limited_text.contains("\"total\":3")
        || !limited_text.contains("\"truncated\":true")
    {
        panic!("limit {limited_text}");
    }
    let tail = run(store.as_path(), &["edge", "list", "--tail", "1"]);
    assert_ok(&tail);
    let tail_text = stdout_text(&tail);
    if has_edge(&tail, seed.e1)
        || has_edge(&tail, seed.e2)
        || !has_edge(&tail, seed.e3)
        || !tail_text.contains("\"total\":3")
        || !tail_text.contains("\"truncated\":true")
    {
        panic!("tail {tail_text}");
    }
    let wide = run(store.as_path(), &["edge", "list", "--limit", "9"]);
    assert_ok(&wide);
    if !stdout_text(&wide).contains("\"truncated\":false") {
        panic!("wide {}", stdout_text(&wide));
    }
    let unbounded = run(store.as_path(), &["edge", "list"]);
    assert_ok(&unbounded);
    if stdout_text(&unbounded).contains("\"total\":") {
        panic!("unbounded {}", stdout_text(&unbounded));
    }
}

#[test]
fn edge_list_ids_only_json_and_text() {
    let temp = TempDir::new();
    let store = temp.store();
    let seed = seed_edges(store.as_path());
    let json = run(
        store.as_path(),
        &["edge", "list", "--ids-only", "--limit", "2"],
    );
    assert_ok(&json);
    let text = stdout_text(&json);
    let expect = format!(
        "{{\"ok\":true,\"ids\":[{},{}],\"total\":3,\"truncated\":true}}\n",
        seed.e1, seed.e2
    );
    if text != expect {
        panic!("ids json {text}");
    }
    let plain = run(
        store.as_path(),
        &["--format", "text", "edge", "list", "--ids-only"],
    );
    assert_eq!(exit_code(&plain), 0);
    let lines = stdout_text(&plain);
    let expect_text = format!("{}\n{}\n{}\n", seed.e1, seed.e2, seed.e3);
    if lines != expect_text {
        panic!("ids text {lines}");
    }
    let empty = run(
        store.as_path(),
        &[
            "--format",
            "text",
            "edge",
            "list",
            "--src",
            &seed.a.to_string(),
            "--dst",
            &seed.a.to_string(),
            "--ids-only",
        ],
    );
    assert_eq!(exit_code(&empty), 0);
    if stdout_text(&empty) != "\n" {
        panic!("empty ids {}", stdout_text(&empty));
    }
}

#[test]
fn edge_list_window_usage_errors() {
    let temp = TempDir::new();
    let store = temp.store();
    seed_edges(store.as_path());
    assert_fail(
        &run(store.as_path(), &["edge", "list", "--limit", "0"]),
        2,
        "limit",
    );
    assert_fail(
        &run(store.as_path(), &["edge", "list", "--limit="]),
        2,
        "limit",
    );
    assert_fail(
        &run(store.as_path(), &["edge", "list", "--tail", "nope"]),
        2,
        "tail",
    );
    assert_fail(
        &run(store.as_path(), &["edge", "list", "--tail", "-1"]),
        2,
        "tail",
    );
    assert_fail(
        &run(
            store.as_path(),
            &["edge", "list", "--limit", "1", "--tail", "1"],
        ),
        2,
        "exclusiveFlag",
    );
    let last = run(
        store.as_path(),
        &["edge", "list", "--limit", "1", "--limit", "2"],
    );
    assert_ok(&last);
    if !stdout_text(&last).contains("\"total\":3")
        || stdout_text(&last).matches("\"edge\":").count() != 2
    {
        panic!("last limit {}", stdout_text(&last));
    }
}

#[test]
fn edge_list_help_and_valid_flags() {
    let help = run(
        Path::new("."),
        &["--format", "text", "help", "edge", "list"],
    );
    assert_eq!(exit_code(&help), 0);
    let text = stdout_text(&help);
    if !text.contains("[--limit N]")
        || !text.contains("[--tail N]")
        || !text.contains("[--ids-only]")
        || !text.contains("[--strict]")
    {
        panic!("edge help {text}");
    }
    let temp = TempDir::new();
    let store = temp.store();
    seed_edges(store.as_path());
    let unexpected = run(store.as_path(), &["edge", "list", "--after", "1"]);
    assert_fail(&unexpected, 2, "unexpectedFlag");
    let err = stderr_text(&unexpected);
    if !err.contains("\"--limit\"")
        || !err.contains("\"--tail\"")
        || !err.contains("\"--ids-only\"")
    {
        panic!("validFlags {err}");
    }
}

#[test]
fn edge_list_strict_text_warning() {
    let temp = TempDir::new();
    let store = temp.store();
    seed_edges(store.as_path());
    let warned = run(
        store.as_path(),
        &[
            "--format", "text", "edge", "list", "--kind", "missing", "--limit", "1",
        ],
    );
    assert_eq!(exit_code(&warned), 0);
    let err = stderr_text(&warned);
    if !err.contains("unknownKinds missing")
        || !err.contains("use --strict to fail on unknown kinds")
    {
        panic!("warn {err}");
    }
    assert_fail(
        &run(
            store.as_path(),
            &["edge", "list", "--kind", "missing", "--strict"],
        ),
        3,
        "notFound",
    );
}

#[test]
fn edge_list_as_of_and_src_filter() {
    let temp = TempDir::new();
    let store = temp.store();
    let seed = seed_edges(store.as_path());
    let as_of = run(
        store.as_path(),
        &[
            "--as-of",
            &seed.e2.to_string(),
            "edge",
            "list",
            "--limit",
            "9",
        ],
    );
    assert_ok(&as_of);
    let as_of_text = stdout_text(&as_of);
    if !as_of_text.contains("\"total\":2") || !as_of_text.contains("\"truncated\":false") {
        panic!("as-of {as_of_text}");
    }
    let src = run(
        store.as_path(),
        &[
            "edge",
            "list",
            "--src",
            &seed.a.to_string(),
            "--ids-only",
            "--tail",
            "1",
        ],
    );
    assert_ok(&src);
    let src_text = stdout_text(&src);
    let expect = format!(
        "{{\"ok\":true,\"ids\":[{}],\"total\":2,\"truncated\":true}}\n",
        seed.e3
    );
    if src_text != expect {
        panic!("src {src_text}");
    }
    let _ = seed.b;
    let _ = seed.c;
}

#[test]
fn event_list_limit_truncated_and_last_page() {
    let temp = TempDir::new();
    let store = temp.store();
    seed_edges(store.as_path());
    let unbounded = run(store.as_path(), &["event", "list"]);
    assert_ok(&unbounded);
    let unbounded_text = stdout_text(&unbounded);
    if unbounded_text.contains("\"truncated\":") || unbounded_text.contains("\"total\":") {
        panic!("unbounded {unbounded_text}");
    }
    let ids = event_ids(&unbounded_text);
    if ids.len() < 4 {
        panic!("events {unbounded_text}");
    }
    let page = run(store.as_path(), &["event", "list", "--limit", "2"]);
    assert_ok(&page);
    let page_text = stdout_text(&page);
    if event_ids(&page_text) != ids[..2]
        || !page_text.contains(&format!("\"total\":{}", ids.len()))
        || !page_text.contains("\"truncated\":true")
    {
        panic!("page {page_text}");
    }
    let last = run(
        store.as_path(),
        &["event", "list", "--limit", &ids.len().to_string()],
    );
    assert_ok(&last);
    let last_text = stdout_text(&last);
    if event_ids(&last_text) != ids || !last_text.contains("\"truncated\":false") {
        panic!("last {last_text}");
    }
}

#[test]
fn event_list_after_empty_and_as_of() {
    let temp = TempDir::new();
    let store = temp.store();
    let seed = seed_edges(store.as_path());
    let after = run(
        store.as_path(),
        &["event", "list", "--after", "1", "--limit", "2"],
    );
    assert_ok(&after);
    let after_text = stdout_text(&after);
    if !after_text.contains("\"truncated\":true") || event_ids(&after_text) != vec![2, 3] {
        panic!("after {after_text}");
    }
    let empty = run(
        store.as_path(),
        &["event", "list", "--after", "999", "--limit", "2"],
    );
    assert_ok(&empty);
    let empty_text = stdout_text(&empty);
    if empty_text != "{\"ok\":true,\"events\":[],\"total\":0,\"truncated\":false}\n" {
        panic!("empty {empty_text}");
    }
    let as_of = run(
        store.as_path(),
        &[
            "--as-of",
            &seed.e1.to_string(),
            "event",
            "list",
            "--limit",
            "2",
        ],
    );
    assert_ok(&as_of);
    let as_of_text = stdout_text(&as_of);
    if event_ids(&as_of_text) != vec![1, 2] || !as_of_text.contains("\"truncated\":true") {
        panic!("as-of {as_of_text}");
    }
    let as_of_last = run(
        store.as_path(),
        &[
            "--as-of", "3", "event", "list", "--after", "1", "--limit", "9",
        ],
    );
    assert_ok(&as_of_last);
    let as_of_last_text = stdout_text(&as_of_last);
    if event_ids(&as_of_last_text) != vec![2, 3]
        || !as_of_last_text.contains("\"total\":2")
        || !as_of_last_text.contains("\"truncated\":false")
    {
        panic!("as-of last {as_of_last_text}");
    }
}

#[test]
fn event_list_rejects_tail_and_ids_only() {
    let temp = TempDir::new();
    let store = temp.store();
    seed_edges(store.as_path());
    assert_fail(
        &run(store.as_path(), &["event", "list", "--tail", "1"]),
        2,
        "unexpectedFlag",
    );
    assert_fail(
        &run(store.as_path(), &["event", "list", "--ids-only"]),
        2,
        "unexpectedFlag",
    );
    assert_fail(
        &run(store.as_path(), &["event", "list", "--limit", "0"]),
        2,
        "limit",
    );
}
