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
            std::env::temp_dir().join(format!("flygraph-cli-v201-{}-{}", std::process::id(), id));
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
    assert_ok(&run(dir, &["vocab", "add", "done"]));
    assert_ok(&run(dir, &["vocab", "add", "depends"]));
}

#[test]
fn batch_reject_and_parse_errors_are_structured() {
    let temp = TempDir::new();
    let store = temp.store();
    seed(store.as_path());
    let rejected = run_stdin(
        store.as_path(),
        &["batch"],
        br#"[{"op":"addKind","kind":"k1"},{"op":"setNodeKind","node":7,"kind":"nokind","value":null}]"#,
    );
    assert_fail(&rejected, 5, "kindInactive");
    let err = stderr_text(&rejected);
    if !err.contains("\"opIndex\":1") || !err.contains("\"reject\":\"kindInactive\"") {
        panic!("batch reject {err}");
    }
    let unknown_op = run_stdin(
        store.as_path(),
        &["batch"],
        br#"[{"op":"addKind","kind":"k2"},{"op":"setKind","node":7}]"#,
    );
    assert_fail(&unknown_op, 2, "batch");
    let unknown_err = stderr_text(&unknown_op);
    if !unknown_err.contains("\"opIndex\":1")
        || !unknown_err.contains("\"reason\":\"unknownOp\"")
        || !unknown_err.contains("\"validOps\":")
        || !unknown_err.contains("setNodeKind")
    {
        panic!("unknown op {unknown_err}");
    }
    let unknown_field = run_stdin(
        store.as_path(),
        &["batch"],
        br#"[{"op":"setNodeKind","node":7,"kind":"task","bogus":1}]"#,
    );
    assert_fail(&unknown_field, 2, "batch");
    let field_err = stderr_text(&unknown_field);
    if !field_err.contains("\"opIndex\":0")
        || !field_err.contains("\"field\":\"bogus\"")
        || !field_err.contains("\"reason\":\"unknownField\"")
    {
        panic!("unknown field {field_err}");
    }
    let missing = run_stdin(
        store.as_path(),
        &["batch"],
        br#"[{"op":"setNodeKind","node":7}]"#,
    );
    assert_fail(&missing, 2, "batch");
    let missing_err = stderr_text(&missing);
    if !missing_err.contains("\"field\":\"kind\"")
        || !missing_err.contains("\"reason\":\"missingField\"")
    {
        panic!("missing field {missing_err}");
    }
    let bad_type = run_stdin(
        store.as_path(),
        &["batch"],
        br#"[{"op":"setNodeKind","node":"x","kind":"task"}]"#,
    );
    assert_fail(&bad_type, 2, "batch");
    if !stderr_text(&bad_type).contains("\"reason\":\"badType\"") {
        panic!("bad type {}", stderr_text(&bad_type));
    }
    let json = run_stdin(store.as_path(), &["batch"], b"not json");
    assert_fail(&json, 2, "batch");
    if !stderr_text(&json).contains("\"reason\":\"json\"") {
        panic!("json {}", stderr_text(&json));
    }
}

