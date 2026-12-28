use flygraph_core::{FixedClock, Graph, LogEvent, Op, Record, encode_record};
use flygraph_spec::{encode_frame, encode_header_version, log_header};
use flygraph_store::{Store, log_path};
#[cfg(unix)]
use std::ffi::OsStr;
use std::fs::{self, OpenOptions};
use std::io::Write;
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

static NEXT_DIR: AtomicU64 = AtomicU64::new(1);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> Self {
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("flygraph-cli-{}-{}", std::process::id(), id));
        let _ = fs::remove_dir_all(&path);
        if fs::create_dir_all(&path).is_err() {
            panic!("temp dir");
        }
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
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
    let built = locate_bin();
    if built.is_file() {
        built
    } else {
        panic!("missing {}", built.display());
    }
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
    fallback_bin()
}

fn fallback_bin() -> PathBuf {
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
    run_env(dir, args, None)
}

fn run_env(dir: &Path, args: &[&str], now: Option<&str>) -> Output {
    let mut command = Command::new(flygraph_bin());
    command.arg("--dir").arg(dir);
    command.args(args);
    command.env("FLYGRAPH_NOW", "10");
    if let Some(value) = now {
        command.env("FLYGRAPH_NOW", value);
    }
    match command.output() {
        Ok(output) => output,
        Err(_) => panic!("spawn {}", flygraph_bin().display()),
    }
}

fn run_cwd(cwd: &Path, args: &[&str]) -> Output {
    let mut command = Command::new(flygraph_bin());
    command.current_dir(cwd);
    command.args(args);
    command.env("FLYGRAPH_NOW", "10");
    match command.output() {
        Ok(output) => output,
        Err(_) => panic!("spawn {}", flygraph_bin().display()),
    }
}

#[cfg(unix)]
fn run_os(args: &[&OsStr]) -> Output {
    let mut command = Command::new(flygraph_bin());
    command.args(args);
    command.env("FLYGRAPH_NOW", "10");
    match command.output() {
        Ok(output) => output,
        Err(_) => panic!("spawn {}", flygraph_bin().display()),
    }
}

fn stdout_text(output: &Output) -> String {
    match String::from_utf8(output.stdout.clone()) {
        Ok(text) => text,
        Err(_) => panic!("stdout utf8"),
    }
}

fn stderr_text(output: &Output) -> String {
    match String::from_utf8(output.stderr.clone()) {
        Ok(text) => text,
        Err(_) => panic!("stderr utf8"),
    }
}

fn exit_code(output: &Output) -> i32 {
    match output.status.code() {
        Some(code) => code,
        None => panic!("exit"),
    }
}

fn assert_json_object(text: &str) {
    let trimmed = text.trim();
    if !(trimmed.starts_with('{') && trimmed.ends_with('}')) {
        panic!("json object {trimmed}");
    }
    if !balanced(trimmed) {
        panic!("json balance {trimmed}");
    }
}

