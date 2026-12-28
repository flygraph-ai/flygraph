use flygraph_spec::encode_header_version;
use flygraph_store::log_path;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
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
            std::env::temp_dir().join(format!("flygraph-cli-v200-{}-{}", std::process::id(), id));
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

fn run_stdin(dir: &Path, args: &[&str], stdin: &str) -> Output {
    let mut command = Command::new(flygraph_bin());
    command.arg("--dir").arg(dir);
    command.args(args);
    command.env("FLYGRAPH_NOW", "10");
    command.stdin(Stdio::piped());
    command.stdout(Stdio::piped());
    command.stderr(Stdio::piped());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(_) => panic!("spawn"),
    };
    if let Some(mut pipe) = child.stdin.take()
        && pipe.write_all(stdin.as_bytes()).is_err()
    {
        panic!("stdin");
    }
    match child.wait_with_output() {
        Ok(output) => output,
        Err(_) => panic!("wait"),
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

fn init_store(dir: &Path) {
    assert_ok(&run(dir, &["init"]));
}

fn seed_kinds(dir: &Path) {
    init_store(dir);
    assert_ok(&run(dir, &["vocab", "add", "task"]));
    assert_ok(&run(dir, &["vocab", "add", "done"]));
    assert_ok(&run(dir, &["vocab", "add", "depends"]));
}

#[test]
fn multi_kind_create_set_unset_and_zero_kinds() {
    let temp = TempDir::new();
    let store = temp.store();
    seed_kinds(store.as_path());
    let node = json_id(&run(
        store.as_path(),
        &[
            "node",
            "create",
            "--key",
            "q1",
            "--kind",
            "task=write",
            "--kind",
            "done",
        ],
    ));
    let got = run(store.as_path(), &["node", "get", &node.to_string()]);
    assert_ok(&got);
    let text = stdout_text(&got);
    if !text.contains("\"key\":\"q1\"")
        || !text.contains("\"kind\":\"task\"")
        || !text.contains("\"value\":\"write\"")
        || !text.contains("\"kind\":\"done\"")
    {
        panic!("get {text}");
    }
    let by_key = run(store.as_path(), &["node", "get", "--key", "q1"]);
    assert_ok(&by_key);
    if !stdout_text(&by_key).contains(&format!("\"node\":{node}")) {
        panic!("key {}", stdout_text(&by_key));
    }
    assert_ok(&run(
        store.as_path(),
        &["node", "unset-kind", &node.to_string(), "--kind", "task"],
    ));
    assert_ok(&run(
        store.as_path(),
        &["node", "unset-kind", &node.to_string(), "--kind", "done"],
    ));
    let empty = run(store.as_path(), &["node", "get", &node.to_string()]);
    assert_ok(&empty);
    if !stdout_text(&empty).contains("\"kinds\":[]") {
        panic!("zero kinds {}", stdout_text(&empty));
    }
}

#[test]
fn list_filters_value_key_and_all_of() {
    let temp = TempDir::new();
    let store = temp.store();
    seed_kinds(store.as_path());
    let first = json_id(&run(
        store.as_path(),
        &[
            "node", "create", "--key", "a", "--kind", "task", "--value", "one",
        ],
    ));
    let second = json_id(&run(
        store.as_path(),
        &[
            "node", "create", "--kind", "task", "--kind", "done", "--value", "two",
        ],
    ));
    let listed = run(
        store.as_path(),
        &["node", "list", "--value", "one", "--value-kind", "task"],
    );
    assert_ok(&listed);
    if !stdout_text(&listed).contains(&format!("\"node\":{first}"))
        || stdout_text(&listed).contains(&format!("\"node\":{second}"))
    {
        panic!("value {}", stdout_text(&listed));
    }
    let all = run(
        store.as_path(),
        &["node", "list", "--all-of", "task", "--all-of", "done"],
    );
    assert_ok(&all);
    if stdout_text(&all).contains(&format!("\"node\":{first}"))
        || !stdout_text(&all).contains(&format!("\"node\":{second}"))
    {
        panic!("all-of {}", stdout_text(&all));
    }
    let keyed = run(store.as_path(), &["node", "list", "--key", "a"]);
    assert_ok(&keyed);
    if !stdout_text(&keyed).contains(&format!("\"node\":{first}")) {
        panic!("list key {}", stdout_text(&keyed));
    }
}

#[test]
fn ready_done_kind_and_all_of() {
    let temp = TempDir::new();
    let store = temp.store();
    seed_kinds(store.as_path());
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
    let blocked = run(
        store.as_path(),
        &["node", "ready", "--depends-on", "depends"],
    );
    assert_ok(&blocked);
    if stdout_text(&blocked).contains(&format!("\"node\":{src}")) {
        panic!("blocked {}", stdout_text(&blocked));
    }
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
            "--all-of",
            "task",
        ],
    );
    assert_ok(&ready);
    if !stdout_text(&ready).contains(&format!("\"node\":{src}")) {
        panic!("done-kind {}", stdout_text(&ready));
    }
    if stdout_text(&ready).contains(&format!("\"node\":{dst}")) {
        panic!("done node {}", stdout_text(&ready));
    }
}

