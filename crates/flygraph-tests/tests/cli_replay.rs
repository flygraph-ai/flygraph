use flygraph_spec::{LogEvent, encode_frame, encode_header_version, log_header};
use std::fs;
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
            std::env::temp_dir().join(format!("flygraph-cli-replay-{}-{}", std::process::id(), id));
        let _ = fs::remove_dir_all(&path);
        if fs::create_dir_all(&path).is_err() {
            panic!("temp dir");
        }
        Self { path }
    }

    fn store(&self) -> PathBuf {
        self.path.join("store")
    }

    fn other(&self) -> PathBuf {
        self.path.join("other")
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

fn run(dir: &Path, now: &str, args: &[&str]) -> Output {
    let mut command = Command::new(flygraph_bin());
    command.arg("--dir").arg(dir);
    command.arg("--now").arg(now);
    command.args(args);
    match command.output() {
        Ok(output) => output,
        Err(_) => panic!("spawn"),
    }
}

fn run_stdin(dir: &Path, now: &str, args: &[&str], stdin: &[u8]) -> Output {
    let mut command = Command::new(flygraph_bin());
    command.arg("--dir").arg(dir);
    command.arg("--now").arg(now);
    command.args(args);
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

fn seed_issue_60(dir: &Path) {
    assert_ok(&run(dir, "1000", &["init"]));
    assert_ok(&run(dir, "1000", &["vocab", "add", "task"]));
    assert_ok(&run(
        dir,
        "1000",
        &["node", "create", "--key", "t1", "--kind", "task"],
    ));
    assert_ok(&run(
        dir,
        "1000",
        &["claim", "acquire", "3", "agent-a", "--expires-at", "5000"],
    ));
    assert_ok(&run(dir, "2000", &["claim", "retire", "4"]));
}

fn events_tail_array(list_json: &str) -> String {
    let key = "\"events\":";
    let start = match list_json.find(key) {
        Some(index) => index + key.len(),
        None => panic!("events {list_json}"),
    };
    let rest = list_json[start..].trim();
    skip_first_array_item(rest)
}

fn skip_first_array_item(array: &str) -> String {
    let bytes = array.as_bytes();
    if bytes.first().copied() != Some(b'[') {
        panic!("array {array}");
    }
    let end = skip_json_value(bytes, 0);
    let body = &array[..end];
    let inner = match body.strip_prefix('[') {
        Some(text) => text,
        None => panic!("array {array}"),
    };
    let inner = match inner.strip_suffix(']') {
        Some(text) => text,
        None => panic!("array {array}"),
    };
    let bytes = inner.as_bytes();
    let mut index = skip_ws(bytes, 0);
    if index >= bytes.len() {
        return String::from("[]");
    }
    index = skip_json_value(bytes, index);
    index = skip_ws(bytes, index);
    if bytes.get(index).copied() == Some(b',') {
        index += 1;
    }
    let rest = inner[index..].trim();
    if rest.is_empty() {
        String::from("[]")
    } else {
        format!("[{rest}]")
    }
}

fn skip_ws(bytes: &[u8], mut index: usize) -> usize {
    while matches!(bytes.get(index), Some(b' ' | b'\n' | b'\r' | b'\t')) {
        index += 1;
    }
    index
}

fn skip_json_value(bytes: &[u8], index: usize) -> usize {
    match bytes.get(index).copied() {
        Some(b'{') => skip_json_nest(bytes, index, b'{', b'}'),
        Some(b'[') => skip_json_nest(bytes, index, b'[', b']'),
        Some(b'"') => skip_json_string(bytes, index),
        Some(_) => skip_json_atom(bytes, index),
        None => panic!("json value"),
    }
}

fn skip_json_nest(bytes: &[u8], mut index: usize, open: u8, close: u8) -> usize {
    let mut depth = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'"' => index = skip_json_string(bytes, index),
            byte if byte == open => {
                depth += 1;
                index += 1;
            }
            byte if byte == close => {
                depth -= 1;
                index += 1;
                if depth == 0 {
                    return index;
                }
            }
            _ => index += 1,
        }
    }
    panic!("json nest");
}

fn skip_json_string(bytes: &[u8], mut index: usize) -> usize {
    index += 1;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' => index += 2,
            b'"' => return index + 1,
            _ => index += 1,
        }
    }
    panic!("json string");
}

