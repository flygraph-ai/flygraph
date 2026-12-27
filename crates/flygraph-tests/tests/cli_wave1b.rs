use flygraph_spec::encode_header_version;
use flygraph_store::log_path;
use std::fs::{self, OpenOptions};
use std::io::Write;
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
            std::env::temp_dir().join(format!("flygraph-cli-wave1b-{}-{}", std::process::id(), id));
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

fn run_now(dir: &Path, now: &str, args: &[&str]) -> Output {
    let mut command = Command::new(flygraph_bin());
    command.arg("--dir").arg(dir);
    command.args(args);
    command.env("FLYGRAPH_NOW", now);
    match command.output() {
        Ok(output) => output,
        Err(_) => panic!("spawn"),
    }
}

fn run(dir: &Path, args: &[&str]) -> Output {
    run_now(dir, "10", args)
}

fn run_wall(dir: &Path, args: &[&str]) -> Output {
    let mut command = Command::new(flygraph_bin());
    command.arg("--dir").arg(dir);
    command.args(args);
    command.env_remove("FLYGRAPH_NOW");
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

fn seed_claim(dir: &Path) -> (u64, u64) {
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
            "20",
        ],
    ));
    (node, claim)
}

fn assert_same_as_of(dir: &Path, as_of: &str, args: &[&str]) -> String {
    let mut as_of_args = vec!["--as-of", as_of];
    as_of_args.extend_from_slice(args);
    let first = run_wall(dir, &as_of_args);
    let second = run_wall(dir, &as_of_args);
    assert_ok(&first);
    assert_ok(&second);
    if stdout_text(&first) != stdout_text(&second) {
        panic!("as-of drifted");
    }
    stdout_text(&second)
}

#[test]
fn as_of_claim_ready_and_unclaimed_ignore_wall_clock() {
    let temp = TempDir::new();
    let store = temp.store();
    let (node, claim) = seed_claim(store.as_path());
    let as_of = claim.to_string();
    let claims = assert_same_as_of(store.as_path(), &as_of, &["claim", "list"]);
    if !claims.contains(&format!("\"claim\":{claim}")) {
        panic!("as-of claim {claims}");
    }
    let ready = assert_same_as_of(store.as_path(), &as_of, &["node", "ready"]);
    if ready.contains(&format!("\"node\":{node}")) {
        panic!("ready held {ready}");
    }
    let _ = assert_same_as_of(store.as_path(), &as_of, &["node", "unclaimed"]);
    let live_ready = run_now(store.as_path(), "40", &["node", "ready"]);
    assert_ok(&live_ready);
    if !stdout_text(&live_ready).contains(&format!("\"node\":{node}")) {
        panic!("live ready {}", stdout_text(&live_ready));
    }
}

fn assert_get_status(dir: &Path, now: &str, claim: &str, status: &str) {
    let got = run_now(dir, now, &["claim", "get", claim]);
    assert_ok(&got);
    if !stdout_text(&got).contains(&format!("\"status\":\"{status}\"")) {
        panic!("get {}", stdout_text(&got));
    }
}

fn assert_listed(dir: &Path, now: &str, claim: u64, present: bool) {
    let listed = run_now(dir, now, &["claim", "list"]);
    assert_ok(&listed);
    let found = stdout_text(&listed).contains(&format!("\"claim\":{claim}"));
    if found != present {
        panic!("list {}", stdout_text(&listed));
    }
}

#[test]
fn claim_get_expiry_boundaries_match_list() {
    let temp = TempDir::new();
    let store = temp.store();
    let (_node, claim) = seed_claim(store.as_path());
    let claim_text = claim.to_string();
    assert_get_status(store.as_path(), "19", &claim_text, "leased");
    assert_listed(store.as_path(), "19", claim, true);
    assert_get_status(store.as_path(), "20", &claim_text, "expired");
    assert_listed(store.as_path(), "20", claim, false);
    assert_get_status(store.as_path(), "21", &claim_text, "expired");
    let text = run_now(
        store.as_path(),
        "21",
        &["--format", "text", "claim", "get", &claim_text],
    );
    assert_eq!(exit_code(&text), 0);
    if !stdout_text(&text).contains(" expired ") {
        panic!("text {}", stdout_text(&text));
    }
    let as_of = run_wall(
        store.as_path(),
        &["--as-of", &claim_text, "claim", "get", &claim_text],
    );
    assert_ok(&as_of);
    if !stdout_text(&as_of).contains("\"status\":\"leased\"") {
        panic!("as-of get {}", stdout_text(&as_of));
    }
}