#[test]
fn edge_and_claim_lookup_filters() {
    let temp = TempDir::new();
    let store = temp.store();
    seed_kinds(store.as_path());
    let src = json_id(&run(store.as_path(), &["node", "create", "--kind", "task"]));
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
    let edges = run(
        store.as_path(),
        &[
            "edge",
            "list",
            "--src",
            &src.to_string(),
            "--dst",
            &dst.to_string(),
        ],
    );
    assert_ok(&edges);
    if !stdout_text(&edges).contains(&format!("\"edge\":{edge}")) {
        panic!("edge filter {}", stdout_text(&edges));
    }
    let claim = json_id(&run(
        store.as_path(),
        &[
            "claim",
            "acquire",
            &src.to_string(),
            "holder",
            "--expires-at",
            "50",
        ],
    ));
    let claims = run(
        store.as_path(),
        &["claim", "list", "--node", &src.to_string()],
    );
    assert_ok(&claims);
    if !stdout_text(&claims).contains(&format!("\"claim\":{claim}")) {
        panic!("claim filter {}", stdout_text(&claims));
    }
    let unknown = run(store.as_path(), &["claim", "list", "--kind", "missing"]);
    assert_ok(&unknown);
    if !stdout_text(&unknown).contains("\"unknownKinds\":[\"missing\"]") {
        panic!("claim unknown {}", stdout_text(&unknown));
    }
}

#[test]
fn event_export_value_file_and_batch() {
    let temp = TempDir::new();
    let store = temp.store();
    seed_kinds(store.as_path());
    let value_path = temp.path.join("value.txt");
    if fs::write(&value_path, "from-file\nline").is_err() {
        panic!("value file");
    }
    let node = json_id(&run(
        store.as_path(),
        &[
            "node",
            "create",
            "--kind",
            "task",
            "--value-file",
            value_path.to_str().unwrap_or("value.txt"),
        ],
    ));
    let got = run(store.as_path(), &["node", "get", &node.to_string()]);
    assert_ok(&got);
    if !stdout_text(&got).contains("from-file\\nline") {
        panic!("value-file {}", stdout_text(&got));
    }
    let stdin_node = json_id(&run_stdin(
        store.as_path(),
        &["node", "create", "--kind", "task", "--value-file", "-"],
        "from-stdin",
    ));
    let stdin_got = run(store.as_path(), &["node", "get", &stdin_node.to_string()]);
    assert_ok(&stdin_got);
    if !stdout_text(&stdin_got).contains("from-stdin") {
        panic!("stdin {}", stdout_text(&stdin_got));
    }
    let events = run(
        store.as_path(),
        &["event", "list", "--after", "1", "--limit", "2"],
    );
    assert_ok(&events);
    let event_text = stdout_text(&events);
    if !event_text.contains("\"op\":\"addKind\"") || !event_text.contains("\"payload\":") {
        panic!("events {event_text}");
    }
    let batch = run_stdin(
        store.as_path(),
        &["batch"],
        "[{\"op\":\"addKind\",\"kind\":\"note\"},{\"op\":\"createNode\",\"kind\":\"note\",\"value\":\"n\"}]",
    );
    assert_ok(&batch);
    if !stdout_text(&batch).contains("\"ids\":") {
        panic!("batch {}", stdout_text(&batch));
    }
}

