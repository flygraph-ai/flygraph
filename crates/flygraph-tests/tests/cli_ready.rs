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
            std::env::temp_dir().join(format!("flygraph-cli-ready-{}-{}", std::process::id(), id));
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

fn seed_graph(dir: &Path) -> (u64, u64, u64, u64, u64) {
    init_store(dir);
    let vocab = json_id(&run(dir, &["vocab", "add", "task"]));
    assert_ok(&run(dir, &["vocab", "add", "note"]));
    assert_ok(&run(dir, &["vocab", "add", "depends_on"]));
    let first = json_id(&run(dir, &["node", "create", "--kind", "task"]));
    let second = json_id(&run(dir, &["node", "create", "--kind", "task"]));
    let note = json_id(&run(dir, &["node", "create", "--kind", "note"]));
    let edge = json_id(&run(
        dir,
        &[
            "edge",
            "record",
            &second.to_string(),
            &first.to_string(),
            "depends_on",
        ],
    ));
    (vocab, first, second, note, edge)
}

fn has_node(output: &Output, node: u64) -> bool {
    stdout_text(output).contains(&format!("\"node\":{node}"))
}

#[test]
fn bare_ready_matches_unfiltered_and_depends_on_hides_blocked() {
    let temp = TempDir::new();
    let store = temp.store();
    let (_vocab, first, second, note, _edge) = seed_graph(&store);
    let bare = run(&store, &["node", "ready"]);
    assert_ok(&bare);
    if !has_node(&bare, first) || has_node(&bare, second) || !has_node(&bare, note) {
        panic!("bare ready {}", stdout_text(&bare));
    }
    let filtered = run(&store, &["node", "ready", "--depends-on", "depends_on"]);
    assert_ok(&filtered);
    if !has_node(&filtered, first) || has_node(&filtered, second) || !has_node(&filtered, note) {
        panic!("depends-on {}", stdout_text(&filtered));
    }
}

#[test]
fn retiring_blocker_or_edge_unblocks_dependent() {
    let temp = TempDir::new();
    let store = temp.store();
    let (_vocab, first, second, _note, edge) = seed_graph(&store);
    assert_ok(&run(&store, &["node", "retire", &first.to_string()]));
    let after_node = run(&store, &["node", "ready", "--depends-on", "depends_on"]);
    assert_ok(&after_node);
    if !has_node(&after_node, second) {
        panic!("retired blocker {}", stdout_text(&after_node));
    }
    let temp = TempDir::new();
    let store = temp.store();
    let (_vocab, first, second, _note, edge_id) = seed_graph(&store);
    let _ = edge;
    assert_ok(&run(&store, &["edge", "retire", &edge_id.to_string()]));
    let after_edge = run(&store, &["node", "ready", "--depends-on", "depends_on"]);
    assert_ok(&after_edge);
    if !has_node(&after_edge, first) || !has_node(&after_edge, second) {
        panic!("retired edge {}", stdout_text(&after_edge));
    }
}

#[test]
fn kind_filters_and_empty_values() {
    let temp = TempDir::new();
    let store = temp.store();
    let (_vocab, first, second, note, edge) = seed_graph(&store);
    let ready_kind = run(&store, &["node", "ready", "--kind", "task"]);
    assert_ok(&ready_kind);
    if !has_node(&ready_kind, first) || has_node(&ready_kind, note) {
        panic!("ready kind {}", stdout_text(&ready_kind));
    }
    let excluded = run(&store, &["node", "ready", "--exclude-kind", "note"]);
    assert_ok(&excluded);
    if has_node(&excluded, note) || has_node(&excluded, second) || !has_node(&excluded, first) {
        panic!("exclude {}", stdout_text(&excluded));
    }
    let listed = run(&store, &["node", "list", "--kind", "note"]);
    assert_ok(&listed);
    if !has_node(&listed, note) || has_node(&listed, first) {
        panic!("node list kind {}", stdout_text(&listed));
    }
    let edges = run(&store, &["edge", "list", "--kind", "depends_on"]);
    assert_ok(&edges);
    if !stdout_text(&edges).contains(&format!("\"edge\":{edge}")) {
        panic!("edge list kind {}", stdout_text(&edges));
    }
    let empty_dep = run(&store, &["node", "ready", "--depends-on", ""]);
    assert_fail(&empty_dep, 2, "emptyDependsOn");
    let empty_kind = run(&store, &["node", "list", "--kind", ""]);
    assert_fail(&empty_kind, 2, "emptyKind");
    let empty_ex = run(&store, &["node", "ready", "--exclude-kind", ""]);
    assert_fail(&empty_ex, 2, "emptyExcludeKind");
}

