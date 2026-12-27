#[cfg(unix)]
use std::ffi::OsStr;
use std::fs;
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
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
            std::env::temp_dir().join(format!("flygraph-cli-v110-{}-{}", std::process::id(), id));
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

fn run_raw(args: &[&str]) -> Output {
    let mut command = Command::new(flygraph_bin());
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

fn assert_ok(output: &Output) {
    assert_eq!(exit_code(output), 0);
    if !stdout_text(output).contains("\"ok\":true") {
        panic!("ok {}", stdout_text(output));
    }
}

fn assert_fail(output: &Output, exit: i32, code: &str) {
    assert_eq!(exit_code(output), exit);
    let text = stderr_text(output);
    if !text.contains(&format!("\"code\":\"{code}\"")) {
        panic!("code {text}");
    }
    if !text.contains(&format!("\"exit\":{exit}")) {
        panic!("exit {text}");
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
    assert_ok(&run(dir, &["init"]));
}

fn seed_task(dir: &Path) -> u64 {
    init_store(dir);
    assert_ok(&run(dir, &["vocab", "add", "task"]));
    json_id(&run(
        dir,
        &["node", "create", "--kind", "task", "--value", "a"],
    ))
}

#[test]
fn version_is_2_1_1() {
    let output = run_raw(&["--version"]);
    assert_ok(&output);
    if !stdout_text(&output).contains("\"version\":\"2.1.1\"") {
        panic!("version {}", stdout_text(&output));
    }
}

#[test]
fn help_command_and_targeted_help_succeed() {
    let help = run_raw(&["help"]);
    assert_ok(&help);
    let text = stdout_text(&help);
    if !text.contains("claim acquire") || !text.contains("--expires-at") || !text.contains("exit 2")
    {
        panic!("global help {text}");
    }
    let group = run_raw(&["help", "claim"]);
    assert_ok(&group);
    let group_text = stdout_text(&group);
    if !group_text.contains("claim acquire") || group_text.contains("node record") {
        panic!("group help {group_text}");
    }
    let sub = run_raw(&["help", "claim", "acquire"]);
    assert_ok(&sub);
    let sub_text = stdout_text(&sub);
    if !sub_text.contains("--expires-at")
        || !sub_text.contains("--ttl-ms")
        || sub_text.contains("node record")
    {
        panic!("sub help {sub_text}");
    }
    let flag_group = run_raw(&["claim", "--help"]);
    assert_ok(&flag_group);
    if !stdout_text(&flag_group).contains("claim acquire") {
        panic!("claim --help {}", stdout_text(&flag_group));
    }
    let flag_sub = run_raw(&["claim", "acquire", "-h"]);
    assert_ok(&flag_sub);
    if !stdout_text(&flag_sub).contains("required flags: --expires-at MS or --ttl-ms MS") {
        panic!("claim acquire -h {}", stdout_text(&flag_sub));
    }
}

#[test]
fn help_unknown_topic_is_usage() {
    let output = run_raw(&["help", "nope"]);
    assert_fail(&output, 2, "unknownCommand");
    if !stderr_text(&output).contains("\"hint\":") {
        panic!("hint {}", stderr_text(&output));
    }
    let nested = run_raw(&["help", "claim", "nope"]);
    assert_fail(&nested, 2, "unknownCommand");
    if !stderr_text(&nested).contains("\"message\":\"nope\"") {
        panic!("nested help {}", stderr_text(&nested));
    }
}

#[test]
fn equals_flag_syntax_works() {
    let temp = TempDir::new();
    let store = temp.store();
    let dir_flag = format!("--dir={}", store.display());
    assert_ok(&run_raw(&[&dir_flag, "init"]));
    let text_status = run_raw(&[&dir_flag, "--format=text", "status"]);
    assert_eq!(exit_code(&text_status), 0);
    let text_status_out = stdout_text(&text_status);
    if !text_status_out.contains("lastId 1") || !text_status_out.contains("formatVersion 2") {
        panic!("text status {text_status_out}");
    }
    assert_ok(&run(store.as_path(), &["vocab", "add", "task"]));
    assert_ok(&run(store.as_path(), &["vocab", "add", "note"]));
    assert_ok(&run(store.as_path(), &["vocab", "add", "blocks"]));
    let node = json_id(&run(
        store.as_path(),
        &["node", "create", "--kind", "task", "--value=planned"],
    ));
    let other = json_id(&run(store.as_path(), &["node", "create", "--kind", "note"]));
    assert_ok(&run(
        store.as_path(),
        &[
            "edge",
            "record",
            &node.to_string(),
            &other.to_string(),
            "blocks",
        ],
    ));
    let ready = run(
        store.as_path(),
        &[
            "node",
            "ready",
            "--depends-on=blocks",
            "--kind=task",
            "--exclude-kind=note",
        ],
    );
    assert_ok(&ready);
    let listed = run(store.as_path(), &["node", "list", "--kind=task"]);
    assert_ok(&listed);
    if !stdout_text(&listed).contains(&format!("\"node\":{node}")) {
        panic!("kind filter {}", stdout_text(&listed));
    }
    let as_of = run(store.as_path(), &["--as-of=1", "node", "list"]);
    assert_ok(&as_of);
    let now = run(store.as_path(), &["--now=10", "clock"]);
    assert_ok(&now);
    let claim = run(
        store.as_path(),
        &[
            "claim",
            "acquire",
            &node.to_string(),
            "holder",
            "--expires-at=50",
        ],
    );
    assert_ok(&claim);
}

#[test]
fn usage_errors_include_flag_hints() {
    let unknown = run_raw(&["--nope"]);
    assert_fail(&unknown, 2, "unknownFlag");
    if !stderr_text(&unknown).contains("\"validFlags\":") {
        panic!("validFlags {}", stderr_text(&unknown));
    }
    let temp = TempDir::new();
    let store = temp.store();
    let node = seed_task(store.as_path());
    let missing = run(
        store.as_path(),
        &["claim", "acquire", &node.to_string(), "holder"],
    );
    assert_fail(&missing, 2, "missingFlag");
    if !stderr_text(&missing).contains("--expires-at")
        || !stderr_text(&missing).contains("--ttl-ms")
    {
        panic!("missing hint {}", stderr_text(&missing));
    }
    let command = run_raw(&["nope"]);
    assert_fail(&command, 2, "unknownCommand");
    if !stderr_text(&command).contains("\"hint\":") {
        panic!("command hint {}", stderr_text(&command));
    }
}

#[cfg(unix)]
#[test]
fn invalid_utf8_flygraph_now_is_usage() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(store.as_path());
    let mut command = Command::new(flygraph_bin());
    command.arg("--dir").arg(store.as_path()).arg("status");
    command.env("FLYGRAPH_NOW", OsStr::from_bytes(&[0xff, 0xfe]));
    let output = match command.output() {
        Ok(output) => output,
        Err(_) => panic!("spawn"),
    };
    assert_fail(&output, 2, "now");
}

#[test]
fn status_text_includes_dir() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(store.as_path());
    let output = run(store.as_path(), &["--format", "text", "status"]);
    assert_eq!(exit_code(&output), 0);
    let text = stdout_text(&output);
    if !text.contains("dir ") || !text.contains("lastId 1") || !text.contains("formatVersion 2") {
        panic!("status text {text}");
    }
}

