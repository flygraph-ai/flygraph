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
            std::env::temp_dir().join(format!("flygraph-cli-v120-{}-{}", std::process::id(), id));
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

struct Seed {
    task_a: u64,
    task_b: u64,
    note: u64,
}

fn seed_graph(dir: &Path) -> Seed {
    init_store(dir);
    assert_ok(&run(dir, &["vocab", "add", "task"]));
    assert_ok(&run(dir, &["vocab", "add", "note"]));
    assert_ok(&run(dir, &["vocab", "add", "depends_on"]));
    let task_a = json_id(&run(
        dir,
        &["node", "create", "--kind", "task", "--value", "a"],
    ));
    let task_b = json_id(&run(
        dir,
        &["node", "create", "--kind", "task", "--value", "b"],
    ));
    let note = json_id(&run(dir, &["node", "create", "--kind", "note"]));
    assert_ok(&run(
        dir,
        &[
            "edge",
            "record",
            &task_b.to_string(),
            &task_a.to_string(),
            "depends_on",
        ],
    ));
    Seed {
        task_a,
        task_b,
        note,
    }
}

fn has_node(output: &Output, id: u64) -> bool {
    stdout_text(output).contains(&format!("\"node\":{id}"))
}

#[test]
fn unknown_kind_appends_diagnostic_and_keeps_exit_zero() {
    let temp = TempDir::new();
    let store = temp.store();
    let seed = seed_graph(store.as_path());
    let listed = run(store.as_path(), &["node", "list"]);
    assert_ok(&listed);
    let baseline = stdout_text(&listed);
    if baseline.contains("unknownKinds") {
        panic!("baseline {baseline}");
    }
    let unknown = run(store.as_path(), &["node", "list", "--kind", "taks"]);
    assert_ok(&unknown);
    let text = stdout_text(&unknown);
    if !text.contains("\"nodes\":[]") || !text.contains("\"unknownKinds\":[\"taks\"]") {
        panic!("unknown {text}");
    }
    let ready = run(
        store.as_path(),
        &["node", "ready", "--depends-on", "depends-on-typo"],
    );
    assert_ok(&ready);
    let ready_text = stdout_text(&ready);
    if !ready_text.contains(&format!("\"node\":{}", seed.task_a))
        || !ready_text.contains("\"unknownKinds\":[\"depends-on-typo\"]")
    {
        panic!("ready unknown {ready_text}");
    }
    let text_mode = run(
        store.as_path(),
        &["--format", "text", "node", "list", "--kind", "taks"],
    );
    assert_eq!(exit_code(&text_mode), 0);
    if stdout_text(&text_mode).contains("unknownKinds") || stdout_text(&text_mode).contains("taks")
    {
        panic!("text unknown {}", stdout_text(&text_mode));
    }
}

#[test]
fn retired_kind_is_known_and_never_registered_is_unknown() {
    let temp = TempDir::new();
    let store = temp.store();
    seed_graph(store.as_path());
    assert_ok(&run(store.as_path(), &["vocab", "retire", "note"]));
    let retired = run(store.as_path(), &["node", "list", "--kind", "note"]);
    assert_ok(&retired);
    if stdout_text(&retired).contains("unknownKinds") {
        panic!("retired {}", stdout_text(&retired));
    }
    let missing = run(
        store.as_path(),
        &["edge", "list", "--kind", "ghost", "--kind", "alpha"],
    );
    assert_ok(&missing);
    if !stdout_text(&missing).contains("\"unknownKinds\":[\"alpha\",\"ghost\"]") {
        panic!("sorted {}", stdout_text(&missing));
    }
}

#[test]
fn strict_unknown_kind_is_not_found() {
    let temp = TempDir::new();
    let store = temp.store();
    seed_graph(store.as_path());
    let output = run(
        store.as_path(),
        &["node", "ready", "--kind", "missing", "--strict"],
    );
    assert_fail(&output, 3, "notFound");
    let err = stderr_text(&output);
    if !err.contains("\"unknownKinds\":[\"missing\"]") || !err.contains("\"category\":\"notFound\"")
    {
        panic!("strict {err}");
    }
    let ok = run(
        store.as_path(),
        &["node", "unclaimed", "--kind", "task", "--strict"],
    );
    assert_ok(&ok);
}

#[test]
fn as_of_unknown_kind_uses_historical_vocab() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(store.as_path());
    let task = json_id(&run(store.as_path(), &["vocab", "add", "task"]));
    assert_ok(&run(store.as_path(), &["vocab", "add", "note"]));
    let before = run(
        store.as_path(),
        &[
            "--as-of",
            &task.to_string(),
            "node",
            "list",
            "--kind",
            "note",
        ],
    );
    assert_ok(&before);
    if !stdout_text(&before).contains("\"unknownKinds\":[\"note\"]") {
        panic!("as_of {}", stdout_text(&before));
    }
}