fn balanced(text: &str) -> bool {
    let mut depth = 0i32;
    let mut in_str = false;
    let mut escape = false;
    for ch in text.chars() {
        if in_str {
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        match ch {
            '"' => in_str = true,
            '{' | '[' => depth += 1,
            '}' | ']' => depth -= 1,
            _ => {}
        }
        if depth < 0 {
            return false;
        }
    }
    depth == 0 && !in_str
}

fn assert_ok(output: &Output) {
    assert_eq!(exit_code(output), 0);
    let text = stdout_text(output);
    assert_json_object(&text);
    if !text.contains("\"ok\":true") {
        panic!("ok true {text}");
    }
    if !stderr_text(output).is_empty() {
        panic!("stderr {}", stderr_text(output));
    }
}

fn assert_fail(output: &Output, exit: i32, category: &str, code: &str) {
    assert_eq!(exit_code(output), exit);
    if !stdout_text(output).is_empty() {
        panic!("stdout {}", stdout_text(output));
    }
    let text = stderr_text(output);
    assert_json_object(&text);
    if !text.contains("\"ok\":false") {
        panic!("ok false {text}");
    }
    if !text.contains(&format!("\"category\":\"{category}\"")) {
        panic!("category {text}");
    }
    if !text.contains(&format!("\"code\":\"{code}\"")) {
        panic!("code {text}");
    }
    if !text.contains(&format!("\"exit\":{exit}")) {
        panic!("exit field {text}");
    }
}

fn json_id(output: &Output) -> u64 {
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

fn init_store(dir: &Path) {
    let output = run(dir, &["init"]);
    assert_ok(&output);
}

fn seed_person(dir: &Path) -> u64 {
    init_store(dir);
    assert_ok(&run(dir, &["vocab", "add", "person"]));
    let output = run(dir, &["node", "create", "--kind", "person", "--value", "a"]);
    assert_ok(&output);
    json_id(&output)
}

fn encoded(record: &Record) -> Vec<u8> {
    match encode_record(record) {
        Ok(bytes) => bytes,
        Err(_) => panic!("encode"),
    }
}

fn framed(events: &[LogEvent]) -> Vec<u8> {
    match encode_frame(events) {
        Ok(bytes) => bytes,
        Err(_) => panic!("frame"),
    }
}

#[test]
fn help_and_version_succeed() {
    let temp = TempDir::new();
    let help = run(temp.store().as_path(), &["--help"]);
    assert_ok(&help);
    let help_text = stdout_text(&help);
    if !help_text.contains("claim acquire")
        || !help_text.contains("https://github.com/flygraph-ai/skills")
    {
        panic!("help");
    }
    let version = run(temp.store().as_path(), &["-V"]);
    assert_ok(&version);
    if !stdout_text(&version).contains("flygraph") {
        panic!("version");
    }
}

#[test]
fn missing_command_is_usage() {
    let temp = TempDir::new();
    let output = run(temp.store().as_path(), &[]);
    assert_fail(&output, 2, "invalidInput", "missingCommand");
}

#[test]
fn unknown_flag_is_usage() {
    let temp = TempDir::new();
    let output = run(temp.store().as_path(), &["--nope"]);
    assert_fail(&output, 2, "invalidInput", "unknownFlag");
}

#[test]
fn missing_store_is_not_found_and_does_not_create() {
    let temp = TempDir::new();
    let store = temp.store();
    let output = run(&store, &["status"]);
    assert_fail(&output, 3, "notFound", "notFound");
    if store.exists() {
        panic!("created store");
    }
}

#[test]
fn default_dir_is_cwd_flygraph() {
    let temp = TempDir::new();
    let output = run_cwd(temp.path(), &["init"]);
    assert_ok(&output);
    if !temp.path().join(".flygraph").join("log").is_file() {
        panic!("default store");
    }
    let status = run_cwd(temp.path(), &["status"]);
    assert_ok(&status);
}

#[test]
fn init_status_clock_store() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    let status = run(&store, &["status"]);
    assert_ok(&status);
    if !stdout_text(&status).contains("\"lastId\":1") {
        panic!("status");
    }
    assert_ok(&run(&store, &["clock"]));
    assert_ok(&run(&store, &["store"]));
}

#[test]
fn vocab_node_edge_claim_ready_workflow() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    assert_ok(&run(&store, &["vocab", "add", "person"]));
    assert_ok(&run(&store, &["vocab", "add", "knows"]));
    let left = json_id(&run(
        &store,
        &["node", "create", "--kind", "person", "--value", "a"],
    ));
    let right = json_id(&run(&store, &["node", "create", "--kind", "person"]));
    let edge = json_id(&run(
        &store,
        &[
            "edge",
            "record",
            &left.to_string(),
            &right.to_string(),
            "knows",
        ],
    ));
    assert_ok(&run(
        &store,
        &[
            "node",
            "set-kind",
            &left.to_string(),
            "--kind",
            "person",
            "--value",
            "b",
        ],
    ));
    assert_ok(&run(&store, &["vocab", "add", "related"]));
    assert_ok(&run(
        &store,
        &["edge", "label", &edge.to_string(), "related"],
    ));
    let claim = json_id(&run(
        &store,
        &[
            "claim",
            "acquire",
            &left.to_string(),
            "holder",
            "--expires-at",
            "50",
        ],
    ));
    let ready = run(&store, &["node", "ready"]);
    assert_ok(&ready);
    if stdout_text(&ready).contains(&format!("\"node\":{left}")) {
        panic!("held node ready");
    }
    let unclaimed = run(&store, &["node", "unclaimed"]);
    assert_ok(&unclaimed);
    if stdout_text(&unclaimed) != stdout_text(&ready) {
        panic!("unclaimed");
    }
    let history = run(
        &store,
        &["--format", "text", "node", "history", &left.to_string()],
    );
    assert_eq!(exit_code(&history), 0);
    if stdout_text(&history).starts_with('{') {
        panic!("history text");
    }
    assert_ok(&run(&store, &["claim", "list"]));
    assert_ok(&run(&store, &["claim", "get", &claim.to_string()]));
    let moved = json_id(&run(
        &store,
        &[
            "claim",
            "transfer",
            &claim.to_string(),
            "next",
            "--expires-at",
            "80",
        ],
    ));
    assert_ok(&run(&store, &["claim", "history", &moved.to_string()]));
    assert_ok(&run(&store, &["claim", "retire", &moved.to_string()]));
    assert_ok(&run(&store, &["edge", "get", &edge.to_string()]));
    assert_ok(&run(&store, &["edge", "list"]));
    assert_ok(&run(&store, &["edge", "retire", &edge.to_string()]));
    assert_ok(&run(&store, &["node", "history", &left.to_string()]));
    assert_ok(&run(&store, &["node", "get", &left.to_string()]));
    assert_ok(&run(&store, &["node", "list"]));
    assert_ok(&run(&store, &["vocab", "list"]));
    assert_ok(&run(&store, &["event", "list"]));
    assert_ok(&run(&store, &["node", "retire", &right.to_string()]));
    assert_ok(&run(&store, &["vocab", "retire", "knows"]));
}