#[test]
fn status_and_store_text_include_format_version() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(store.as_path());
    let status = run(store.as_path(), &["--format", "text", "status"]);
    let store_out = run(store.as_path(), &["--format", "text", "store"]);
    assert_eq!(exit_code(&status), 0);
    assert_eq!(exit_code(&store_out), 0);
    let status_text = stdout_text(&status);
    let store_text = stdout_text(&store_out);
    if status_text != store_text {
        panic!("alias {status_text} {store_text}");
    }
    for line in [
        "dir ",
        "lastId 1",
        "lastTime 10",
        "now 10",
        "effectiveTime 10",
        "formatVersion 2",
    ] {
        if !status_text.contains(line) {
            panic!("status text {status_text}");
        }
    }
}

fn help_text(args: &[&str]) -> String {
    let output = run_raw(args);
    assert_eq!(exit_code(&output), 0);
    stdout_text(&output)
}

fn assert_help_contains(text: &str, lines: &[&str]) {
    for line in lines {
        if !text.contains(line) {
            panic!("help {text}");
        }
    }
}

#[test]
fn help_marks_repeatable_ready_flags() {
    let text = help_text(&["--format", "text", "node", "ready", "--help"]);
    assert_help_contains(
        &text,
        &[
            "[--depends-on KIND]...",
            "[--kind KIND]...",
            "[--exclude-kind KIND]...",
            "[--limit N]",
            "[--tail N]",
            "[--ids-only]",
            "[--strict]",
            "repeatable flags: --depends-on --done-kind --all-of --kind --exclude-kind",
            "repeatedFlag: --dir --format",
            "src depends on dst",
            "edge record SRC DST KIND blocks SRC while DST is live and DST has no --done-kind",
        ],
    );
}