#[test]
fn as_of_ready_depends_on_uses_historical_edges() {
    let temp = TempDir::new();
    let store = temp.store();
    let (_vocab, first, second, _note, edge) = seed_graph(&store);
    let before = run(
        &store,
        &[
            "--as-of",
            &(edge - 1).to_string(),
            "node",
            "ready",
            "--depends-on",
            "depends_on",
        ],
    );
    assert_ok(&before);
    if !has_node(&before, first) || !has_node(&before, second) {
        panic!("as-of before edge {}", stdout_text(&before));
    }
}

fn assert_actual(output: &Output, exit: i32, code: &str, actual: Option<&str>) {
    assert_fail(output, exit, code);
    let text = stderr_text(output);
    match actual {
        Some(name) => {
            if !text.contains(&format!("\"actualType\":\"{name}\"")) {
                panic!("actualType {text}");
            }
        }
        None => {
            if text.contains("\"actualType\":") {
                panic!("unexpected actualType {text}");
            }
        }
    }
}

struct TypedIds {
    vocab: u64,
    node: u64,
    other: u64,
    edge: u64,
    claim: u64,
}

fn seed_typed(store: &Path) -> TypedIds {
    init_store(store);
    let vocab = json_id(&run(store, &["vocab", "add", "task"]));
    assert_ok(&run(store, &["vocab", "add", "depends_on"]));
    let node = json_id(&run(store, &["node", "create", "--kind", "task"]));
    let other = json_id(&run(store, &["node", "create", "--kind", "task"]));
    let edge = json_id(&run(
        store,
        &[
            "edge",
            "record",
            &node.to_string(),
            &other.to_string(),
            "depends_on",
        ],
    ));
    let claim = json_id(&run(
        store,
        &[
            "claim",
            "acquire",
            &node.to_string(),
            "holder",
            "--expires-at",
            "50",
        ],
    ));
    TypedIds {
        vocab,
        node,
        other,
        edge,
        claim,
    }
}

fn assert_live_lookups(store: &Path, ids: &TypedIds) {
    assert_actual(
        &run(store, &["node", "get", "1"]),
        3,
        "notFound",
        Some("genesis"),
    );
    assert_actual(
        &run(store, &["node", "get", &ids.vocab.to_string()]),
        3,
        "notFound",
        Some("vocab"),
    );
    assert_actual(
        &run(store, &["node", "get", &ids.edge.to_string()]),
        3,
        "notFound",
        Some("edge"),
    );
    assert_actual(
        &run(store, &["node", "get", &ids.claim.to_string()]),
        3,
        "notFound",
        Some("claim"),
    );
    assert_actual(&run(store, &["node", "get", "99"]), 3, "notFound", None);
    assert_actual(
        &run(store, &["edge", "get", &ids.node.to_string()]),
        3,
        "notFound",
        Some("node"),
    );
    assert_actual(
        &run(store, &["claim", "get", &ids.node.to_string()]),
        3,
        "notFound",
        Some("node"),
    );
}

fn assert_write_mismatches(store: &Path, ids: &TypedIds) {
    assert_actual(
        &run(
            store,
            &["node", "set-kind", &ids.vocab.to_string(), "--kind", "task"],
        ),
        3,
        "nodeUnknown",
        Some("vocab"),
    );
    assert_actual(
        &run(store, &["node", "retire", &ids.edge.to_string()]),
        3,
        "nodeUnknown",
        Some("edge"),
    );
    assert_actual(
        &run(
            store,
            &[
                "edge",
                "record",
                &ids.claim.to_string(),
                &ids.other.to_string(),
                "depends_on",
            ],
        ),
        3,
        "endpointUnknown",
        Some("claim"),
    );
    assert_actual(
        &run(
            store,
            &["edge", "label", &ids.node.to_string(), "depends_on"],
        ),
        3,
        "edgeUnknown",
        Some("node"),
    );
    assert_actual(
        &run(store, &["edge", "retire", &ids.claim.to_string()]),
        3,
        "edgeUnknown",
        Some("claim"),
    );
    assert_actual(
        &run(
            store,
            &[
                "claim",
                "acquire",
                &ids.edge.to_string(),
                "holder",
                "--expires-at",
                "50",
            ],
        ),
        3,
        "claimNodeUnknown",
        Some("edge"),
    );
    assert_actual(
        &run(store, &["claim", "retire", &ids.node.to_string()]),
        3,
        "claimUnknown",
        Some("node"),
    );
    assert_actual(
        &run(
            store,
            &[
                "claim",
                "transfer",
                &ids.node.to_string(),
                "next",
                "--expires-at",
                "80",
            ],
        ),
        3,
        "claimUnknown",
        Some("node"),
    );
}