#[test]
fn unclaimed_and_list_share_kind_filters() {
    let temp = TempDir::new();
    let store = temp.store();
    let seed = seed_graph(store.as_path());
    let unclaimed = run(
        store.as_path(),
        &[
            "node",
            "unclaimed",
            "--kind",
            "task",
            "--exclude-kind",
            "note",
        ],
    );
    assert_ok(&unclaimed);
    if !has_node(&unclaimed, seed.task_a)
        || !has_node(&unclaimed, seed.task_b)
        || has_node(&unclaimed, seed.note)
    {
        panic!("unclaimed {}", stdout_text(&unclaimed));
    }
    let listed = run(
        store.as_path(),
        &[
            "node",
            "list",
            "--kind",
            "task",
            "--kind",
            "note",
            "--exclude-kind",
            "note",
        ],
    );
    assert_ok(&listed);
    if has_node(&listed, seed.note) || !has_node(&listed, seed.task_a) {
        panic!("exclude wins {}", stdout_text(&listed));
    }
}

#[test]
fn limit_and_tail_window_in_id_order() {
    let temp = TempDir::new();
    let store = temp.store();
    let seed = seed_graph(store.as_path());
    let limited = run(store.as_path(), &["node", "list", "--limit", "2"]);
    assert_ok(&limited);
    let limited_text = stdout_text(&limited);
    if !has_node(&limited, seed.task_a)
        || !has_node(&limited, seed.task_b)
        || has_node(&limited, seed.note)
        || !limited_text.contains("\"total\":3")
        || !limited_text.contains("\"truncated\":true")
    {
        panic!("limit {limited_text}");
    }
    let tail = run(store.as_path(), &["node", "ready", "--tail", "1"]);
    assert_ok(&tail);
    let tail_text = stdout_text(&tail);
    if has_node(&tail, seed.task_a)
        || has_node(&tail, seed.task_b)
        || !has_node(&tail, seed.note)
        || !tail_text.contains("\"total\":2")
        || !tail_text.contains("\"truncated\":true")
    {
        panic!("tail {tail_text}");
    }
    let wide = run(store.as_path(), &["node", "unclaimed", "--limit", "9"]);
    assert_ok(&wide);
    if !stdout_text(&wide).contains("\"truncated\":false") {
        panic!("wide {}", stdout_text(&wide));
    }
    let unbounded = run(store.as_path(), &["node", "list"]);
    assert_ok(&unbounded);
    if stdout_text(&unbounded).contains("\"total\":") {
        panic!("unbounded {}", stdout_text(&unbounded));
    }
}

#[test]
fn ids_only_json_and_text() {
    let temp = TempDir::new();
    let store = temp.store();
    let seed = seed_graph(store.as_path());
    let json = run(
        store.as_path(),
        &["node", "list", "--ids-only", "--limit", "2"],
    );
    assert_ok(&json);
    let text = stdout_text(&json);
    let expect = format!(
        "{{\"ok\":true,\"ids\":[{},{}],\"total\":3,\"truncated\":true}}\n",
        seed.task_a, seed.task_b
    );
    if text != expect {
        panic!("ids json {text}");
    }
    let plain = run(
        store.as_path(),
        &["--format", "text", "node", "ready", "--ids-only"],
    );
    assert_eq!(exit_code(&plain), 0);
    let lines = stdout_text(&plain);
    let expect_text = format!("{}\n{}\n", seed.task_a, seed.note);
    if lines != expect_text {
        panic!("ids text {lines}");
    }
    let empty = run(
        store.as_path(),
        &[
            "--format",
            "text",
            "node",
            "list",
            "--kind",
            "task",
            "--exclude-kind",
            "task",
            "--ids-only",
        ],
    );
    assert_eq!(exit_code(&empty), 0);
    if stdout_text(&empty) != "\n" {
        panic!("empty ids {}", stdout_text(&empty));
    }
}

#[test]
fn window_and_strict_usage_errors() {
    let temp = TempDir::new();
    let store = temp.store();
    seed_graph(store.as_path());
    assert_fail(
        &run(store.as_path(), &["node", "list", "--limit", "0"]),
        2,
        "limit",
    );
    assert_fail(
        &run(store.as_path(), &["node", "list", "--limit="]),
        2,
        "limit",
    );
    assert_fail(
        &run(store.as_path(), &["node", "ready", "--tail", "nope"]),
        2,
        "tail",
    );
    assert_fail(
        &run(
            store.as_path(),
            &["node", "list", "--limit", "1", "--tail", "1"],
        ),
        2,
        "exclusiveFlag",
    );
    let last = run(
        store.as_path(),
        &["node", "list", "--limit", "1", "--limit", "2"],
    );
    assert_ok(&last);
    if !stdout_text(&last).contains("\"total\":3")
        || stdout_text(&last).matches("\"node\":").count() != 2
    {
        panic!("last limit {}", stdout_text(&last));
    }
    assert_fail(
        &run(store.as_path(), &["claim", "list", "--limit", "1"]),
        2,
        "unexpectedFlag",
    );
    assert_fail(
        &run(store.as_path(), &["node", "get", "1", "--strict"]),
        2,
        "unexpectedFlag",
    );
}