#[test]
fn help_marks_repeatable_kind_list_flags() {
    let node_list = help_text(&["--format", "text", "help", "node", "list"]);
    assert_help_contains(
        &node_list,
        &[
            "[--kind KIND]...",
            "[--exclude-kind KIND]...",
            "[--limit N]",
            "[--ids-only]",
            "[--strict]",
            "repeatable flags: --all-of --kind --exclude-kind",
            "repeatedFlag: --dir --format",
        ],
    );
    let edge_list = help_text(&["--format", "text", "edge", "list", "-h"]);
    assert_help_contains(
        &edge_list,
        &[
            "[--kind KIND]...",
            "[--limit N]",
            "[--tail N]",
            "[--ids-only]",
            "[--strict]",
            "repeatable flags: --kind",
        ],
    );
}

#[test]
fn help_marks_status_store_aliases() {
    let status = help_text(&["--format", "text", "status", "--help"]);
    let store_help = help_text(&["--format", "text", "store", "--help"]);
    assert_help_contains(&status, &["status and store are aliases"]);
    assert_help_contains(&store_help, &["status and store are aliases"]);
}

#[test]
fn edge_history_returns_rows() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(store.as_path());
    assert_ok(&run(store.as_path(), &["vocab", "add", "task"]));
    assert_ok(&run(store.as_path(), &["vocab", "add", "blocks"]));
    let src = json_id(&run(store.as_path(), &["node", "create", "--kind", "task"]));
    let dst = json_id(&run(store.as_path(), &["node", "create", "--kind", "task"]));
    let edge = json_id(&run(
        store.as_path(),
        &[
            "edge",
            "record",
            &src.to_string(),
            &dst.to_string(),
            "blocks",
        ],
    ));
    assert_ok(&run(store.as_path(), &["vocab", "add", "links"]));
    assert_ok(&run(
        store.as_path(),
        &["edge", "label", &edge.to_string(), "links"],
    ));
    let history = run(store.as_path(), &["edge", "history", &edge.to_string()]);
    assert_ok(&history);
    let text = stdout_text(&history);
    if !text.contains("\"history\":") || !text.contains("\"entry\":\"linked\"") {
        panic!("edge history {text}");
    }
    let missing = run(store.as_path(), &["edge", "history", "99"]);
    assert_fail(&missing, 3, "notFound");
}

#[test]
fn retire_kind_event_id_is_event() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(store.as_path());
    let vocab = json_id(&run(store.as_path(), &["vocab", "add", "task"]));
    let retired = json_id(&run(store.as_path(), &["vocab", "retire", "task"]));
    let live = run(store.as_path(), &["node", "get", &vocab.to_string()]);
    assert_fail(&live, 3, "notFound");
    if !stderr_text(&live).contains("\"actualType\":\"retiredVocab\"") {
        panic!("vocab type {}", stderr_text(&live));
    }
    let event = run(store.as_path(), &["node", "get", &retired.to_string()]);
    assert_fail(&event, 3, "notFound");
    if !stderr_text(&event).contains("\"actualType\":\"event\"") {
        panic!("retire type {}", stderr_text(&event));
    }
}

