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
            std::env::temp_dir().join(format!("flygraph-cli-reject-{}-{}", std::process::id(), id));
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

fn run_raw(args: &[&str]) -> Output {
    let mut command = Command::new(flygraph_bin());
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
    assert_ok(&run(dir, &["vocab", "add", "depends"]));
}

fn assert_kind_inactive(output: &Output, name: &str) {
    assert_eq!(exit_code(output), 5);
    let err = stderr_text(output);
    let message = format!("\"message\":\"kindInactive {name}\"");
    if !err.contains("\"code\":\"kindInactive\"")
        || !err.contains("\"reject\":\"kindInactive\"")
        || !err.contains("\"exit\":5")
        || !err.contains(&format!("\"kindName\":\"{name}\""))
        || !err.contains(&message)
        || err.contains("\"kind\":")
    {
        panic!("kindInactive {err}");
    }
}

fn assert_named_reject(output: &Output, exit: i32, code: &str, field: &str, name: &str) {
    assert_eq!(exit_code(output), exit);
    let err = stderr_text(output);
    let message = format!("\"message\":\"{code} {name}\"");
    if !err.contains(&format!("\"code\":\"{code}\""))
        || !err.contains(&format!("\"reject\":\"{code}\""))
        || !err.contains(&format!("\"{field}\":\"{name}\""))
        || !err.contains(&message)
        || err.contains("\"kind\":")
    {
        panic!("named reject {err}");
    }
}

#[test]
fn kind_inactive_names_unregistered_kind_on_single_create() {
    let temp = TempDir::new();
    let store = temp.store();
    seed(store.as_path());
    assert_kind_inactive(
        &run(store.as_path(), &["node", "create", "--kind", "status"]),
        "status",
    );
}

#[test]
fn kind_inactive_names_retired_kind_on_single_create() {
    let temp = TempDir::new();
    let store = temp.store();
    seed(store.as_path());
    assert_ok(&run(store.as_path(), &["vocab", "add", "gone"]));
    assert_ok(&run(store.as_path(), &["vocab", "retire", "gone"]));
    assert_kind_inactive(
        &run(store.as_path(), &["node", "create", "--kind", "gone"]),
        "gone",
    );
}

#[test]
fn kind_inactive_names_failing_kind_on_multi_create() {
    let temp = TempDir::new();
    let store = temp.store();
    seed(store.as_path());
    assert_kind_inactive(
        &run(
            store.as_path(),
            &[
                "node",
                "create",
                "--key",
                "t/1",
                "--kind",
                "task",
                "--kind",
                "status=open",
            ],
        ),
        "status",
    );
}

fn seed_nodes(dir: &Path) -> (u64, u64) {
    seed(dir);
    let src = json_id(&run(dir, &["node", "create", "--kind", "task"]));
    let dst = json_id(&run(dir, &["node", "create", "--kind", "task"]));
    (src, dst)
}

fn assert_kind_inactive_writes(dir: &Path, name: &str) {
    let (src, dst) = seed_nodes(dir);
    assert_kind_inactive(&run(dir, &["node", "create", "--kind", name]), name);
    assert_kind_inactive(
        &run(
            dir,
            &[
                "node", "create", "--key", "t/1", "--kind", "task", "--kind", name,
            ],
        ),
        name,
    );
    assert_kind_inactive(
        &run(dir, &["node", "set-kind", &src.to_string(), "--kind", name]),
        name,
    );
    assert_kind_inactive(
        &run(
            dir,
            &["edge", "record", &src.to_string(), &dst.to_string(), name],
        ),
        name,
    );
    let edge = json_id(&run(
        dir,
        &[
            "edge",
            "record",
            &src.to_string(),
            &dst.to_string(),
            "depends",
        ],
    ));
    assert_kind_inactive(&run(dir, &["edge", "label", &edge.to_string(), name]), name);
    let rejected = run_stdin(
        dir,
        &["batch"],
        &format!(
            "[{{\"op\":\"createNode\",\"kind\":\"task\",\"key\":null,\"value\":null}},{{\"op\":\"setNodeKind\",\"nodeOp\":0,\"kind\":\"{name}\",\"value\":null}}]"
        ),
    );
    assert_kind_inactive(&rejected, name);
    if !stderr_text(&rejected).contains("\"opIndex\":1") {
        panic!("opIndex {}", stderr_text(&rejected));
    }
}

#[test]
fn kind_inactive_names_unregistered_kind_on_write_commands() {
    let temp = TempDir::new();
    assert_kind_inactive_writes(temp.store().as_path(), "status");
}