#[test]
fn ttl_ms_resolves_against_effective_time() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(store.as_path());
    assert_ok(&run(store.as_path(), &["vocab", "add", "task"]));
    let node = json_id(&run(store.as_path(), &["node", "create", "--kind", "task"]));
    assert_ok(&run(
        store.as_path(),
        &["--now", "100", "vocab", "add", "note"],
    ));
    let claim = json_id(&run(
        store.as_path(),
        &[
            "--now",
            "10",
            "claim",
            "acquire",
            &node.to_string(),
            "holder",
            "--ttl-ms",
            "5",
        ],
    ));
    let got = run(store.as_path(), &["claim", "get", &claim.to_string()]);
    assert_ok(&got);
    if !stdout_text(&got).contains("\"expiresAt\":105") {
        panic!("ttl {}", stdout_text(&got));
    }
    let moved = json_id(&run(
        store.as_path(),
        &[
            "--now",
            "10",
            "claim",
            "transfer",
            &claim.to_string(),
            "next",
            "--ttl-ms=7",
        ],
    ));
    let transferred = run(store.as_path(), &["claim", "get", &moved.to_string()]);
    assert_ok(&transferred);
    if !stdout_text(&transferred).contains("\"expiresAt\":107") {
        panic!("transfer ttl {}", stdout_text(&transferred));
    }
}

#[test]
fn ttl_ms_usage_and_overflow() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(store.as_path());
    assert_ok(&run(store.as_path(), &["vocab", "add", "task"]));
    let node = json_id(&run(store.as_path(), &["node", "create", "--kind", "task"]));
    let node_s = node.to_string();
    assert_fail(
        &run(
            store.as_path(),
            &["claim", "acquire", &node_s, "holder", "--ttl-ms", "0"],
        ),
        2,
        "ttlMs",
    );
    assert_fail(
        &run(
            store.as_path(),
            &["claim", "acquire", &node_s, "holder", "--ttl-ms="],
        ),
        2,
        "ttlMs",
    );
    assert_fail(
        &run(
            store.as_path(),
            &["claim", "acquire", &node_s, "holder", "--ttl-ms", "-1"],
        ),
        2,
        "ttlMs",
    );
    assert_fail(
        &run(
            store.as_path(),
            &["claim", "acquire", &node_s, "holder", "--ttl-ms", "x"],
        ),
        2,
        "ttlMs",
    );
    assert_fail(
        &run(
            store.as_path(),
            &[
                "claim",
                "acquire",
                &node_s,
                "holder",
                "--expires-at",
                "50",
                "--ttl-ms",
                "5",
            ],
        ),
        2,
        "exclusiveFlag",
    );
    let last = run(
        store.as_path(),
        &[
            "claim", "acquire", &node_s, "holder", "--ttl-ms", "1", "--ttl-ms", "20",
        ],
    );
    assert_ok(&last);
    let claim = json_id(&last);
    let got = run(store.as_path(), &["claim", "get", &claim.to_string()]);
    if !stdout_text(&got).contains("\"expiresAt\":30") {
        panic!("last ttl {}", stdout_text(&got));
    }
    assert_fail(
        &run(
            store.as_path(),
            &[
                "--now",
                "9223372036854775807",
                "claim",
                "transfer",
                &claim.to_string(),
                "next",
                "--ttl-ms",
                "1",
            ],
        ),
        2,
        "ttlMs",
    );
    assert_fail(
        &run(store.as_path(), &["--ttl-ms", "5", "node", "list"]),
        2,
        "unexpectedFlag",
    );
}

#[test]
fn help_lists_new_flags() {
    let unclaimed = run(
        Path::new("."),
        &["--format", "text", "help", "node", "unclaimed"],
    );
    assert_eq!(exit_code(&unclaimed), 0);
    let text = stdout_text(&unclaimed);
    if !text.contains("[--kind KIND]...")
        || !text.contains("[--exclude-kind KIND]...")
        || !text.contains("[--limit N]")
        || !text.contains("[--ids-only]")
        || !text.contains("[--strict]")
    {
        panic!("unclaimed help {text}");
    }
}
