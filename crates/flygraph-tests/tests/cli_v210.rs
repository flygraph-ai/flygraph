use flygraph_spec::{LogEvent, encode_frame, encode_header_version, log_header};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;

static NEXT_DIR: AtomicU64 = AtomicU64::new(1);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> Self {
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("flygraph-cli-v210-{}-{}", std::process::id(), id));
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

fn run_stdin(dir: &Path, args: &[&str], stdin: &[u8]) -> Output {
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
        && pipe.write_all(stdin).is_err()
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

fn seed(dir: &Path) {
    assert_ok(&run(dir, &["init"]));
    assert_ok(&run(dir, &["vocab", "add", "task"]));
    assert_ok(&run(dir, &["vocab", "add", "title"]));
    assert_ok(&run(dir, &["vocab", "add", "depends"]));
}

#[test]
fn issue_57_key_and_batch_op_avoid_predicted_id_race() {
    let temp = TempDir::new();
    let store = temp.store();
    seed(store.as_path());
    for _ in 0..3 {
        assert_ok(&run(store.as_path(), &["node", "create", "--kind", "task"]));
    }
    let other = json_id(&run(
        store.as_path(),
        &["node", "create", "--key", "other", "--kind", "task"],
    ));
    let raced = run_stdin(
        store.as_path(),
        &["batch"],
        br#"[{"op":"createNode","key":"mine","kind":"task","value":null},{"op":"setNodeKind","nodeKey":"mine","kind":"title","value":"title meant for mine"},{"op":"setNodeKind","nodeOp":0,"kind":"task","value":"again"}]"#,
    );
    assert_ok(&raced);
    let mine = run(store.as_path(), &["node", "get", "--key", "mine"]);
    assert_ok(&mine);
    let mine_text = stdout_text(&mine);
    if !mine_text.contains("title meant for mine") {
        panic!("mine {mine_text}");
    }
    let other_got = run(store.as_path(), &["node", "get", &other.to_string()]);
    assert_ok(&other_got);
    if stdout_text(&other_got).contains("title meant for mine") {
        panic!("retarget {}", stdout_text(&other_got));
    }
    let stale = run_stdin(
        store.as_path(),
        &["batch", "--expect-last-id", "1"],
        br#"[{"op":"createNode","key":"late","kind":"task","value":null}]"#,
    );
    assert_fail(&stale, 4, "expectLastId");
    let stale_err = stderr_text(&stale);
    if !stale_err.contains("\"expectedLastId\":1") || !stale_err.contains("\"lastId\":") {
        panic!("expect last id {stale_err}");
    }
}

#[test]
fn issue_57_batch_ref_parse_errors_are_structured() {
    let temp = TempDir::new();
    let store = temp.store();
    seed(store.as_path());
    let exclusive = run_stdin(
        store.as_path(),
        &["batch"],
        br#"[{"op":"setNodeKind","node":7,"nodeKey":"k2","kind":"title","value":null}]"#,
    );
    assert_fail(&exclusive, 2, "batch");
    let exclusive_err = stderr_text(&exclusive);
    if !exclusive_err.contains("\"opIndex\":0")
        || !exclusive_err.contains("\"reason\":\"exclusiveField\"")
        || !exclusive_err.contains("\"validOps\":")
    {
        panic!("exclusive {exclusive_err}");
    }
    let missing = run_stdin(store.as_path(), &["batch"], br#"[{"op":"retireNode"}]"#);
    assert_fail(&missing, 2, "batch");
    let missing_err = stderr_text(&missing);
    if !missing_err.contains("\"reason\":\"missingField\"") {
        panic!("missing {missing_err}");
    }
    let bad = run_stdin(
        store.as_path(),
        &["batch"],
        br#"[{"op":"createNode","key":"k","kind":"task","value":null},{"op":"setNodeKind","nodeOp":1,"kind":"title","value":null}]"#,
    );
    assert_fail(&bad, 2, "batch");
    let bad_err = stderr_text(&bad);
    if !bad_err.contains("\"opIndex\":1") || !bad_err.contains("\"reason\":\"batchOpRange\"") {
        panic!("range {bad_err}");
    }
}

#[test]
fn issue_58_key_flags_write_and_read() {
    let temp = TempDir::new();
    let store = temp.store();
    seed(store.as_path());
    let mine = json_id(&run(
        store.as_path(),
        &["node", "create", "--key", "mine", "--kind", "task"],
    ));
    let other = json_id(&run(
        store.as_path(),
        &["node", "create", "--key", "other", "--kind", "task"],
    ));
    assert_ok(&run(
        store.as_path(),
        &["node", "set-kind", "--key", "mine", "--kind", "title"],
    ));
    assert_ok(&run(
        store.as_path(),
        &["node", "unset-kind", "--key", "mine", "--kind", "title"],
    ));
    assert_ok(&run(
        store.as_path(),
        &[
            "edge",
            "record",
            "--src-key",
            "mine",
            "--dst-key",
            "other",
            "depends",
        ],
    ));
    assert_ok(&run(
        store.as_path(),
        &[
            "claim",
            "acquire",
            "--node-key",
            "mine",
            "agent-a",
            "--ttl-ms",
            "1000",
        ],
    ));
    let listed = run(
        store.as_path(),
        &["edge", "list", "--src-key", "mine", "--dst-key", "other"],
    );
    assert_ok(&listed);
    if !stdout_text(&listed).contains(&format!("\"src\":{mine}")) {
        panic!("edge list {}", stdout_text(&listed));
    }
    let claims = run(store.as_path(), &["claim", "list", "--node-key", "mine"]);
    assert_ok(&claims);
    if !stdout_text(&claims).contains(&format!("\"node\":{mine}")) {
        panic!("claim list {}", stdout_text(&claims));
    }
    assert_ok(&run(store.as_path(), &["node", "history", "--key", "mine"]));
    assert_ok(&run(store.as_path(), &["node", "retire", "--key", "other"]));
    let retired_history = run(store.as_path(), &["node", "history", "--key", "other"]);
    assert_ok(&retired_history);
    if !stdout_text(&retired_history).contains(&other.to_string()) {
        panic!("retired history {}", stdout_text(&retired_history));
    }
    let missing = run(
        store.as_path(),
        &["node", "set-kind", "--key", "never", "--kind", "title"],
    );
    assert_fail(&missing, 3, "notFound");
    let missing_err = stderr_text(&missing);
    if missing_err.contains("\"id\":0") || !missing_err.contains("\"key\":\"never\"") {
        panic!("missing write {missing_err}");
    }
    let retired = run(
        store.as_path(),
        &["node", "set-kind", "--key", "other", "--kind", "title"],
    );
    assert_fail(&retired, 3, "notFound");
    let retired_err = stderr_text(&retired);
    if !retired_err.contains("\"actualType\":\"retiredNode\"")
        || !retired_err.contains(&format!("\"id\":{other}"))
    {
        panic!("retired write {retired_err}");
    }
    let exclusive = run(
        store.as_path(),
        &[
            "node",
            "set-kind",
            &mine.to_string(),
            "--key",
            "mine",
            "--kind",
            "title",
        ],
    );
    assert_fail(&exclusive, 2, "exclusiveFlag");
    let arity = run(store.as_path(), &["node", "set-kind", "--limit", "1"]);
    assert_fail(&arity, 2, "unexpectedFlag");
    assert_claim_key_flags_are_unexpected(store.as_path());
}

fn assert_claim_key_flags_are_unexpected(store: &Path) {
    let cases = [
        vec![
            "claim", "acquire", "--key", "mine", "agent-a", "--ttl-ms", "1000",
        ],
        vec![
            "claim",
            "acquire",
            "--key=mine",
            "agent-a",
            "--ttl-ms",
            "1000",
        ],
        vec![
            "claim",
            "acquire",
            "--src-key",
            "mine",
            "agent-a",
            "--ttl-ms",
            "1000",
        ],
        vec![
            "claim",
            "acquire",
            "--dst-key",
            "mine",
            "agent-a",
            "--ttl-ms",
            "1000",
        ],
    ];
    for args in cases {
        let output = run(store, &args);
        assert_fail(&output, 2, "unexpectedFlag");
        let err = stderr_text(&output);
        if !err.contains("\"validFlags\":") || err.contains("\"code\":\"node\"") {
            panic!("claim key flag {err}");
        }
    }
}

#[test]
fn concurrent_batch_key_refs_do_not_retarget() {
    let temp = TempDir::new();
    let store = temp.store();
    seed(store.as_path());
    let store_path = store.clone();
    let mut joins = Vec::new();
    for index in 0..4 {
        let dir = store_path.clone();
        joins.push(thread::spawn(move || {
            let key = format!("w{index}");
            let body = format!(
                "[{{\"op\":\"createNode\",\"key\":\"{key}\",\"kind\":\"task\",\"value\":null}},{{\"op\":\"setNodeKind\",\"nodeKey\":\"{key}\",\"kind\":\"title\",\"value\":\"{key}\"}},{{\"op\":\"setNodeKind\",\"nodeOp\":0,\"kind\":\"task\",\"value\":\"{key}\"}}]"
            );
            let output = run_stdin(
                dir.as_path(),
                &["--wait", "5000", "batch"],
                body.as_bytes(),
            );
            (key, output)
        }));
    }
    for join in joins {
        let (key, output) = match join.join() {
            Ok(pair) => pair,
            Err(_) => panic!("join"),
        };
        assert_ok(&output);
        let got = run(store.as_path(), &["node", "get", "--key", &key]);
        assert_ok(&got);
        let text = stdout_text(&got);
        assert_exact_worker_values(&text, &key);
        for other in 0..4 {
            let foreign = format!("w{other}");
            if foreign != key && text.contains(&format!("\"value\":\"{foreign}\"")) {
                panic!("foreign {foreign} on {key} {text}");
            }
        }
    }
    assert_listed_worker_values(store.as_path());
    let last = status_last_id(store.as_path());
    let stale = run_stdin(
        store.as_path(),
        &["batch", "--expect-last-id", "1"],
        br#"[{"op":"createNode","key":"late","kind":"task","value":null}]"#,
    );
    assert_fail(&stale, 4, "expectLastId");
    let matched = run_stdin(
        store.as_path(),
        &["batch", "--expect-last-id", &last.to_string()],
        br#"[{"op":"createNode","key":"shared","kind":"task","value":null}]"#,
    );
    assert_ok(&matched);
    assert_retire_contention(store.as_path());
}

fn assert_exact_worker_values(text: &str, key: &str) {
    let needle = format!("\"value\":\"{key}\"");
    if text.matches(&needle).count() != 2 {
        panic!("values {key} {text}");
    }
    if !text.contains("\"kind\":\"task\"") || !text.contains("\"kind\":\"title\"") {
        panic!("kinds {key} {text}");
    }
}

fn assert_listed_worker_values(dir: &Path) {
    let listed = run(dir, &["node", "list"]);
    assert_ok(&listed);
    let text = stdout_text(&listed);
    for index in 0..4 {
        let key = format!("w{index}");
        if text.matches(&format!("\"value\":\"{key}\"")).count() != 2 {
            panic!("list values {key} {text}");
        }
    }
}

fn status_last_id(dir: &Path) -> u64 {
    let status = run(dir, &["status"]);
    assert_ok(&status);
    let text = stdout_text(&status);
    let key = "\"lastId\":";
    let start = match text.find(key) {
        Some(index) => index + key.len(),
        None => panic!("lastId {text}"),
    };
    let rest = &text[start..];
    let end = rest
        .find(|ch: char| !ch.is_ascii_digit())
        .unwrap_or(rest.len());
    match rest[..end].parse::<u64>() {
        Ok(id) => id,
        Err(_) => panic!("lastId parse {text}"),
    }
}

fn assert_retire_contention(dir: &Path) {
    let store_path = dir.to_path_buf();
    let mut joins = Vec::new();
    for _ in 0..2 {
        let path = store_path.clone();
        joins.push(thread::spawn(move || {
            run(
                path.as_path(),
                &["--wait", "5000", "node", "retire", "--key", "shared"],
            )
        }));
    }
    let mut wins = 0;
    let mut losses = 0;
    for join in joins {
        let output = match join.join() {
            Ok(output) => output,
            Err(_) => panic!("retire join"),
        };
        if exit_code(&output) == 0 {
            wins += 1;
        } else if retire_loser(&output) {
            losses += 1;
        } else {
            panic!(
                "retire loser {} {}",
                exit_code(&output),
                stderr_text(&output)
            );
        }
    }
    if wins != 1 || losses != 1 {
        panic!("retire contention wins={wins} losses={losses}");
    }
    let retired = run(dir, &["node", "get", "--key", "shared"]);
    assert_fail(&retired, 3, "notFound");
}

fn retire_loser(output: &Output) -> bool {
    let err = stderr_text(output);
    let code = exit_code(output);
    (code == 4 && err.contains("\"code\":\"nodeRetired\""))
        || (code == 3 && err.contains("\"code\":\"notFound\""))
}

#[test]
fn batch_parse_error_op_index_notes() {
    let temp = TempDir::new();
    let store = temp.store();
    seed(store.as_path());
    let bare = run_stdin(store.as_path(), &["batch"], b"not json\n");
    assert_fail(&bare, 2, "batch");
    let bare_err = stderr_text(&bare);
    if !bare_err.contains("\"opIndex\":0") {
        panic!("bare ndjson {bare_err}");
    }
    let truncated = run_stdin(store.as_path(), &["batch"], b"[{\"op\":\"addKind\"");
    assert_fail(&truncated, 2, "batch");
    let truncated_err = stderr_text(&truncated);
    if truncated_err.contains("\"opIndex\":") {
        panic!("truncated array {truncated_err}");
    }
}

fn write_v1_genesis(dir: &Path) {
    if fs::create_dir_all(dir).is_err() {
        panic!("dir");
    }
    let event = LogEvent {
        seq: 1,
        timestamp: 1000,
        payload: vec![0x10],
    };
    let mut bytes = encode_header_version(1, log_header()).to_vec();
    match encode_frame(std::slice::from_ref(&event)) {
        Ok(frame) => bytes.extend(frame),
        Err(_) => panic!("frame"),
    }
    if fs::write(dir.join("log"), bytes).is_err() {
        panic!("write log");
    }
    if fs::write(dir.join("lock"), []).is_err() {
        panic!("write lock");
    }
}

fn ops_array(export_json: &str) -> String {
    let key = "\"ops\":";
    let start = match export_json.find(key) {
        Some(index) => index + key.len(),
        None => panic!("ops {export_json}"),
    };
    export_json[start..]
        .trim()
        .trim_end_matches('}')
        .trim()
        .to_string()
}

#[test]
fn genesis_only_v1_export_replays_empty_ops() {
    let temp = TempDir::new();
    let source = temp.store();
    write_v1_genesis(source.as_path());
    let exported = run(source.as_path(), &["export-v1"]);
    assert_ok(&exported);
    let export_json = stdout_text(&exported);
    if !export_json.contains("\"ops\":[]") {
        panic!("ops {export_json}");
    }
    let ops = ops_array(&export_json);
    if ops != "[]" {
        panic!("ops array {ops}");
    }
    let target = temp.path.join("target");
    assert_ok(&run(target.as_path(), &["init"]));
    let before = stdout_text(&run(target.as_path(), &["status"]));
    if !before.contains("\"lastId\":1") {
        panic!("genesis target {before}");
    }
    let follow = run_stdin(
        target.as_path(),
        &["batch", "--replay"],
        br#"[{"time":1000,"op":"addKind","kind":"task"}]"#,
    );
    assert_ok(&follow);
    let status = stdout_text(&run(target.as_path(), &["status"]));
    if !status.contains("\"lastId\":2") {
        panic!("genesis replay {status}");
    }
}