#[test]
fn kind_inactive_names_retired_kind_on_write_commands() {
    let temp = TempDir::new();
    let store = temp.store();
    seed(store.as_path());
    assert_ok(&run(store.as_path(), &["vocab", "add", "gone"]));
    assert_ok(&run(store.as_path(), &["vocab", "retire", "gone"]));
    let src = json_id(&run(store.as_path(), &["node", "create", "--kind", "task"]));
    let dst = json_id(&run(store.as_path(), &["node", "create", "--kind", "task"]));
    assert_kind_inactive(
        &run(store.as_path(), &["node", "create", "--kind", "gone"]),
        "gone",
    );
    assert_kind_inactive(
        &run(
            store.as_path(),
            &["node", "create", "--kind", "task", "--kind", "gone"],
        ),
        "gone",
    );
    assert_kind_inactive(
        &run(
            store.as_path(),
            &["node", "set-kind", &src.to_string(), "--kind", "gone"],
        ),
        "gone",
    );
    assert_kind_inactive(
        &run(
            store.as_path(),
            &["edge", "record", &src.to_string(), &dst.to_string(), "gone"],
        ),
        "gone",
    );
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
    assert_kind_inactive(
        &run(
            store.as_path(),
            &["edge", "label", &edge.to_string(), "gone"],
        ),
        "gone",
    );
    let rejected = run_stdin(
        store.as_path(),
        &["batch"],
        &format!("[{{\"op\":\"setNodeKind\",\"node\":{src},\"kind\":\"gone\",\"value\":null}}]"),
    );
    assert_kind_inactive(&rejected, "gone");
    if !stderr_text(&rejected).contains("\"opIndex\":0") {
        panic!("opIndex {}", stderr_text(&rejected));
    }
}

#[test]
fn kind_inactive_batch_names_kind_and_op_index() {
    let temp = TempDir::new();
    let store = temp.store();
    seed(store.as_path());
    let rejected = run_stdin(
        store.as_path(),
        &["batch"],
        r#"[{"op":"createNode","kind":"task","key":null,"value":null},{"op":"setNodeKind","nodeOp":0,"kind":"status","value":null}]"#,
    );
    assert_kind_inactive(&rejected, "status");
    if !stderr_text(&rejected).contains("\"opIndex\":1") {
        panic!("opIndex {}", stderr_text(&rejected));
    }
}

#[test]
fn sibling_rejects_name_kind_or_key() {
    let temp = TempDir::new();
    let store = temp.store();
    seed(store.as_path());
    let node = json_id(&run(store.as_path(), &["node", "create", "--kind", "task"]));
    let missing_kind = run(
        store.as_path(),
        &["node", "unset-kind", &node.to_string(), "--kind", "done"],
    );
    assert_eq!(exit_code(&missing_kind), 5);
    let missing_err = stderr_text(&missing_kind);
    if !missing_err.contains("\"code\":\"nodeKindNotPresent\"")
        || !missing_err.contains("\"reject\":\"nodeKindNotPresent\"")
        || !missing_err.contains("\"kindName\":\"done\"")
        || !missing_err.contains("\"message\":\"nodeKindNotPresent done")
        || missing_err.contains("\"kind\":")
    {
        panic!("nodeKindNotPresent {missing_err}");
    }
    assert_ok(&run(
        store.as_path(),
        &["node", "create", "--kind", "task", "--key", "live"],
    ));
    assert_named_reject(
        &run(
            store.as_path(),
            &["node", "create", "--kind", "task", "--key", "live"],
        ),
        4,
        "keyExists",
        "key",
        "live",
    );
    let keep = json_id(&run(
        store.as_path(),
        &["node", "create", "--kind", "task", "--key", "keep"],
    ));
    assert_ok(&run(
        store.as_path(),
        &["node", "retire", &keep.to_string()],
    ));
    assert_named_reject(
        &run(
            store.as_path(),
            &["node", "create", "--kind", "task", "--key", "keep"],
        ),
        5,
        "keyWasRetired",
        "key",
        "keep",
    );
}

#[test]
fn help_tells_callers_to_register_kinds() {
    let needle = "register each kind with vocab add before use";
    let topics: [&[&str]; 7] = [
        &["node", "create", "--help"],
        &["node", "set-kind", "--help"],
        &["edge", "record", "--help"],
        &["edge", "label", "--help"],
        &["node", "--help"],
        &["edge", "--help"],
        &["batch", "--help"],
    ];
    for topic in topics {
        let output = run_raw(topic);
        assert_eq!(exit_code(&output), 0);
        let text = stdout_text(&output);
        if !text.contains(needle) {
            panic!("help {topic:?} {text}");
        }
    }
}