fn assert_as_of_claims(dir: &Path, as_of: &str, claim: u64, present: bool) {
    let listed = run_wall(dir, &["--as-of", as_of, "claim", "list"]);
    assert_ok(&listed);
    let found = stdout_text(&listed).contains(&format!("\"claim\":{claim}"));
    if found != present {
        panic!("as-of {as_of} {}", stdout_text(&listed));
    }
}

fn assert_as_of_effective(dir: &Path, as_of: &str, effective: &str) {
    let status = run_wall(dir, &["--as-of", as_of, "status"]);
    assert_ok(&status);
    if !stdout_text(&status).contains(&format!("\"effectiveTime\":{effective}")) {
        panic!("status as-of {as_of} {}", stdout_text(&status));
    }
}

#[test]
fn as_of_past_last_event_uses_live_effective_time() {
    let temp = TempDir::new();
    let store = temp.store();
    let (_node, claim) = seed_claim(store.as_path());
    let last = claim.to_string();
    let next = (claim + 1).to_string();
    assert_as_of_claims(store.as_path(), &last, claim, true);
    assert_as_of_effective(store.as_path(), &last, "10");
    assert_as_of_claims(store.as_path(), &next, claim, false);
    assert_as_of_claims(store.as_path(), "999999", claim, false);
    let live = run_wall(store.as_path(), &["claim", "list"]);
    assert_ok(&live);
    if stdout_text(&live).contains(&format!("\"claim\":{claim}")) {
        panic!("live {}", stdout_text(&live));
    }
    let future_status = run_wall(store.as_path(), &["--as-of", &next, "status"]);
    assert_ok(&future_status);
    if stdout_text(&future_status).contains("\"effectiveTime\":10") {
        panic!("future status {}", stdout_text(&future_status));
    }
}

#[test]
fn as_of_honors_explicit_now_after_expiry() {
    let temp = TempDir::new();
    let store = temp.store();
    let (_node, claim) = seed_claim(store.as_path());
    let as_of = claim.to_string();
    let listed = run(
        store.as_path(),
        &["--as-of", &as_of, "--now", "25", "claim", "list"],
    );
    assert_ok(&listed);
    if stdout_text(&listed).contains(&format!("\"claim\":{claim}")) {
        panic!("explicit now list {}", stdout_text(&listed));
    }
    let got = run(
        store.as_path(),
        &["--as-of", &as_of, "--now", "25", "claim", "get", &as_of],
    );
    assert_ok(&got);
    if !stdout_text(&got).contains("\"status\":\"expired\"") {
        panic!("explicit now get {}", stdout_text(&got));
    }
    let status = run(
        store.as_path(),
        &["--as-of", &as_of, "--now", "25", "status"],
    );
    assert_ok(&status);
    let status_text = stdout_text(&status);
    if !status_text.contains("\"now\":25") || !status_text.contains("\"effectiveTime\":25") {
        panic!("explicit now status {status_text}");
    }
    let clock = run_wall(store.as_path(), &["--as-of", &as_of, "clock"]);
    assert_ok(&clock);
    if !stdout_text(&clock).contains("\"effectiveTime\":10") {
        panic!("default as-of clock {}", stdout_text(&clock));
    }
}