#[test]
fn as_of_hides_later_nodes() {
    let temp = TempDir::new();
    let store = temp.store();
    let node = seed_person(&store);
    let before = run(&store, &["--as-of", "2", "node", "list"]);
    assert_ok(&before);
    if stdout_text(&before).contains(&format!("\"node\":{node}")) {
        panic!("as-of leaked node");
    }
    let after = run(&store, &["--as-of", "3", "node", "list"]);
    assert_ok(&after);
    if !stdout_text(&after).contains(&format!("\"node\":{node}")) {
        panic!("as-of missing node");
    }
}

#[test]
fn as_of_zero_is_usage() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    let output = run(&store, &["--as-of", "0", "node", "list"]);
    assert_fail(&output, 2, "invalidInput", "asOf");
}

#[test]
fn unknown_node_is_not_found() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    let output = run(&store, &["node", "get", "99"]);
    assert_fail(&output, 3, "notFound", "notFound");
}

#[test]
fn kind_unknown_is_not_found() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    let output = run(&store, &["vocab", "retire", "missing"]);
    assert_fail(&output, 3, "notFound", "kindUnknown");
}

#[test]
fn kind_exists_is_invariant() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    assert_ok(&run(&store, &["vocab", "add", "person"]));
    let output = run(&store, &["vocab", "add", "person"]);
    assert_fail(&output, 5, "invariant", "kindExists");
}

#[test]
fn node_held_is_conflict() {
    let temp = TempDir::new();
    let store = temp.store();
    let node = seed_person(&store);
    assert_ok(&run(
        &store,
        &[
            "claim",
            "acquire",
            &node.to_string(),
            "holder",
            "--expires-at",
            "50",
        ],
    ));
    let output = run(
        &store,
        &[
            "claim",
            "acquire",
            &node.to_string(),
            "other",
            "--expires-at",
            "60",
        ],
    );
    assert_fail(&output, 4, "conflict", "nodeHeld");
}