#[test]
fn ndjson_blank_lines_keep_op_index() {
    let temp = TempDir::new();
    let store = temp.store();
    seed(store.as_path());
    let parse = run_stdin(
        store.as_path(),
        &["batch"],
        b"{\"op\":\"addKind\",\"kind\":\"blank1\"}\n\n{\"op\":\"setKind\",\"node\":7}\n",
    );
    assert_fail(&parse, 2, "batch");
    let parse_err = stderr_text(&parse);
    if !parse_err.contains("\"opIndex\":1")
        || parse_err.contains("\"opIndex\":2")
        || !parse_err.contains("\"reason\":\"unknownOp\"")
    {
        panic!("blank parse {parse_err}");
    }
    let json = run_stdin(
        store.as_path(),
        &["batch"],
        b"{\"op\":\"addKind\",\"kind\":\"blank2\"}\n\nnot json\n",
    );
    assert_fail(&json, 2, "batch");
    let json_err = stderr_text(&json);
    if !json_err.contains("\"opIndex\":1")
        || json_err.contains("\"opIndex\":2")
        || !json_err.contains("\"reason\":\"json\"")
    {
        panic!("blank json {json_err}");
    }
    let node = json_id(&run(store.as_path(), &["node", "create", "--kind", "task"]));
    let reject = run_stdin(
        store.as_path(),
        &["batch"],
        format!(
            "{{\"op\":\"addKind\",\"kind\":\"blank3\"}}\n\n{{\"op\":\"setNodeKind\",\"node\":{node},\"kind\":\"nokind\",\"value\":null}}\n"
        )
        .as_bytes(),
    );
    assert_fail(&reject, 5, "kindInactive");
    let reject_err = stderr_text(&reject);
    if !reject_err.contains("\"opIndex\":1") || reject_err.contains("\"opIndex\":2") {
        panic!("blank reject {reject_err}");
    }
}

#[test]
fn key_lookup_reports_missing_and_retired_keys() {
    let temp = TempDir::new();
    let store = temp.store();
    seed(store.as_path());
    let node = json_id(&run(
        store.as_path(),
        &["node", "create", "--key", "gone", "--kind", "task"],
    ));
    assert_ok(&run(
        store.as_path(),
        &["node", "retire", &node.to_string()],
    ));
    let retired = run(store.as_path(), &["node", "get", "--key", "gone"]);
    assert_fail(&retired, 3, "notFound");
    let retired_err = stderr_text(&retired);
    if retired_err.contains("\"id\":0")
        || !retired_err.contains("\"kind\":\"key\"")
        || !retired_err.contains("\"key\":\"gone\"")
        || !retired_err.contains(&format!("\"id\":{node}"))
        || !retired_err.contains("\"actualType\":\"retiredNode\"")
    {
        panic!("retired key {retired_err}");
    }
    let missing = run(store.as_path(), &["node", "get", "--key", "never"]);
    assert_fail(&missing, 3, "notFound");
    let missing_err = stderr_text(&missing);
    if missing_err.contains("\"id\":0")
        || missing_err.contains("notFound node 0")
        || !missing_err.contains("\"kind\":\"key\"")
        || !missing_err.contains("\"key\":\"never\"")
    {
        panic!("missing key {missing_err}");
    }
}

#[test]
fn set_kind_help_and_value_syntax() {
    let help = run(
        Path::new("."),
        &["--format", "text", "node", "set-kind", "--help"],
    );
    assert_eq!(exit_code(&help), 0);
    let text = stdout_text(&help);
    if !text.contains("--kind KIND[=VALUE]") {
        panic!("set-kind help {text}");
    }
    let temp = TempDir::new();
    let store = temp.store();
    seed(store.as_path());
    let node = json_id(&run(
        store.as_path(),
        &["node", "create", "--kind", "task", "--value", "one"],
    ));
    assert_ok(&run(
        store.as_path(),
        &["node", "set-kind", &node.to_string(), "--kind", "done=yes"],
    ));
    let exclusive = run(
        store.as_path(),
        &[
            "node",
            "set-kind",
            &node.to_string(),
            "--kind",
            "done=yes",
            "--value",
            "no",
        ],
    );
    assert_fail(&exclusive, 2, "exclusiveFlag");
    let bad = run_stdin(
        store.as_path(),
        &[
            "node",
            "set-kind",
            &node.to_string(),
            "--kind",
            "task",
            "--value-file",
            "-",
        ],
        &[0xff, 0xfe],
    );
    assert_fail(&bad, 2, "invalidUtf8");
}