#[test]
fn surplus_arg_valid_flags_and_v2_rejects() {
    let temp = TempDir::new();
    let store = temp.store();
    seed_kinds(store.as_path());
    let extra = run(
        store.as_path(),
        &["node", "create", "--kind", "task", "extra"],
    );
    assert_fail(&extra, 2, "unexpectedArg");
    let unexpected = run(
        store.as_path(),
        &["node", "list", "--depends-on", "depends"],
    );
    assert_fail(&unexpected, 2, "unexpectedFlag");
    if !stderr_text(&unexpected).contains("\"validFlags\":") {
        panic!("validFlags {}", stderr_text(&unexpected));
    }
    assert_fail(&run(store.as_path(), &["vocab", "add", ""]), 5, "emptyKind");
    assert_fail(
        &run(
            store.as_path(),
            &["node", "create", "--kind", "task", "--key", ""],
        ),
        5,
        "emptyKey",
    );
    let node = json_id(&run(
        store.as_path(),
        &["node", "create", "--kind", "task", "--key", "keep"],
    ));
    assert_ok(&run(
        store.as_path(),
        &["node", "retire", &node.to_string()],
    ));
    assert_fail(
        &run(
            store.as_path(),
            &["node", "create", "--kind", "task", "--key", "keep"],
        ),
        5,
        "keyWasRetired",
    );
    let live = json_id(&run(
        store.as_path(),
        &["node", "create", "--kind", "task", "--key", "live"],
    ));
    let _ = live;
    assert_fail(
        &run(
            store.as_path(),
            &["node", "create", "--kind", "task", "--key", "live"],
        ),
        4,
        "keyExists",
    );
    assert_fail(
        &run(
            store.as_path(),
            &["node", "unset-kind", &live.to_string(), "--kind", "done"],
        ),
        5,
        "nodeKindNotPresent",
    );
    let dst = json_id(&run(store.as_path(), &["node", "create", "--kind", "task"]));
    assert_ok(&run(
        store.as_path(),
        &[
            "edge",
            "record",
            &live.to_string(),
            &dst.to_string(),
            "depends",
        ],
    ));
    assert_fail(
        &run(
            store.as_path(),
            &[
                "edge",
                "record",
                &live.to_string(),
                &dst.to_string(),
                "depends",
            ],
        ),
        4,
        "edgeExists",
    );
}

#[test]
fn wait_flag_and_legacy_hints() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(store.as_path());
    assert_ok(&run(store.as_path(), &["--wait", "0", "status"]));
    assert_ok(&run(
        store.as_path(),
        &["--wait", "10", "vocab", "add", "task"],
    ));
    let legacy = temp.path.join("legacy");
    if fs::create_dir_all(&legacy).is_err() {
        panic!("legacy dir");
    }
    if fs::write(legacy.join("flygraph.db"), b"sqlite").is_err() {
        panic!("legacy db");
    }
    let status = run(&legacy, &["status"]);
    assert_fail(&status, 2, "legacyStore");
    if !stderr_text(&status).contains("legacy flygraph.db") {
        panic!("legacy hint {}", stderr_text(&status));
    }
    let init = run(&legacy, &["init"]);
    assert_fail(&init, 2, "legacyStore");
    if legacy.join("log").exists() {
        panic!("init wrote log");
    }
    if !legacy.join("flygraph.db").is_file() {
        panic!("legacy db removed");
    }
}

#[test]
fn v1_header_includes_hint() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(store.as_path());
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
    if !stderr_text(&status).contains("format version 1") {
        panic!("v1 hint {}", stderr_text(&status));
    }
}

#[test]
fn entity_and_unknown_kinds_commands() {
    let temp = TempDir::new();
    let store = temp.store();
    seed_kinds(store.as_path());
    let node = json_id(&run(store.as_path(), &["node", "create", "--kind", "task"]));
    let entity = run(store.as_path(), &["entity", &node.to_string()]);
    assert_ok(&entity);
    if !stdout_text(&entity).contains("\"type\":\"node\"") {
        panic!("entity {}", stdout_text(&entity));
    }
    let unknown = run(
        store.as_path(),
        &["unknown-kinds", "--kind", "missing", "--kind", "task"],
    );
    assert_ok(&unknown);
    if !stdout_text(&unknown).contains("missing") || stdout_text(&unknown).contains("\"task\"") {
        panic!("unknown {}", stdout_text(&unknown));
    }
}

#[test]
fn help_documents_value_equals_and_ready_rule() {
    let ready = run(
        Path::new("."),
        &["--format", "text", "help", "node", "ready"],
    );
    assert_eq!(exit_code(&ready), 0);
    let ready_text = stdout_text(&ready);
    if !ready_text.contains("--done-kind")
        || !ready_text.contains("empty --depends-on uses every active edge kind")
    {
        panic!("ready help {ready_text}");
    }
    let help = run(Path::new("."), &["--format", "text", "--help"]);
    assert_eq!(exit_code(&help), 0);
    let text = stdout_text(&help);
    if !text.contains("--value=--TEXT") || !text.contains("https://github.com/flygraph-ai/skills") {
        panic!("help {text}");
    }
}