#[test]
fn claim_expired_is_conflict() {
    let temp = TempDir::new();
    let store = temp.store();
    let node = seed_person(&store);
    let claim = json_id(&run(
        &store,
        &[
            "claim",
            "acquire",
            &node.to_string(),
            "holder",
            "--expires-at",
            "20",
        ],
    ));
    let output = run_env(
        &store,
        &[
            "claim",
            "transfer",
            &claim.to_string(),
            "next",
            "--expires-at",
            "80",
        ],
        Some("20"),
    );
    assert_fail(&output, 4, "conflict", "claimExpired");
}

#[test]
fn locked_write_is_conflict() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    let graph = match Graph::try_open_with_clock(&store, FixedClock::new(10)) {
        Ok(graph) => graph,
        Err(_) => panic!("lock"),
    };
    let output = run(&store, &["vocab", "add", "person"]);
    assert_fail(&output, 4, "conflict", "locked");
    drop(graph);
}

#[test]
fn replay_halt_reports_expected_seq_and_reason() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    assert_ok(&run(&store, &["vocab", "add", "person"]));
    {
        let mut graph = match Store::open(&store) {
            Ok(store) => store,
            Err(_) => panic!("store"),
        };
        let event = LogEvent {
            seq: 3,
            timestamp: 10,
            payload: encoded(&Record::Op(Op::AddKind {
                kind: "person".to_string(),
            })),
        };
        if graph.append(std::slice::from_ref(&event)).is_err() {
            panic!("append");
        }
    }
    let output = run(&store, &["status"]);
    assert_fail(&output, 5, "invariant", "rejected");
    let text = stderr_text(&output);
    if !text.contains("\"expectedSeq\":3") {
        panic!("expectedSeq {text}");
    }
    if !text.contains("\"reason\":\"rejected\"") {
        panic!("reason {text}");
    }
    if !text.contains("\"reject\":\"kindExists\"") {
        panic!("reject {text}");
    }
}

#[test]
fn corrupt_halt_reports_offset_and_damage() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    assert_ok(&run(&store, &["vocab", "add", "person"]));
    let mut bytes = match fs::read(log_path(&store)) {
        Ok(bytes) => bytes,
        Err(_) => panic!("read"),
    };
    let last = bytes.len() - 1;
    bytes[last] ^= 0xFF;
    if fs::write(log_path(&store), &bytes).is_err() {
        panic!("write");
    }
    let output = run(&store, &["status"]);
    assert_eq!(exit_code(&output), 6);
    let text = stderr_text(&output);
    assert_json_object(&text);
    if !text.contains("\"category\":\"storage\"") {
        panic!("storage {text}");
    }
    if !text.contains("\"offset\":") {
        panic!("offset {text}");
    }
    if !text.contains("\"damage\":") {
        panic!("damage {text}");
    }
}

#[test]
fn bad_version_is_storage() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    let bytes = encode_header_version(1, log_header());
    if fs::write(log_path(&store), bytes).is_err() {
        panic!("header");
    }
    let output = run(&store, &["status"]);
    assert_fail(&output, 6, "storage", "badVersion");
}

#[test]
fn text_format_status() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    let output = run(&store, &["--format", "text", "status"]);
    assert_eq!(exit_code(&output), 0);
    let text = stdout_text(&output);
    if !text.contains("lastId 1") || !text.contains("formatVersion 2") {
        panic!("text {text}");
    }
}

#[test]
fn now_flag_overrides_env() {
    let temp = TempDir::new();
    let store = temp.store();
    let mut command = Command::new(flygraph_bin());
    command
        .arg("--dir")
        .arg(&store)
        .args(["--now", "42", "init"]);
    command.env("FLYGRAPH_NOW", "10");
    let output = match command.output() {
        Ok(output) => output,
        Err(_) => panic!("spawn {}", flygraph_bin().display()),
    };
    assert_ok(&output);
    if !stdout_text(&output).contains("\"lastTime\":42") {
        panic!("now {}", stdout_text(&output));
    }
}

#[test]
fn missing_expires_at_is_usage() {
    let temp = TempDir::new();
    let store = temp.store();
    let node = seed_person(&store);
    let output = run(&store, &["claim", "acquire", &node.to_string(), "holder"]);
    assert_fail(&output, 2, "invalidInput", "missingFlag");
}