fn skip_json_atom(bytes: &[u8], mut index: usize) -> usize {
    while index < bytes.len() {
        match bytes[index] {
            b',' | b']' | b'}' | b' ' | b'\n' | b'\r' | b'\t' => return index,
            _ => index += 1,
        }
    }
    index
}

fn ndjson_from_array(array: &str) -> String {
    let trimmed = array.trim();
    let inner = trimmed
        .strip_prefix('[')
        .and_then(|text| text.strip_suffix(']'))
        .unwrap_or(trimmed);
    let mut lines = Vec::new();
    let bytes = inner.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        index = skip_ws(bytes, index);
        if index >= bytes.len() {
            break;
        }
        let start = index;
        let next = skip_json_value(bytes, index);
        if next <= start {
            panic!("ndjson");
        }
        index = next;
        lines.push(inner[start..index].to_string());
        index = skip_ws(bytes, index);
        if bytes.get(index).copied() == Some(b',') {
            index += 1;
        }
    }
    lines.join("\n")
}

fn field_i64(json: &str, key: &str) -> i64 {
    let needle = format!("\"{key}\":");
    let start = match json.find(&needle) {
        Some(index) => index + needle.len(),
        None => panic!("field {key} {json}"),
    };
    let rest = json[start..].trim();
    let end = rest
        .find(|ch: char| ch != '-' && !ch.is_ascii_digit())
        .unwrap_or(rest.len());
    match rest[..end].parse::<i64>() {
        Ok(value) => value,
        Err(_) => panic!("parse {key} {json}"),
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
fn issue_60_event_list_batch_replay_round_trip() {
    let temp = TempDir::new();
    let source = temp.store();
    seed_issue_60(source.as_path());
    let listed = run(source.as_path(), "2000", &["event", "list"]);
    assert_ok(&listed);
    let tail = events_tail_array(&stdout_text(&listed));
    let target = temp.other();
    assert_ok(&run(target.as_path(), "1000", &["init"]));
    let replayed = run_stdin(
        target.as_path(),
        "9000",
        &["batch", "--replay"],
        tail.as_bytes(),
    );
    assert_ok(&replayed);
    let source_list = stdout_text(&run(source.as_path(), "2000", &["event", "list"]));
    let target_list = stdout_text(&run(target.as_path(), "2000", &["event", "list"]));
    if source_list != target_list {
        panic!("round trip {source_list} {target_list}");
    }
    let source_nodes = stdout_text(&run(source.as_path(), "2000", &["node", "list"]));
    let target_nodes = stdout_text(&run(target.as_path(), "2000", &["node", "list"]));
    if source_nodes != target_nodes {
        panic!("nodes {source_nodes} {target_nodes}");
    }
}

#[test]
fn issue_60_ndjson_event_list_replay() {
    let temp = TempDir::new();
    let source = temp.store();
    seed_issue_60(source.as_path());
    let listed = run(source.as_path(), "2000", &["event", "list"]);
    assert_ok(&listed);
    let ndjson = ndjson_from_array(&events_tail_array(&stdout_text(&listed)));
    let target = temp.other();
    assert_ok(&run(target.as_path(), "1000", &["init"]));
    assert_ok(&run_stdin(
        target.as_path(),
        "9000",
        &["batch", "--replay"],
        ndjson.as_bytes(),
    ));
    let source_list = stdout_text(&run(source.as_path(), "2000", &["event", "list"]));
    let target_list = stdout_text(&run(target.as_path(), "2000", &["event", "list"]));
    if source_list != target_list {
        panic!("ndjson {source_list} {target_list}");
    }
}

#[test]
fn issue_60_wall_clock_genesis_rejects_replay() {
    let temp = TempDir::new();
    let source = temp.store();
    seed_issue_60(source.as_path());
    let listed = run(source.as_path(), "2000", &["event", "list"]);
    let tail = events_tail_array(&stdout_text(&listed));
    let target = temp.other();
    assert_ok(&run(target.as_path(), "9000", &["init"]));
    let failed = run_stdin(
        target.as_path(),
        "9000",
        &["batch", "--replay"],
        tail.as_bytes(),
    );
    assert_fail(&failed, 5, "clockRewind");
    let err = stderr_text(&failed);
    if !err.contains("\"opIndex\":0") {
        panic!("opIndex {err}");
    }
    let status = stdout_text(&run(target.as_path(), "9000", &["status"]));
    if !status.contains("\"lastId\":1") {
        panic!("changed {status}");
    }
}

#[test]
fn issue_60_non_monotonic_time_rolls_back() {
    let temp = TempDir::new();
    let store = temp.store();
    assert_ok(&run(store.as_path(), "1000", &["init"]));
    let failed = run_stdin(
        store.as_path(),
        "1000",
        &["batch", "--replay"],
        br#"[{"op":"addKind","kind":"task","time":1000},{"op":"addKind","kind":"note","time":999}]"#,
    );
    assert_fail(&failed, 5, "clockRewind");
    let err = stderr_text(&failed);
    if !err.contains("\"opIndex\":1") {
        panic!("opIndex {err}");
    }
    let status = stdout_text(&run(store.as_path(), "1000", &["status"]));
    if !status.contains("\"lastId\":1") {
        panic!("changed {status}");
    }
}

#[test]
fn issue_60_replay_requires_time_and_keeps_refs() {
    let temp = TempDir::new();
    let store = temp.store();
    assert_ok(&run(store.as_path(), "1000", &["init"]));
    let missing = run_stdin(
        store.as_path(),
        "1000",
        &["batch", "--replay"],
        br#"[{"op":"addKind","kind":"task"}]"#,
    );
    assert_fail(&missing, 2, "batch");
    let missing_err = stderr_text(&missing);
    if !missing_err.contains("\"field\":\"time\"") || !missing_err.contains("\"opIndex\":0") {
        panic!("missing time {missing_err}");
    }
    let replayed = run_stdin(
        store.as_path(),
        "1000",
        &["batch", "--replay", "--expect-last-id", "1"],
        br#"[{"op":"addKind","kind":"task","time":1000},{"op":"createNode","key":"t1","kind":"task","value":null,"time":1000},{"op":"setNodeKind","nodeKey":"t1","kind":"task","value":"v","time":1000}]"#,
    );
    assert_ok(&replayed);
    let node = stdout_text(&run(
        store.as_path(),
        "1000",
        &["node", "get", "--key", "t1"],
    ));
    if !node.contains("\"value\":\"v\"") {
        panic!("node {node}");
    }
}

fn v1_string(text: &str) -> Vec<u8> {
    let mut out = (text.len() as u32).to_le_bytes().to_vec();
    out.extend_from_slice(text.as_bytes());
    out
}

fn v1_opt(value: Option<&str>) -> Vec<u8> {
    match value {
        None => vec![0],
        Some(text) => {
            let mut out = vec![1];
            out.extend(v1_string(text));
            out
        }
    }
}

fn v1_event(seq: u64, time: i64, payload: Vec<u8>) -> LogEvent {
    LogEvent {
        seq,
        timestamp: time,
        payload,
    }
}

fn write_v1_log(dir: &Path, events: &[LogEvent]) {
    if fs::create_dir_all(dir).is_err() {
        panic!("dir");
    }
    let mut bytes = encode_header_version(1, log_header()).to_vec();
    for event in events {
        match encode_frame(std::slice::from_ref(event)) {
            Ok(frame) => bytes.extend(frame),
            Err(_) => panic!("frame"),
        }
    }
    if fs::write(dir.join("log"), bytes).is_err() {
        panic!("write log");
    }
    if fs::write(dir.join("lock"), []).is_err() {
        panic!("write lock");
    }
}

fn issue_61_events() -> Vec<LogEvent> {
    let mut events = vec![v1_event(1, 1000, vec![0x10])];
    let mut add_task = vec![0x11];
    add_task.extend(v1_string("task"));
    events.push(v1_event(2, 1000, add_task));
    let mut add_done = vec![0x11];
    add_done.extend(v1_string("done"));
    events.push(v1_event(3, 1000, add_done));
    let mut add_dep = vec![0x11];
    add_dep.extend(v1_string("depends"));
    events.push(v1_event(4, 1000, add_dep));
    let mut create = vec![0x13];
    create.extend(v1_string("task"));
    create.extend(v1_opt(Some("one")));
    events.push(v1_event(5, 1000, create));
    let mut create_two = vec![0x13];
    create_two.extend(v1_string("task"));
    create_two.extend(v1_opt(Some("two")));
    events.push(v1_event(6, 1000, create_two));
    let mut label_same = vec![0x14];
    label_same.extend(5u64.to_le_bytes());
    label_same.extend(v1_string("task"));
    label_same.extend(v1_opt(Some("one-b")));
    events.push(v1_event(7, 1100, label_same));
    let mut label_change = vec![0x14];
    label_change.extend(6u64.to_le_bytes());
    label_change.extend(v1_string("done"));
    label_change.extend(v1_opt(None));
    events.push(v1_event(8, 1200, label_change));
    let mut edge = vec![0x16];
    edge.extend(5u64.to_le_bytes());
    edge.extend(6u64.to_le_bytes());
    edge.extend(v1_string("depends"));
    events.push(v1_event(9, 1300, edge));
    let mut acquire = vec![0x19];
    acquire.extend(5u64.to_le_bytes());
    acquire.extend(v1_string("agent-a"));
    acquire.extend(5000i64.to_le_bytes());
    events.push(v1_event(10, 1400, acquire));
    let mut retire_claim = vec![0x1A];
    retire_claim.extend(10u64.to_le_bytes());
    events.push(v1_event(11, 1500, retire_claim));
    let mut acquire_live = vec![0x19];
    acquire_live.extend(5u64.to_le_bytes());
    acquire_live.extend(v1_string("agent-b"));
    acquire_live.extend(4000i64.to_le_bytes());
    events.push(v1_event(12, 1600, acquire_live));
    events
}

#[test]
fn issue_61_export_v1_replay_round_trip() {
    let temp = TempDir::new();
    let source = temp.store();
    write_v1_log(source.as_path(), &issue_61_events());
    let before = match fs::read(source.join("log")) {
        Ok(bytes) => bytes,
        Err(_) => panic!("read v1"),
    };
    let status = run(source.as_path(), "2000", &["status"]);
    assert_fail(&status, 6, "badVersion");
    if !stderr_text(&status).contains("export-v1") {
        panic!("hint {}", stderr_text(&status));
    }
    let exported = run(source.as_path(), "2000", &["export-v1"]);
    assert_ok(&exported);
    let after = match fs::read(source.join("log")) {
        Ok(bytes) => bytes,
        Err(_) => panic!("read v1 after"),
    };
    if before != after {
        panic!("v1 log changed");
    }
    let export_json = stdout_text(&exported);
    let genesis = field_i64(&export_json, "genesisTime");
    if genesis != 1000 {
        panic!("genesis {export_json}");
    }
    let target = temp.other();
    assert_ok(&run(target.as_path(), "1000", &["init"]));
    let ops = ops_array(&export_json);
    assert_ok(&run_stdin(
        target.as_path(),
        "9000",
        &["batch", "--replay"],
        ops.as_bytes(),
    ));
    let nodes = stdout_text(&run(target.as_path(), "2000", &["node", "list"]));
    if !nodes.contains("\"kind\":\"task\"") || !nodes.contains("\"value\":\"one-b\"") {
        panic!("task node {nodes}");
    }
    if !nodes.contains("\"kind\":\"done\"") {
        panic!("done node {nodes}");
    }
    if nodes.contains("\"kind\":\"task\"") && nodes.matches("\"kind\":\"task\"").count() != 1 {
        panic!("leftover kind {nodes}");
    }
    let edges = stdout_text(&run(target.as_path(), "2000", &["edge", "list"]));
    if !edges.contains("\"kind\":\"depends\"") {
        panic!("edge {edges}");
    }
    assert_v1_claims(target.as_path());
    assert_v1_times(target.as_path());
}

fn assert_v1_claims(dir: &Path) {
    let claims = stdout_text(&run(dir, "2000", &["claim", "list"]));
    if !claims.contains("agent-b") || claims.contains("agent-a") {
        panic!("claims {claims}");
    }
}

fn assert_v1_times(dir: &Path) {
    let events = stdout_text(&run(dir, "2000", &["event", "list"]));
    if !events.contains("\"time\":1500") || !events.contains("\"time\":1600") {
        panic!("times {events}");
    }
    if !events.contains("\"time\":1100") || !events.contains("\"time\":1200") {
        panic!("label times {events}");
    }
}

#[test]
fn export_v1_rejects_v2_store() {
    let temp = TempDir::new();
    let store = temp.store();
    assert_ok(&run(store.as_path(), "1000", &["init"]));
    let exported = run(store.as_path(), "1000", &["export-v1"]);
    assert_fail(&exported, 6, "badVersion");
}

fn run_raw(args: &[&str]) -> Output {
    let mut command = Command::new(flygraph_bin());
    command.args(args);
    match command.output() {
        Ok(output) => output,
        Err(_) => panic!("spawn"),
    }
}

#[test]
fn export_v1_dir_rejects_replay_flag() {
    let temp = TempDir::new();
    let source = temp.store();
    write_v1_log(source.as_path(), &issue_61_events());
    let dir = source.to_string_lossy();
    let failed = run_raw(&["export-v1", dir.as_ref(), "--replay"]);
    assert_fail(&failed, 2, "unexpectedFlag");
    if !stderr_text(&failed).contains("\"validFlags\":") {
        panic!("validFlags {}", stderr_text(&failed));
    }
}

fn duplicate_edge_events() -> Vec<LogEvent> {
    let mut events = vec![v1_event(1, 1000, vec![0x10])];
    let mut add_task = vec![0x11];
    add_task.extend(v1_string("task"));
    events.push(v1_event(2, 1000, add_task));
    let mut add_dep = vec![0x11];
    add_dep.extend(v1_string("depends"));
    events.push(v1_event(3, 1000, add_dep));
    let mut create = vec![0x13];
    create.extend(v1_string("task"));
    create.extend(v1_opt(None));
    events.push(v1_event(4, 1000, create.clone()));
    events.push(v1_event(5, 1000, create));
    let mut edge = vec![0x16];
    edge.extend(4u64.to_le_bytes());
    edge.extend(5u64.to_le_bytes());
    edge.extend(v1_string("depends"));
    events.push(v1_event(6, 1000, edge.clone()));
    events.push(v1_event(7, 1000, edge));
    events
}

fn empty_kind_events() -> Vec<LogEvent> {
    let mut events = vec![v1_event(1, 1000, vec![0x10])];
    let mut add_empty = vec![0x11];
    add_empty.extend(v1_string(""));
    events.push(v1_event(2, 1000, add_empty));
    events
}

#[test]
fn export_v1_rejects_duplicate_live_edge() {
    let temp = TempDir::new();
    let source = temp.store();
    write_v1_log(source.as_path(), &duplicate_edge_events());
    let exported = run(source.as_path(), "1000", &["export-v1"]);
    assert_fail(&exported, 4, "edgeExists");
    let err = stderr_text(&exported);
    if !err.contains("\"expectedSeq\":7") {
        panic!("seq {err}");
    }
}

fn self_label_edge_events() -> Vec<LogEvent> {
    let mut events = vec![v1_event(1, 1000, vec![0x10])];
    let mut add_task = vec![0x11];
    add_task.extend(v1_string("task"));
    events.push(v1_event(2, 1000, add_task));
    let mut add_dep = vec![0x11];
    add_dep.extend(v1_string("depends"));
    events.push(v1_event(3, 1000, add_dep));
    let mut create = vec![0x13];
    create.extend(v1_string("task"));
    create.extend(v1_opt(None));
    events.push(v1_event(4, 1000, create.clone()));
    events.push(v1_event(5, 1000, create));
    let mut edge = vec![0x16];
    edge.extend(4u64.to_le_bytes());
    edge.extend(5u64.to_le_bytes());
    edge.extend(v1_string("depends"));
    events.push(v1_event(6, 1000, edge));
    let mut label = vec![0x17];
    label.extend(6u64.to_le_bytes());
    label.extend(v1_string("depends"));
    events.push(v1_event(7, 1000, label));
    events
}

#[test]
fn export_v1_rejects_self_relabel_edge() {
    let temp = TempDir::new();
    let source = temp.store();
    write_v1_log(source.as_path(), &self_label_edge_events());
    let exported = run(source.as_path(), "1000", &["export-v1"]);
    assert_fail(&exported, 4, "edgeExists");
    let err = stderr_text(&exported);
    if !err.contains("\"expectedSeq\":7") {
        panic!("seq {err}");
    }
}

#[test]
fn export_v1_rejects_empty_kind() {
    let temp = TempDir::new();
    let source = temp.store();
    write_v1_log(source.as_path(), &empty_kind_events());
    let exported = run(source.as_path(), "1000", &["export-v1"]);
    assert_fail(&exported, 5, "emptyKind");
    let err = stderr_text(&exported);
    if !err.contains("\"expectedSeq\":2") {
        panic!("seq {err}");
    }
}