#[test]
fn review_blockers_and_flag_nits() {
    let temp = TempDir::new();
    let store = temp.store();
    seed_kinds(store.as_path());
    let node = json_id(&run(
        store.as_path(),
        &["node", "create", "--kind", "task", "--value", "one"],
    ));
    let value_path = temp.path.join("filter.txt");
    if fs::write(&value_path, "one").is_err() {
        panic!("filter file");
    }
    let value_file = run(
        store.as_path(),
        &[
            "node",
            "list",
            "--value-file",
            value_path.to_str().unwrap_or("filter.txt"),
        ],
    );
    assert_fail(&value_file, 2, "unexpectedFlag");
    if !stderr_text(&value_file).contains("\"validFlags\":") {
        panic!("value-file flags {}", stderr_text(&value_file));
    }
    let missing_value = run(store.as_path(), &["node", "list", "--value-kind", "task"]);
    assert_fail(&missing_value, 2, "missingFlag");
    let ready_unknown = run(store.as_path(), &["node", "ready", "--nope"]);
    assert_fail(&ready_unknown, 2, "unknownFlag");
    let ready_flags = stderr_text(&ready_unknown);
    if ready_flags.contains("--value-kind") || ready_flags.contains("\"--value\"") {
        panic!("ready flags {ready_flags}");
    }
    assert_ok(&run(
        store.as_path(),
        &["node", "set-kind", &node.to_string(), "--kind", "done=yes"],
    ));
    let got = run(store.as_path(), &["node", "get", &node.to_string()]);
    assert_ok(&got);
    if !stdout_text(&got).contains("\"value\":\"yes\"") {
        panic!("set-kind value {}", stdout_text(&got));
    }
    let bad_utf = temp.path.join("bad.bin");
    if fs::write(&bad_utf, [0xff, 0xfe, 0xfd]).is_err() {
        panic!("bad utf");
    }
    assert_fail(
        &run(
            store.as_path(),
            &[
                "node",
                "create",
                "--kind",
                "task",
                "--value-file",
                bad_utf.to_str().unwrap_or("bad.bin"),
            ],
        ),
        2,
        "invalidUtf8",
    );
}

#[test]
fn batch_surrogate_pairs_and_unknown_fields() {
    let temp = TempDir::new();
    let store = temp.store();
    seed_kinds(store.as_path());
    assert_ok(&run(store.as_path(), &["vocab", "add", "doc"]));
    let array = run_stdin(
        store.as_path(),
        &["batch"],
        "[{\"op\":\"createNode\",\"kind\":\"doc\",\"key\":\"\\ud83d\\ude00\",\"value\":\"\\uD83D\\uDE00\"}]",
    );
    assert_ok(&array);
    let listed = run(store.as_path(), &["node", "list", "--key", "😀"]);
    assert_ok(&listed);
    if !stdout_text(&listed).contains("😀") {
        panic!("array surrogate {}", stdout_text(&listed));
    }
    let lines = run_stdin(
        store.as_path(),
        &["batch"],
        "{\"op\":\"createNode\",\"kind\":\"doc\",\"value\":\"\\ud83d\\ude00\"}\n",
    );
    assert_ok(&lines);
    let got = run(
        store.as_path(),
        &["node", "list", "--value", "😀", "--value-kind", "doc"],
    );
    assert_ok(&got);
    if stdout_text(&got).matches("\"node\":").count() < 2 {
        panic!("lines surrogate {}", stdout_text(&got));
    }
    assert_fail(
        &run_stdin(
            store.as_path(),
            &["batch"],
            "[{\"op\":\"createNode\",\"kind\":\"doc\",\"value\":\"\\ud83d\"}]",
        ),
        2,
        "batch",
    );
    assert_fail(
        &run_stdin(
            store.as_path(),
            &["batch"],
            "[{\"op\":\"createNode\",\"kind\":\"doc\",\"value\":\"\\ude00\"}]",
        ),
        2,
        "batch",
    );
    assert_fail(
        &run_stdin(
            store.as_path(),
            &["batch"],
            "[{\"op\":\"addKind\",\"kind\":\"zz\",\"bogus\":1}]",
        ),
        2,
        "batch",
    );
    assert_fail(
        &run_stdin(
            store.as_path(),
            &["batch"],
            "[{\"op\":\"createNode\",\"kind\":\"doc\",\"value\":1}]",
        ),
        2,
        "batch",
    );
    assert_ok(&run_stdin(
        store.as_path(),
        &["batch"],
        "[{\"op\":\"createNode\",\"kind\":\"doc\",\"key\":null,\"value\":null}]",
    ));
    let events = run(
        store.as_path(),
        &["event", "list", "--after", "1", "--limit", "1"],
    );
    assert_ok(&events);
    let event_text = stdout_text(&events);
    let start = match event_text.find("{\"id\":") {
        Some(index) => index,
        None => panic!("event object {event_text}"),
    };
    let end = match event_text[start..].find('}') {
        Some(index) => start + index + 1,
        None => panic!("event end {event_text}"),
    };
    let imported = run_stdin(store.as_path(), &["batch"], &event_text[start..end]);
    assert_fail(&imported, 5, "kindExists");
}