#[test]
fn as_of_on_write_is_usage() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    let output = run(&store, &["--as-of", "1", "vocab", "add", "person"]);
    assert_fail(&output, 2, "invalidInput", "asOfWrite");
}

fn append_bytes(dir: &Path, bytes: &[u8]) {
    let mut file = match OpenOptions::new().append(true).open(log_path(dir)) {
        Ok(file) => file,
        Err(_) => panic!("append"),
    };
    if file.write_all(bytes).is_err() {
        panic!("write");
    }
}

#[test]
fn torn_tail_recovers_on_write() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    let extra = framed(&[LogEvent {
        seq: 2,
        timestamp: 11,
        payload: encoded(&Record::Op(Op::AddKind {
            kind: "k".to_string(),
        })),
    }]);
    append_bytes(&store, &extra[..3]);
    assert_ok(&run(&store, &["vocab", "add", "person"]));
    let list = run(&store, &["vocab", "list"]);
    assert_ok(&list);
    if !stdout_text(&list).contains("person") {
        panic!("torn");
    }
}

#[test]
fn torn_tail_is_storage_on_read() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    let extra = framed(&[LogEvent {
        seq: 2,
        timestamp: 11,
        payload: encoded(&Record::Op(Op::AddKind {
            kind: "k".to_string(),
        })),
    }]);
    append_bytes(&store, &extra[..3]);
    let before = match fs::read(log_path(&store)) {
        Ok(bytes) => bytes,
        Err(_) => panic!("read"),
    };
    let output = run(&store, &["status"]);
    assert_fail(&output, 6, "storage", "torn");
    let after = match fs::read(log_path(&store)) {
        Ok(bytes) => bytes,
        Err(_) => panic!("read"),
    };
    assert_eq!(after, before);
}

#[test]
fn zero_byte_log_is_corrupt_header_on_read_init_and_write() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    if fs::write(log_path(&store), []).is_err() {
        panic!("truncate");
    }
    assert_fail(&run(&store, &["status"]), 6, "storage", "corruptHeader");
    assert_zero_byte_log(&store);
    assert_fail(&run(&store, &["init"]), 6, "storage", "corruptHeader");
    assert_zero_byte_log(&store);
    assert_fail(
        &run(&store, &["vocab", "add", "person"]),
        6,
        "storage",
        "corruptHeader",
    );
    assert_zero_byte_log(&store);
}

fn assert_zero_byte_log(dir: &Path) {
    let bytes = match fs::read(log_path(dir)) {
        Ok(bytes) => bytes,
        Err(_) => panic!("read"),
    };
    if !bytes.is_empty() {
        panic!("log rewritten");
    }
}

#[cfg(unix)]
fn bad_utf8() -> std::ffi::OsString {
    OsStr::from_bytes(b"\xff").to_os_string()
}

#[cfg(unix)]
#[test]
fn non_utf8_positional_is_usage() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    let bad = bad_utf8();
    let output = run_os(&[
        OsStr::new("--dir"),
        store.as_os_str(),
        OsStr::new("vocab"),
        OsStr::new("add"),
        bad.as_os_str(),
    ]);
    assert_fail(&output, 2, "invalidInput", "invalidUtf8");
}

#[cfg(unix)]
#[test]
fn non_utf8_value_flag_is_usage() {
    let temp = TempDir::new();
    let store = temp.store();
    seed_person(&store);
    let bad = bad_utf8();
    let output = run_os(&[
        OsStr::new("--dir"),
        store.as_os_str(),
        OsStr::new("node"),
        OsStr::new("record"),
        OsStr::new("person"),
        OsStr::new("--value"),
        bad.as_os_str(),
    ]);
    assert_fail(&output, 2, "invalidInput", "invalidUtf8");
}

#[cfg(unix)]
#[test]
fn non_utf8_dir_flag_is_usage() {
    let bad = bad_utf8();
    let output = run_os(&[OsStr::new("--dir"), bad.as_os_str(), OsStr::new("status")]);
    assert_fail(&output, 2, "invalidInput", "invalidUtf8");
}