fn assert_retired_lookups(store: &Path, ids: &TypedIds) {
    assert_ok(&run(store, &["claim", "retire", &ids.claim.to_string()]));
    assert_actual(
        &run(store, &["node", "get", &ids.claim.to_string()]),
        3,
        "notFound",
        Some("retiredClaim"),
    );
    assert_ok(&run(store, &["edge", "retire", &ids.edge.to_string()]));
    assert_actual(
        &run(store, &["edge", "get", &ids.edge.to_string()]),
        3,
        "notFound",
        Some("retiredEdge"),
    );
    assert_ok(&run(store, &["node", "retire", &ids.node.to_string()]));
    assert_actual(
        &run(store, &["node", "get", &ids.node.to_string()]),
        3,
        "notFound",
        Some("retiredNode"),
    );
    assert_ok(&run(store, &["vocab", "retire", "task"]));
    assert_actual(
        &run(store, &["node", "get", &ids.vocab.to_string()]),
        3,
        "notFound",
        Some("retiredVocab"),
    );
}

#[test]
fn actual_type_covers_nine_classes_and_missing_ids() {
    let temp = TempDir::new();
    let store = temp.store();
    let ids = seed_typed(&store);
    assert_live_lookups(&store, &ids);
    assert_write_mismatches(&store, &ids);
    let text_err = run(
        &store,
        &["--format", "text", "node", "get", &ids.vocab.to_string()],
    );
    assert_fail(&text_err, 3, "notFound");
    if !stderr_text(&text_err).contains("actualType vocab") {
        panic!("text actualType {}", stderr_text(&text_err));
    }
    assert_retired_lookups(&store, &ids);
    let text = run(
        &store,
        &["--format", "text", "node", "get", &ids.other.to_string()],
    );
    assert_eq!(exit_code(&text), 0);
}

#[test]
fn mutation_event_ids_report_event_actual_type() {
    let temp = TempDir::new();
    let store = temp.store();
    let ids = seed_typed(&store);
    let node_label = json_id(&run(
        &store,
        &["node", "set-kind", &ids.node.to_string(), "--kind", "task"],
    ));
    assert_actual(
        &run(&store, &["node", "get", &node_label.to_string()]),
        3,
        "notFound",
        Some("event"),
    );
    assert_ok(&run(&store, &["vocab", "add", "related"]));
    let edge_label = json_id(&run(
        &store,
        &["edge", "label", &ids.edge.to_string(), "related"],
    ));
    assert_actual(
        &run(&store, &["edge", "get", &edge_label.to_string()]),
        3,
        "notFound",
        Some("event"),
    );
}

#[test]
fn endpoint_unknown_uses_the_unknown_destination() {
    let temp = TempDir::new();
    let store = temp.store();
    init_store(&store);
    let vocab = json_id(&run(&store, &["vocab", "add", "task"]));
    assert_ok(&run(&store, &["vocab", "add", "depends_on"]));
    let src = json_id(&run(&store, &["node", "create", "--kind", "task"]));
    assert_ok(&run(&store, &["node", "retire", &src.to_string()]));
    assert_actual(
        &run(
            &store,
            &[
                "edge",
                "record",
                &src.to_string(),
                &vocab.to_string(),
                "depends_on",
            ],
        ),
        3,
        "endpointUnknown",
        Some("vocab"),
    );
    assert_actual(
        &run(
            &store,
            &["edge", "record", &src.to_string(), "999", "depends_on"],
        ),
        3,
        "endpointUnknown",
        None,
    );
}

#[test]
fn edge_label_endpoint_retired_reports_retired_node() {
    let temp = TempDir::new();
    let store = temp.store();
    let ids = seed_typed(&store);
    assert_ok(&run(&store, &["claim", "retire", &ids.claim.to_string()]));
    assert_ok(&run(&store, &["node", "retire", &ids.other.to_string()]));
    assert_actual(
        &run(
            &store,
            &["edge", "label", &ids.edge.to_string(), "depends_on"],
        ),
        5,
        "endpointRetired",
        Some("retiredNode"),
    );
}