#[test]
fn text_mode_warns_on_unknown_kinds() {
    let temp = TempDir::new();
    let store = temp.store();
    seed(store.as_path());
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
    let text = run(
        store.as_path(),
        &[
            "--format",
            "text",
            "node",
            "ready",
            "--depends-on",
            "depnds",
            "--ids-only",
        ],
    );
    assert_eq!(exit_code(&text), 0);
    let err = stderr_text(&text);
    if !err.contains("unknownKinds depnds") || !err.contains("--strict") {
        panic!("text warning {err}");
    }
    let strict = run(
        store.as_path(),
        &["node", "ready", "--depends-on", "depnds", "--strict"],
    );
    assert_fail(&strict, 3, "notFound");
}

#[test]
fn key_flag_on_id_commands_is_unexpected() {
    let temp = TempDir::new();
    let store = temp.store();
    seed(store.as_path());
    let missing = [
        vec!["node", "set-kind", "--key", "mine", "--kind", "done"],
        vec!["node", "unset-kind", "--key", "mine", "--kind", "task"],
        vec!["node", "retire", "--key", "mine"],
        vec!["node", "history", "--key", "mine"],
    ];
    for args in missing {
        let output = run(store.as_path(), &args);
        assert_fail(&output, 3, "notFound");
        let err = stderr_text(&output);
        if err.contains("\"id\":0") || !err.contains("\"key\":\"mine\"") {
            panic!("missing write key {err}");
        }
    }
    let unexpected = [
        vec!["edge", "record", "--key", "mine"],
        vec!["claim", "acquire", "--key", "mine"],
    ];
    for args in unexpected {
        let output = run(store.as_path(), &args);
        assert_fail(&output, 2, "unexpectedFlag");
        let err = stderr_text(&output);
        if !err.contains("\"validFlags\":") || err.contains("missingArg") {
            panic!("key flag {err}");
        }
    }
}

#[test]
fn value_file_keeps_trailing_newline_and_legacy_hint_is_actionable() {
    let temp = TempDir::new();
    let store = temp.store();
    seed(store.as_path());
    let node = json_id(&run_stdin(
        store.as_path(),
        &["node", "create", "--kind", "task", "--value-file", "-"],
        b"hello\n",
    ));
    let got = run(store.as_path(), &["node", "get", &node.to_string()]);
    assert_ok(&got);
    if !stdout_text(&got).contains("hello\\n") {
        panic!("newline {}", stdout_text(&got));
    }
    let legacy = temp.path.join("legacy");
    if fs::create_dir_all(&legacy).is_err() {
        panic!("legacy dir");
    }
    if fs::write(legacy.join("flygraph.db"), b"legacy").is_err() {
        panic!("legacy db");
    }
    let status = run(&legacy, &["status"]);
    assert_fail(&status, 2, "legacyStore");
    let hint = stderr_text(&status);
    if !hint.contains("docs/guide.md") || !hint.contains("0.2.0") {
        panic!("legacy hint {hint}");
    }
}

#[test]
fn ttl_ms_overflow_echoes_the_value() {
    let temp = TempDir::new();
    let store = temp.store();
    seed(store.as_path());
    let node = json_id(&run(store.as_path(), &["node", "create", "--kind", "task"]));
    let too_large = "9223372036854775808";
    let large = run(
        store.as_path(),
        &[
            "claim",
            "acquire",
            &node.to_string(),
            "holder",
            "--ttl-ms",
            too_large,
        ],
    );
    assert_fail(&large, 2, "ttlMs");
    let large_err = stderr_text(&large);
    if !large_err.contains(&format!("\"message\":\"{too_large}\""))
        || large_err.contains("\"message\":\"--ttl-ms\"")
    {
        panic!("ttl too large {large_err}");
    }
    let overflow = run(
        store.as_path(),
        &[
            "--now",
            "9223372036854775807",
            "claim",
            "acquire",
            &node.to_string(),
            "holder",
            "--ttl-ms",
            "1",
        ],
    );
    assert_fail(&overflow, 2, "ttlMs");
    let overflow_err = stderr_text(&overflow);
    if !overflow_err.contains("\"message\":\"1\"")
        || overflow_err.contains("\"message\":\"--ttl-ms\"")
    {
        panic!("ttl overflow {overflow_err}");
    }
}