#[test]
fn edge_list_and_get_include_endpoint_keys() {
    let temp = TempDir::new();
    let store = temp.store();
    assert_ok(&run(store.as_path(), &["init"]));
    assert_ok(&run(store.as_path(), &["vocab", "add", "task"]));
    assert_ok(&run(store.as_path(), &["vocab", "add", "depends"]));
    let src = json_id(&run(
        store.as_path(),
        &["node", "create", "--key", "src-a", "--kind", "task"],
    ));
    let dst = json_id(&run(store.as_path(), &["node", "create", "--kind", "task"]));
    let edge = json_id(&run(
        store.as_path(),
        &[
            "edge",
            "record",
            &src.to_string(),
            &dst.to_string(),
            "depends",
        ],
    ));
    let listed = run(store.as_path(), &["edge", "list"]);
    assert_ok(&listed);
    let listed_text = stdout_text(&listed);
    if !listed_text.contains(&format!("\"src\":{src}"))
        || !listed_text.contains(&format!("\"dst\":{dst}"))
        || !listed_text.contains("\"srcKey\":\"src-a\"")
        || !listed_text.contains("\"dstKey\":null")
    {
        panic!("edge list {listed_text}");
    }
    let got = run(store.as_path(), &["edge", "get", &edge.to_string()]);
    assert_ok(&got);
    let got_text = stdout_text(&got);
    if !got_text.contains("\"srcKey\":\"src-a\"") || !got_text.contains("\"dstKey\":null") {
        panic!("edge get {got_text}");
    }
    let text = run(
        store.as_path(),
        &["--format", "text", "edge", "get", &edge.to_string()],
    );
    assert_eq!(exit_code(&text), 0);
    let expect = format!("{edge} {src} {dst} depends src-a -");
    if stdout_text(&text).trim() != expect {
        panic!("edge text {}", stdout_text(&text));
    }
}

fn write_legacy(dir: &Path) {
    if fs::create_dir_all(dir).is_err() {
        panic!("legacy dir");
    }
    if fs::write(dir.join("flygraph.db"), b"sqlite").is_err() {
        panic!("legacy db");
    }
}

fn assert_legacy(dir: &Path, args: &[&str]) {
    let output = run(dir, args);
    assert_fail(&output, 2, "legacyStore");
    let err = stderr_text(&output);
    if !err.contains("legacy flygraph.db") || !err.contains("0.2.0") {
        panic!("legacy hint {err}");
    }
}

#[test]
fn legacy_and_mixed_dirs_refuse_consistently() {
    let temp = TempDir::new();
    let legacy = temp.path.join("legacy");
    write_legacy(&legacy);
    assert_legacy(&legacy, &["status"]);
    assert_legacy(&legacy, &["node", "list"]);
    assert_legacy(&legacy, &["vocab", "add", "task"]);
    assert_legacy(&legacy, &["init"]);
    if legacy.join("log").exists() {
        panic!("legacy wrote log");
    }
    let mixed = temp.store();
    assert_ok(&run(mixed.as_path(), &["init"]));
    if fs::write(mixed.join("flygraph.db"), b"sqlite").is_err() {
        panic!("mixed db");
    }
    assert_legacy(mixed.as_path(), &["status"]);
    assert_legacy(mixed.as_path(), &["node", "list"]);
    assert_legacy(mixed.as_path(), &["vocab", "add", "task"]);
    assert_legacy(mixed.as_path(), &["init"]);
}

#[test]
fn v1_header_stays_bad_version() {
    let temp = TempDir::new();
    let store = temp.store();
    assert_ok(&run(store.as_path(), &["init"]));
    let header = encode_header_version(1, flygraph_spec::log_header());
    let mut file = match OpenOptions::new()
        .write(true)
        .open(log_path(store.as_path()))
    {
        Ok(file) => file,
        Err(_) => panic!("open log"),
    };
    if file.write_all(&header).is_err() {
        panic!("write header");
    }
    let status = run(store.as_path(), &["status"]);
    assert_fail(&status, 6, "badVersion");
    assert_fail(&run(store.as_path(), &["node", "list"]), 6, "badVersion");
    assert_fail(
        &run(store.as_path(), &["vocab", "add", "task"]),
        6,
        "badVersion",
    );
    assert_fail(&run(store.as_path(), &["init"]), 6, "badVersion");
}