#[test]
fn label_clears_value_and_replaces_kind() {
    let temp = TempDir::new();
    let store = temp.store();
    let node = seed_task(store.as_path());
    assert_ok(&run(store.as_path(), &["vocab", "add", "note"]));
    assert_ok(&run(
        store.as_path(),
        &["node", "set-kind", &node.to_string(), "--kind", "note"],
    ));
    let got = run(store.as_path(), &["node", "get", &node.to_string()]);
    assert_ok(&got);
    let text = stdout_text(&got);
    if !text.contains("\"kind\":\"note\"") || !text.contains("\"value\":null") {
        panic!("label {text}");
    }
}

#[test]
fn claim_transfer_mints_new_id() {
    let temp = TempDir::new();
    let store = temp.store();
    let node = seed_task(store.as_path());
    let claim = json_id(&run(
        store.as_path(),
        &[
            "claim",
            "acquire",
            &node.to_string(),
            "holder",
            "--expires-at",
            "50",
        ],
    ));
    let moved = json_id(&run(
        store.as_path(),
        &[
            "claim",
            "transfer",
            &claim.to_string(),
            "next",
            "--expires-at",
            "80",
        ],
    ));
    if moved == claim {
        panic!("transfer id");
    }
    let history = run(store.as_path(), &["claim", "history", &claim.to_string()]);
    assert_ok(&history);
    let text = stdout_text(&history);
    if !text.contains("\"status\":\"leased\"") || !text.contains("\"status\":\"retired\"") {
        panic!("history {text}");
    }
}

#[test]
fn expired_claim_get_reports_expired() {
    let temp = TempDir::new();
    let store = temp.store();
    let node = seed_task(store.as_path());
    let claim = json_id(&run(
        store.as_path(),
        &[
            "claim",
            "acquire",
            &node.to_string(),
            "holder",
            "--expires-at",
            "20",
        ],
    ));
    let listed = run(store.as_path(), &["--now", "20", "claim", "list"]);
    assert_ok(&listed);
    if stdout_text(&listed).contains(&format!("\"claim\":{claim}")) {
        panic!("expired listed {}", stdout_text(&listed));
    }
    let got = run(
        store.as_path(),
        &["--now", "20", "claim", "get", &claim.to_string()],
    );
    assert_ok(&got);
    if !stdout_text(&got).contains("\"status\":\"expired\"") {
        panic!("expired get {}", stdout_text(&got));
    }
}

#[test]
fn unknown_kind_is_kind_inactive() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(store.as_path());
    let output = run(store.as_path(), &["node", "create", "--kind", "missing"]);
    assert_fail(&output, 5, "kindInactive");
}

#[test]
fn repeated_flag_is_usage() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(store.as_path());
    let output = run(
        store.as_path(),
        &["--format", "json", "--format", "text", "status"],
    );
    assert_fail(&output, 2, "repeatedFlag");
    let equals = run(
        store.as_path(),
        &["--format=json", "--format=text", "status"],
    );
    assert_fail(&equals, 2, "repeatedFlag");
    let last_now = run(store.as_path(), &["--now=1", "--now=10", "clock"]);
    assert_ok(&last_now);
    if !stdout_text(&last_now).contains("\"now\":10") {
        panic!("last now {}", stdout_text(&last_now));
    }
}

#[test]
fn empty_equals_flag_values_are_usage() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(store.as_path());
    assert_fail(&run_raw(&["--dir=", "status"]), 2, "emptyDir");
    assert_fail(
        &run(store.as_path(), &["node", "list", "--kind="]),
        2,
        "emptyKind",
    );
    assert_fail(
        &run(store.as_path(), &["node", "ready", "--depends-on="]),
        2,
        "emptyDependsOn",
    );
}

#[test]
fn enotdir_read_and_init() {
    let temp = TempDir::new();
    let file = temp.path().join("not-a-dir");
    if fs::write(&file, b"x").is_err() {
        panic!("write file");
    }
    assert_fail(&run(&file, &["status"]), 3, "notFound");
    assert_fail(&run(&file, &["vocab", "add", "task"]), 3, "notFound");
    assert_fail(&run(&file, &["init"]), 6, "io");
}
