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
            std::env::temp_dir().join(format!("flygraph-cli-wave2-{}-{}", std::process::id(), id));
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

fn seed_claimed_node(dir: &Path) -> (u64, u64) {
    assert_ok(&run(dir, &["init"]));
    assert_ok(&run(dir, &["vocab", "add", "task"]));
    let node = json_id(&run(
        dir,
        &["node", "create", "--key", "task-a", "--kind", "task"],
    ));
    let claim = json_id(&run(
        dir,
        &[
            "claim",
            "acquire",
            &node.to_string(),
            "holder",
            "--expires-at",
            "50",
        ],
    ));
    (node, claim)
}

#[test]
fn retiring_node_drops_claim_list_and_preserves_as_of() {
    let temp = TempDir::new();
    let store = temp.store();
    let (node, claim) = seed_claimed_node(store.as_path());
    let listed = run(store.as_path(), &["claim", "list"]);
    assert_ok(&listed);
    if !stdout_text(&listed).contains(&format!("\"claim\":{claim}")) {
        panic!("listed {}", stdout_text(&listed));
    }
    assert_ok(&run(
        store.as_path(),
        &["node", "retire", &node.to_string()],
    ));
    let after = run(store.as_path(), &["claim", "list"]);
    assert_ok(&after);
    if stdout_text(&after).contains(&format!("\"claim\":{claim}")) {
        panic!("after {}", stdout_text(&after));
    }
    let by_node = run(
        store.as_path(),
        &["claim", "list", "--node", &node.to_string()],
    );
    assert_ok(&by_node);
    if stdout_text(&by_node).contains(&format!("\"claim\":{claim}")) {
        panic!("by node {}", stdout_text(&by_node));
    }
    let got = run(store.as_path(), &["claim", "get", &claim.to_string()]);
    assert_ok(&got);
    if !stdout_text(&got).contains("\"status\":\"leased\"") {
        panic!("get {}", stdout_text(&got));
    }
    let historical = run(
        store.as_path(),
        &["--as-of", &claim.to_string(), "claim", "list"],
    );
    assert_ok(&historical);
    if !stdout_text(&historical).contains(&format!("\"claim\":{claim}")) {
        panic!("as-of {}", stdout_text(&historical));
    }
}

#[test]
fn done_kind_ready_excludes_finished_nodes() {
    let temp = TempDir::new();
    let store = temp.store();
    assert_ok(&run(store.as_path(), &["init"]));
    assert_ok(&run(store.as_path(), &["vocab", "add", "task"]));
    assert_ok(&run(store.as_path(), &["vocab", "add", "done"]));
    assert_ok(&run(store.as_path(), &["vocab", "add", "depends"]));
    let src = json_id(&run(store.as_path(), &["node", "create", "--kind", "task"]));
    let dst = json_id(&run(store.as_path(), &["node", "create", "--kind", "task"]));
    assert_ok(&run(
        store.as_path(),
        &[
            "edge",
            "record",
            &src.to_string(),
            &dst.to_string(),
            "depends",
        ],
    ));
    assert_ok(&run(
        store.as_path(),
        &["node", "set-kind", &dst.to_string(), "--kind", "done"],
    ));
    let ready = run(
        store.as_path(),
        &[
            "node",
            "ready",
            "--depends-on",
            "depends",
            "--done-kind",
            "done",
        ],
    );
    assert_ok(&ready);
    let text = stdout_text(&ready);
    if !text.contains(&format!("\"node\":{src}")) {
        panic!("src {text}");
    }
    if text.contains(&format!("\"node\":{dst}")) {
        panic!("dst {text}");
    }
    let without_done = run(
        store.as_path(),
        &["node", "ready", "--depends-on", "depends"],
    );
    assert_ok(&without_done);
    if stdout_text(&without_done).contains(&format!("\"node\":{src}")) {
        panic!("blocked {}", stdout_text(&without_done));
    }
}