#[cfg(unix)]
#[test]
fn non_utf8_now_flag_is_usage() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    let bad = bad_utf8();
    let output = run_os(&[
        OsStr::new("--dir"),
        store.as_os_str(),
        OsStr::new("--now"),
        bad.as_os_str(),
        OsStr::new("status"),
    ]);
    assert_fail(&output, 2, "invalidInput", "invalidUtf8");
}

#[test]
fn empty_dir_flag_is_usage_and_creates_no_files() {
    let temp = TempDir::new();
    let output = run_cwd(temp.path(), &["--dir", "", "init", "--now", "5"]);
    assert_fail(&output, 2, "invalidInput", "emptyDir");
    if temp.path().join("lock").exists() {
        panic!("created lock");
    }
    if temp.path().join("log").exists() {
        panic!("created log");
    }
    let names = match fs::read_dir(temp.path()) {
        Ok(entries) => entries.count(),
        Err(_) => panic!("read dir"),
    };
    if names != 0 {
        panic!("created files");
    }
}

#[cfg(unix)]
fn unix_uid() -> u32 {
    let output = match Command::new("id").arg("-u").output() {
        Ok(output) => output,
        Err(_) => panic!("id"),
    };
    let text = match String::from_utf8(output.stdout) {
        Ok(text) => text,
        Err(_) => panic!("uid utf8"),
    };
    match text.trim().parse::<u32>() {
        Ok(uid) => uid,
        Err(_) => panic!("uid parse"),
    }
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    let perms = fs::Permissions::from_mode(mode);
    if fs::set_permissions(path, perms).is_err() {
        panic!("chmod");
    }
}

#[cfg(unix)]
struct RestoreMode {
    path: PathBuf,
    mode: u32,
}

#[cfg(unix)]
impl Drop for RestoreMode {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.path, fs::Permissions::from_mode(self.mode));
    }
}

#[cfg(unix)]
#[test]
fn unreadable_store_dir_is_storage_on_read() {
    if unix_uid() == 0 {
        return;
    }
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    set_mode(&store, 0o000);
    let _restore = RestoreMode {
        path: store.clone(),
        mode: 0o755,
    };
    if fs::read_dir(&store).is_ok() {
        return;
    }
    let output = run(&store, &["status"]);
    assert_fail(&output, 6, "storage", "io");
}

#[test]
fn missing_lock_fails_read_and_is_recreated_on_write() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    let lock = store.join("lock");
    if fs::remove_file(&lock).is_err() {
        panic!("remove lock");
    }
    let output = run(&store, &["status"]);
    assert_fail(&output, 6, "storage", "io");
    if lock.exists() {
        panic!("read created lock");
    }
    assert_ok(&run(&store, &["vocab", "add", "person"]));
    if !lock.is_file() {
        panic!("write missing lock");
    }
}

#[test]
fn missing_lock_is_recreated_on_init() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    let lock = store.join("lock");
    if fs::remove_file(&lock).is_err() {
        panic!("remove lock");
    }
    assert_ok(&run(&store, &["init"]));
    if !lock.is_file() {
        panic!("init missing lock");
    }
}

fn run_without_now(dir: &Path, args: &[&str]) -> Output {
    let mut command = Command::new(flygraph_bin());
    command.arg("--dir").arg(dir);
    command.args(args);
    command.env_remove("FLYGRAPH_NOW");
    match command.output() {
        Ok(output) => output,
        Err(_) => panic!("spawn {}", flygraph_bin().display()),
    }
}

fn assert_keys(text: &str, keys: &[&str]) {
    for key in keys {
        let needle = format!("\"{key}\":");
        if !text.contains(&needle) {
            panic!("missing {key} {text}");
        }
    }
}

fn assert_no_offset_damage(output: &Output) {
    let text = stderr_text(output);
    if text.contains("\"offset\":") || text.contains("\"damage\":") {
        panic!("offset damage {text}");
    }
}

fn unix_now_ms() -> i64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(duration) => match i64::try_from(duration.as_millis()) {
            Ok(value) => value,
            Err(_) => panic!("now overflow"),
        },
        Err(_) => panic!("clock"),
    }
}

#[test]
fn short_help_flag_succeeds() {
    let temp = TempDir::new();
    let help = run(temp.store().as_path(), &["-h"]);
    assert_ok(&help);
    if !stdout_text(&help).contains("claim acquire") {
        panic!("help");
    }
}

#[test]
fn help_rejects_as_of_zero() {
    let temp = TempDir::new();
    let output = run(temp.store().as_path(), &["--as-of", "0", "--help"]);
    assert_fail(&output, 2, "invalidInput", "asOf");
}

#[test]
fn repeated_dir_is_usage() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    let path = match store.to_str() {
        Some(text) => text.to_string(),
        None => panic!("utf8 dir"),
    };
    let output = run(&store, &["--dir", &path, "status"]);
    assert_fail(&output, 2, "invalidInput", "repeatedFlag");
}

#[test]
fn repeated_format_is_usage() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    let output = run(&store, &["--format", "json", "--format", "text", "status"]);
    assert_fail(&output, 2, "invalidInput", "repeatedFlag");
}

#[test]
fn json_escaping_covers_special_characters() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    let kind = "k\"\\\n\t";
    assert_ok(&run(&store, &["vocab", "add", kind]));
    let value = "q\"w\\e\n\t\u{0001}";
    assert_ok(&run(
        &store,
        &["node", "create", "--kind", kind, "--value", value],
    ));
    let listed = run(&store, &["vocab", "list"]);
    assert_ok(&listed);
    let kinds = stdout_text(&listed);
    if !kinds.contains("k\\\"\\\\\\n\\t") {
        panic!("kind escape {kinds}");
    }
    let nodes = run(&store, &["node", "list"]);
    assert_ok(&nodes);
    let text = stdout_text(&nodes);
    if !text.contains("q\\\"w\\\\e\\n\\t\\u0001") {
        panic!("value escape {text}");
    }
    assert_keys(
        &text,
        &["ok", "nodes", "node", "key", "kinds", "kind", "value"],
    );
}

#[test]
fn text_format_covers_help_and_lists() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    assert_ok(&run(&store, &["vocab", "add", "person"]));
    let node = json_id(&run(
        &store,
        &["node", "create", "--kind", "person", "--value", "a"],
    ));
    let help = run(&store, &["--format", "text", "-h"]);
    assert_eq!(exit_code(&help), 0);
    if stdout_text(&help).starts_with('{') {
        panic!("help text");
    }
    let vocab = run(&store, &["--format", "text", "vocab", "list"]);
    assert_eq!(exit_code(&vocab), 0);
    if stdout_text(&vocab).trim() != "person" {
        panic!("vocab text {}", stdout_text(&vocab));
    }
    let nodes = run(&store, &["--format", "text", "node", "list"]);
    assert_eq!(exit_code(&nodes), 0);
    if !stdout_text(&nodes).contains(&format!("{node} person=a")) {
        panic!("node text {}", stdout_text(&nodes));
    }
    let clock = run(&store, &["--format", "text", "clock"]);
    assert_eq!(exit_code(&clock), 0);
    if !stdout_text(&clock).contains("now 10") {
        panic!("clock text {}", stdout_text(&clock));
    }
}

#[test]
fn invalid_flygraph_now_is_usage() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    let output = run_env(&store, &["status"], Some("abc"));
    assert_fail(&output, 2, "invalidInput", "now");
}

#[test]
fn missing_flygraph_now_uses_system_clock() {
    let temp = TempDir::new();
    let store = temp.store();
    let before = unix_now_ms();
    let init = run_without_now(&store, &["init"]);
    assert_ok(&init);
    let clock = run_without_now(&store, &["clock"]);
    assert_ok(&clock);
    let after = unix_now_ms();
    let text = stdout_text(&clock);
    let now = json_i64_field(&text, "now");
    if now < before.saturating_sub(5_000) || now > after.saturating_add(5_000) {
        panic!("system clock {now} {before} {after}");
    }
}

fn json_i64_field(text: &str, key: &str) -> i64 {
    let needle = format!("\"{key}\":");
    let start = match text.find(&needle) {
        Some(index) => index + needle.len(),
        None => panic!("field {key} {text}"),
    };
    let rest = &text[start..];
    let end = rest
        .find(|ch: char| ch != '-' && !ch.is_ascii_digit())
        .unwrap_or(rest.len());
    match rest[..end].parse::<i64>() {
        Ok(value) => value,
        Err(_) => panic!("parse {key} {text}"),
    }
}

#[test]
fn negative_now_is_accepted_and_clamped() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    let status = run(&store, &["--now", "-5", "status"]);
    assert_ok(&status);
    let text = stdout_text(&status);
    if !text.contains("\"now\":-5") {
        panic!("now {text}");
    }
    if !text.contains("\"effectiveTime\":10") {
        panic!("effective {text}");
    }
    let env = run_env(&store, &["clock"], Some("-5"));
    assert_ok(&env);
    if !stdout_text(&env).contains("\"now\":-5") {
        panic!("env now {}", stdout_text(&env));
    }
}

#[test]
fn unexpected_value_and_expires_flags_are_usage() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    assert_fail(
        &run(&store, &["--value", "x", "vocab", "add", "person"]),
        2,
        "invalidInput",
        "unexpectedFlag",
    );
    assert_fail(
        &run(&store, &["--expires-at", "9", "vocab", "list"]),
        2,
        "invalidInput",
        "unexpectedFlag",
    );
}

#[test]
fn json_shape_status_and_missing_store() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    let status = run(&store, &["status"]);
    assert_ok(&status);
    assert_keys(
        &stdout_text(&status),
        &[
            "ok",
            "dir",
            "lastId",
            "lastTime",
            "now",
            "effectiveTime",
            "formatVersion",
        ],
    );
    let missing = run(temp.path().join("absent").as_path(), &["status"]);
    assert_fail(&missing, 3, "notFound", "notFound");
    assert_keys(
        &stderr_text(&missing),
        &["ok", "category", "code", "exit", "message", "kind", "id"],
    );
}

#[test]
fn regular_file_dir_is_not_found_on_read() {
    let temp = TempDir::new();
    let file = temp.path().join("not-a-dir");
    if fs::write(&file, b"x").is_err() {
        panic!("write file");
    }
    let output = run(&file, &["status"]);
    assert_fail(&output, 3, "notFound", "notFound");
}

#[test]
fn directory_log_is_not_found_on_read() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    if fs::remove_file(log_path(&store)).is_err() {
        panic!("remove log");
    }
    if fs::create_dir(store.join("log")).is_err() {
        panic!("log dir");
    }
    let output = run(&store, &["status"]);
    assert_fail(&output, 3, "notFound", "notFound");
}

#[test]
fn concurrent_shared_readers_succeed() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    let mut handles = Vec::new();
    let mut index = 0;
    while index < 8 {
        let dir = store.clone();
        handles.push(thread::spawn(move || run(&dir, &["status"])));
        index += 1;
    }
    for handle in handles {
        let output = match handle.join() {
            Ok(output) => output,
            Err(_) => panic!("join"),
        };
        assert_ok(&output);
    }
}

#[test]
fn header_version_and_torn_omit_offset_and_damage() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    if fs::write(log_path(&store), []).is_err() {
        panic!("truncate");
    }
    let header = run(&store, &["status"]);
    assert_fail(&header, 6, "storage", "corruptHeader");
    assert_no_offset_damage(&header);
    init_store_bytes(&store);
    let bytes = encode_header_version(1, log_header());
    if fs::write(log_path(&store), bytes).is_err() {
        panic!("header");
    }
    let version = run(&store, &["status"]);
    assert_fail(&version, 6, "storage", "badVersion");
    assert_no_offset_damage(&version);
    init_store_bytes(&store);
    let extra = framed(&[LogEvent {
        seq: 2,
        timestamp: 11,
        payload: encoded(&Record::Op(Op::AddKind {
            kind: "k".to_string(),
        })),
    }]);
    append_bytes(&store, &extra[..3]);
    let torn = run(&store, &["status"]);
    assert_fail(&torn, 6, "storage", "torn");
    assert_no_offset_damage(&torn);
}

fn init_store_bytes(dir: &Path) {
    let _ = fs::remove_dir_all(dir);
    init_store(dir);
}
