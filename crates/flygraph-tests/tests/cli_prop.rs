use flygraph_store::log_path;
use flygraph_tests::oracle::{self, ClaimRow, ClaimStatus, EdgeView, EntityType, NodeView, Opened};
use proptest::prelude::*;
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
            std::env::temp_dir().join(format!("flygraph-cli-prop-{}-{}", std::process::id(), id));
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

struct GraphSeed {
    nodes: Vec<u64>,
    edges: Vec<u64>,
    claims: Vec<u64>,
    vocab: u64,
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
    run_now(dir, "10", args)
}

fn run_wall(dir: &Path, args: &[&str]) -> Output {
    let mut command = Command::new(flygraph_bin());
    command.arg("--dir").arg(dir);
    command.args(args);
    command.env_remove("FLYGRAPH_NOW");
    match command.output() {
        Ok(output) => output,
        Err(_) => panic!("spawn {}", flygraph_bin().display()),
    }
}

fn run_now(dir: &Path, now: &str, args: &[&str]) -> Output {
    let mut command = Command::new(flygraph_bin());
    command.arg("--dir").arg(dir);
    command.args(args);
    command.env("FLYGRAPH_NOW", now);
    match command.output() {
        Ok(output) => output,
        Err(_) => panic!("spawn {}", flygraph_bin().display()),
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
    if let Some(mut pipe) = child.stdin.take() {
        let _ = pipe.write_all(stdin.as_bytes());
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

fn ok(dir: &Path, args: &[&str]) -> String {
    let output = run(dir, args);
    if output.status.code() != Some(0) {
        panic!("exit {:?} {}", output.status.code(), stderr_text(&output));
    }
    stdout_text(&output)
}

fn json_id(text: &str) -> u64 {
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

fn oracle_state(dir: &Path) -> oracle::Store {
    let bytes = match fs::read(log_path(dir)) {
        Ok(bytes) => bytes,
        Err(_) => panic!("read log"),
    };
    let opened = match oracle::open_file(&bytes) {
        Ok(opened) => opened,
        Err(_) => panic!("open file"),
    };
    match opened {
        Opened::Ready { batches, .. } => replay_ready(&batches),
        Opened::Halted { .. } => panic!("halted"),
    }
}

fn replay_ready(batches: &[Vec<oracle::LogEvent>]) -> oracle::Store {
    let events = oracle::flatten_batches(batches);
    let outcome = oracle::replay(&events);
    match outcome.state {
        Some(state) => state,
        None => panic!("oracle state"),
    }
}

fn view_state(dir: &Path, as_of: Option<u64>) -> oracle::Store {
    let state = oracle_state(dir);
    match as_of {
        Some(id) => oracle::as_of(&state, id),
        None => state,
    }
}

fn view_ts(state: &oracle::Store, now: i64, _as_of: Option<u64>) -> i64 {
    oracle::effective_time(state, now)
}

fn escape(text: &str) -> String {
    let mut out = String::from("\"");
    for ch in text.chars() {
        push_escaped(&mut out, ch);
    }
    out.push('"');
    out
}

fn push_escaped(out: &mut String, ch: char) {
    match ch {
        '"' => out.push_str("\\\""),
        '\\' => out.push_str("\\\\"),
        '\u{08}' => out.push_str("\\b"),
        '\u{0C}' => out.push_str("\\f"),
        '\n' => out.push_str("\\n"),
        '\r' => out.push_str("\\r"),
        '\t' => out.push_str("\\t"),
        c if c.is_control() => push_hex(out, c),
        c => out.push(c),
    }
}

fn push_hex(out: &mut String, ch: char) {
    out.push_str("\\u");
    let code = ch as u32;
    push_nibble(out, (code >> 12) & 0xF);
    push_nibble(out, (code >> 8) & 0xF);
    push_nibble(out, (code >> 4) & 0xF);
    push_nibble(out, code & 0xF);
}

fn push_nibble(out: &mut String, value: u32) {
    let digit = match value {
        0..=9 => b'0' + value as u8,
        _ => b'a' + (value as u8 - 10),
    };
    out.push(digit as char);
}

fn object(fields: &[(&str, String)]) -> String {
    let mut out = String::from("{");
    for (index, (key, value)) in fields.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&escape(key));
        out.push(':');
        out.push_str(value);
    }
    out.push('}');
    out
}

fn array(items: &[String]) -> String {
    let mut out = String::from("[");
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(item);
    }
    out.push(']');
    out
}

fn opt_string(value: &Option<String>) -> String {
    match value {
        Some(text) => escape(text),
        None => String::from("null"),
    }
}

fn string_list(items: &[String]) -> String {
    let encoded: Vec<String> = items.iter().map(|item| escape(item)).collect();
    array(&encoded)
}

fn bool_text(value: bool) -> String {
    if value {
        String::from("true")
    } else {
        String::from("false")
    }
}

fn kinds_json_array(kinds: &[(String, Option<String>)]) -> String {
    let items: Vec<String> = kinds
        .iter()
        .map(|(kind, value)| object(&[("kind", escape(kind)), ("value", opt_string(value))]))
        .collect();
    array(&items)
}

fn node_json(view: &NodeView) -> String {
    object(&[
        ("node", view.node.to_string()),
        ("key", opt_string(&view.key)),
        ("kinds", kinds_json_array(&view.kinds)),
    ])
}

fn list_json(
    key: &'static str,
    items: String,
    total: Option<u64>,
    truncated: Option<bool>,
    unknown: &[String],
) -> String {
    let mut fields = vec![("ok", String::from("true")), (key, items)];
    if let Some(total) = total {
        fields.push(("total", total.to_string()));
    }
    if let Some(truncated) = truncated {
        fields.push(("truncated", bool_text(truncated)));
    }
    if !unknown.is_empty() {
        fields.push(("unknownKinds", string_list(unknown)));
    }
    object(&fields)
}

fn nodes_json(
    nodes: &[NodeView],
    total: Option<u64>,
    truncated: Option<bool>,
    unknown: &[String],
) -> String {
    let items: Vec<String> = nodes.iter().map(node_json).collect();
    list_json("nodes", array(&items), total, truncated, unknown)
}

fn ids_json(
    ids: &[u64],
    total: Option<u64>,
    truncated: Option<bool>,
    unknown: &[String],
) -> String {
    let items: Vec<String> = ids.iter().map(|id| id.to_string()).collect();
    list_json("ids", array(&items), total, truncated, unknown)
}

fn node_key_json(state: &oracle::Store, node: u64) -> String {
    match oracle::node_view(state, node) {
        Some(view) => opt_string(&view.key),
        None => String::from("null"),
    }
}

fn edge_json(state: &oracle::Store, view: &EdgeView) -> String {
    object(&[
        ("edge", view.edge.to_string()),
        ("src", view.src.to_string()),
        ("dst", view.dst.to_string()),
        ("kind", escape(&view.kind)),
        ("srcKey", node_key_json(state, view.src)),
        ("dstKey", node_key_json(state, view.dst)),
    ])
}

fn edges_json(state: &oracle::Store, edges: &[EdgeView], unknown: &[String]) -> String {
    edges_json_window(state, edges, None, None, unknown)
}

fn edges_json_window(
    state: &oracle::Store,
    edges: &[EdgeView],
    total: Option<u64>,
    truncated: Option<bool>,
    unknown: &[String],
) -> String {
    let items: Vec<String> = edges.iter().map(|view| edge_json(state, view)).collect();
    list_json("edges", array(&items), total, truncated, unknown)
}

fn claim_status(status: ClaimStatus) -> &'static str {
    match status {
        ClaimStatus::Leased => "leased",
        ClaimStatus::Retired => "retired",
    }
}

fn claim_json(row: &ClaimRow) -> String {
    object(&[
        ("eventId", row.event_id.to_string()),
        ("claim", row.claim.to_string()),
        ("node", row.node.to_string()),
        ("holder", escape(&row.holder)),
        ("status", escape(claim_status(row.status))),
        ("expiresAt", row.expires_at.to_string()),
    ])
}

fn claims_json(claims: &[ClaimRow], unknown: &[String]) -> String {
    let items: Vec<String> = claims.iter().map(claim_json).collect();
    let mut fields = vec![("ok", String::from("true")), ("claims", array(&items))];
    if !unknown.is_empty() {
        fields.push(("unknownKinds", string_list(unknown)));
    }
    object(&fields)
}

fn kinds_json(kinds: &[String]) -> String {
    object(&[("ok", String::from("true")), ("kinds", string_list(kinds))])
}

fn node_get_json(view: &NodeView) -> String {
    object(&[
        ("ok", String::from("true")),
        ("node", view.node.to_string()),
        ("key", opt_string(&view.key)),
        ("kinds", kinds_json_array(&view.kinds)),
    ])
}

fn observed_status(row: &ClaimRow, ts: i64) -> &'static str {
    match row.status {
        ClaimStatus::Retired => "retired",
        ClaimStatus::Leased if ts < row.expires_at => "leased",
        ClaimStatus::Leased => "expired",
    }
}

fn claim_get_json(row: &ClaimRow, ts: i64) -> String {
    object(&[
        ("ok", String::from("true")),
        ("eventId", row.event_id.to_string()),
        ("claim", row.claim.to_string()),
        ("node", row.node.to_string()),
        ("holder", escape(&row.holder)),
        ("status", escape(observed_status(row, ts))),
        ("expiresAt", row.expires_at.to_string()),
    ])
}

fn entity_json(id: u64, kind: &str) -> String {
    object(&[
        ("ok", String::from("true")),
        ("id", id.to_string()),
        ("type", escape(kind)),
    ])
}

fn batch_json(ids: &[u64]) -> String {
    let items: Vec<String> = ids.iter().map(|id| id.to_string()).collect();
    object(&[
        ("ok", String::from("true")),
        ("ids", array(&items)),
        ("repairs", String::from("[]")),
    ])
}

fn json_line(body: &str) -> String {
    let mut out = String::from(body);
    out.push('\n');
    out
}

fn text_line(body: &str) -> String {
    let mut out = String::from(body);
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn rich_list_value() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::from("plain")),
        Just(String::from("end\n")),
        Just(String::from("mid\ndle")),
        Just(String::from("q\"b\\")),
        Just(String::from("tab\there")),
        Just(String::from("\u{7}bell")),
        Just(String::from("é優先😀")),
        "[a-z]{0,6}",
    ]
}

fn text_node(view: &NodeView) -> String {
    let kinds = view
        .kinds
        .iter()
        .map(|(kind, value)| match value {
            Some(text) => format!("{kind}={text}"),
            None => kind.clone(),
        })
        .collect::<Vec<_>>()
        .join(",");
    match &view.key {
        Some(key) => format!("{} {} {}", view.node, key, kinds),
        None => format!("{} {}", view.node, kinds),
    }
}

fn text_nodes(nodes: &[NodeView]) -> String {
    nodes.iter().map(text_node).collect::<Vec<_>>().join("\n")
}

fn text_ids(ids: &[u64]) -> String {
    ids.iter()
        .map(|id| id.to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

fn text_key(state: &oracle::Store, node: u64) -> String {
    match oracle::node_view(state, node).and_then(|view| view.key) {
        Some(key) => key,
        None => String::from("-"),
    }
}

fn text_edges(state: &oracle::Store, edges: &[EdgeView]) -> String {
    edges
        .iter()
        .map(|view| {
            format!(
                "{} {} {} {} {} {}",
                view.edge,
                view.src,
                view.dst,
                view.kind,
                text_key(state, view.src),
                text_key(state, view.dst)
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn text_claims(claims: &[ClaimRow]) -> String {
    claims
        .iter()
        .map(|row| {
            format!(
                "{} {} {} {} {}",
                row.claim,
                row.node,
                row.holder,
                claim_status(row.status),
                row.expires_at
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn window_edges(
    edges: Vec<EdgeView>,
    limit: Option<usize>,
    tail: Option<usize>,
) -> (Vec<EdgeView>, Option<u64>, Option<bool>) {
    let total = edges.len() as u64;
    if let Some(count) = limit {
        let truncated = edges.len() > count;
        return (
            edges.into_iter().take(count).collect(),
            Some(total),
            Some(truncated),
        );
    }
    if let Some(count) = tail {
        let truncated = edges.len() > count;
        let skip = edges.len().saturating_sub(count);
        return (
            edges.into_iter().skip(skip).collect(),
            Some(total),
            Some(truncated),
        );
    }
    (edges, None, None)
}

fn window_nodes(
    nodes: Vec<NodeView>,
    limit: Option<usize>,
    tail: Option<usize>,
) -> (Vec<NodeView>, Option<u64>, Option<bool>) {
    let total = nodes.len() as u64;
    if let Some(count) = limit {
        let truncated = nodes.len() > count;
        return (
            nodes.into_iter().take(count).collect(),
            Some(total),
            Some(truncated),
        );
    }
    if let Some(count) = tail {
        let truncated = nodes.len() > count;
        let skip = nodes.len().saturating_sub(count);
        return (
            nodes.into_iter().skip(skip).collect(),
            Some(total),
            Some(truncated),
        );
    }
    (nodes, None, None)
}

fn entity_name(kind: EntityType) -> &'static str {
    match kind {
        EntityType::Genesis => "genesis",
        EntityType::Vocab => "vocab",
        EntityType::RetiredVocab => "retiredVocab",
        EntityType::Node => "node",
        EntityType::RetiredNode => "retiredNode",
        EntityType::Edge => "edge",
        EntityType::RetiredEdge => "retiredEdge",
        EntityType::Claim => "claim",
        EntityType::RetiredClaim => "retiredClaim",
        EntityType::Event => "event",
        EntityType::Unknown => "unknown",
    }
}

fn not_found_json(kind: &str, id: u64, actual: Option<&str>) -> String {
    let mut message = format!("notFound {kind} {id}");
    if let Some(actual) = actual {
        message = format!("{message} actualType {actual}");
    }
    let mut fields = vec![
        ("ok", String::from("false")),
        ("category", escape("notFound")),
        ("code", escape("notFound")),
        ("exit", String::from("3")),
        ("message", escape(&message)),
        ("kind", escape(kind)),
        ("id", id.to_string()),
    ];
    if let Some(actual) = actual {
        fields.push(("actualType", escape(actual)));
    }
    json_line(&object(&fields))
}

fn strict_json(unknown: &[String]) -> String {
    json_line(&object(&[
        ("ok", String::from("false")),
        ("category", escape("notFound")),
        ("code", escape("notFound")),
        ("exit", String::from("3")),
        ("message", escape("notFound unknownKinds")),
        ("unknownKinds", string_list(unknown)),
    ]))
}

fn reject_json(code: &str, actual: &str) -> String {
    let message = format!("{code} actualType {actual}");
    json_line(&object(&[
        ("ok", String::from("false")),
        ("category", escape("notFound")),
        ("code", escape(code)),
        ("exit", String::from("3")),
        ("message", escape(&message)),
        ("reason", escape("rejected")),
        ("reject", escape(code)),
        ("actualType", escape(actual)),
        ("repairs", String::from("[]")),
    ]))
}

fn usage_json(code: &str, message: &str) -> String {
    json_line(&object(&[
        ("ok", String::from("false")),
        ("category", escape("invalidInput")),
        ("code", escape(code)),
        ("exit", String::from("2")),
        ("message", escape(message)),
        ("repairs", String::from("[]")),
    ]))
}

fn claim_has_kind(state: &oracle::Store, node: u64, kinds: &[String]) -> bool {
    match oracle::node_view(state, node) {
        Some(view) => kinds
            .iter()
            .any(|kind| view.kinds.iter().any(|pair| pair.0 == *kind)),
        None => false,
    }
}

fn filtered_claims(
    state: &oracle::Store,
    ts: i64,
    node: Option<u64>,
    kinds: &[String],
) -> Vec<ClaimRow> {
    let mut claims = oracle::claims_filtered(state, ts, node);
    if !kinds.is_empty() {
        claims.retain(|row| claim_has_kind(state, row.node, kinds));
    }
    claims
}

fn live_lookup(kind: &str, actual: EntityType) -> bool {
    matches!(
        (kind, actual),
        ("node", EntityType::Node) | ("edge", EntityType::Edge) | ("claim", EntityType::Claim)
    )
}

fn latest_claim(state: &oracle::Store, claim: u64) -> ClaimRow {
    match state.claims.iter().rev().find(|row| row.claim == claim) {
        Some(row) => row.clone(),
        None => panic!("claim {claim}"),
    }
}

fn seed_vocab(store: &Path) -> u64 {
    if run(store, &["init"]).status.code() != Some(0) {
        panic!("init");
    }
    let vocab = json_id(&ok(store, &["vocab", "add", "task"]));
    for kind in ["done", "depends", "knows"] {
        if run(store, &["vocab", "add", kind]).status.code() != Some(0) {
            panic!("vocab {kind}");
        }
    }
    vocab
}

fn seed_nodes(store: &Path, node_count: usize) -> Vec<u64> {
    let mut nodes = Vec::new();
    let mut index = 0usize;
    while index < node_count {
        let key = format!("k{index}");
        let value = format!("v{index}");
        let kind = if index.is_multiple_of(2) {
            "task"
        } else {
            "done"
        };
        let created = ok(
            store,
            &[
                "node", "create", "--key", &key, "--kind", kind, "--value", &value,
            ],
        );
        nodes.push(json_id(&created));
        index += 1;
    }
    nodes
}

fn seed_edges(store: &Path, nodes: &[u64], edge_count: usize) -> Vec<u64> {
    let mut edges = Vec::new();
    let mut index = 0usize;
    while index < edge_count && nodes.len() >= 2 {
        let src = nodes[index % nodes.len()];
        let dst = nodes[(index + 1) % nodes.len()];
        let kind = if index.is_multiple_of(2) {
            "depends"
        } else {
            "knows"
        };
        let recorded = ok(
            store,
            &["edge", "record", &src.to_string(), &dst.to_string(), kind],
        );
        edges.push(json_id(&recorded));
        index += 1;
    }
    edges
}

fn seed_claims(store: &Path, nodes: &[u64], claim_count: usize) -> Vec<u64> {
    let mut claims = Vec::new();
    let mut index = 0usize;
    while index < claim_count && !nodes.is_empty() {
        let node = nodes[index % nodes.len()];
        let holder = format!("h{index}");
        let acquired = ok(
            store,
            &[
                "claim",
                "acquire",
                &node.to_string(),
                &holder,
                "--expires-at",
                "50",
            ],
        );
        claims.push(json_id(&acquired));
        index += 1;
    }
    claims
}

fn seed_graph(
    store: &Path,
    node_count: usize,
    edge_count: usize,
    claim_count: usize,
    retire_last: bool,
) -> GraphSeed {
    let vocab = seed_vocab(store);
    let nodes = seed_nodes(store, node_count);
    let edges = seed_edges(store, &nodes, edge_count);
    let claims = seed_claims(store, &nodes, claim_count);
    if retire_last && nodes.len() > 1 && claim_count == 0 {
        let last = nodes[nodes.len() - 1];
        if run(store, &["node", "retire", &last.to_string()])
            .status
            .code()
            != Some(0)
        {
            panic!("retire");
        }
    }
    GraphSeed {
        nodes,
        edges,
        claims,
        vocab,
    }
}

fn assert_stdout(output: &Output, expected: &str) {
    if output.status.code() != Some(0) {
        panic!("exit {:?} {}", output.status.code(), stderr_text(output));
    }
    let got = stdout_text(output);
    if got != expected {
        panic!("stdout {got} expected {expected}");
    }
}

fn assert_nodes(dir: &Path, args: &[&str], nodes: &[NodeView], unknown: &[String]) {
    assert_stdout(
        &run(dir, args),
        &json_line(&nodes_json(nodes, None, None, unknown)),
    );
    let mut text_args = vec!["--format", "text"];
    text_args.extend_from_slice(args);
    assert_stdout(&run(dir, &text_args), &text_line(&text_nodes(nodes)));
}

fn assert_windowed(
    dir: &Path,
    args: &[&str],
    nodes: &[NodeView],
    total: u64,
    truncated: bool,
    ids_only: bool,
) {
    if ids_only {
        let ids: Vec<u64> = nodes.iter().map(|view| view.node).collect();
        assert_stdout(
            &run(dir, args),
            &json_line(&ids_json(&ids, Some(total), Some(truncated), &[])),
        );
        let mut text_args = vec!["--format", "text"];
        text_args.extend_from_slice(args);
        assert_stdout(&run(dir, &text_args), &text_line(&text_ids(&ids)));
        return;
    }
    assert_stdout(
        &run(dir, args),
        &json_line(&nodes_json(nodes, Some(total), Some(truncated), &[])),
    );
}

fn assert_windowed_edges(
    dir: &Path,
    state: &oracle::Store,
    args: &[&str],
    edges: &[EdgeView],
    total: u64,
    truncated: bool,
    ids_only: bool,
) {
    if ids_only {
        let ids: Vec<u64> = edges.iter().map(|view| view.edge).collect();
        assert_stdout(
            &run(dir, args),
            &json_line(&ids_json(&ids, Some(total), Some(truncated), &[])),
        );
        let mut text_args = vec!["--format", "text"];
        text_args.extend_from_slice(args);
        assert_stdout(&run(dir, &text_args), &text_line(&text_ids(&ids)));
        return;
    }
    assert_stdout(
        &run(dir, args),
        &json_line(&edges_json_window(
            state,
            edges,
            Some(total),
            Some(truncated),
            &[],
        )),
    );
}

fn event_ids(text: &str) -> Vec<u64> {
    let mut ids = Vec::new();
    let mut rest = text;
    while let Some(index) = rest.find("\"id\":") {
        rest = &rest[index + 5..];
        let end = rest
            .find(|ch: char| !ch.is_ascii_digit())
            .unwrap_or(rest.len());
        if let Ok(id) = rest[..end].parse::<u64>() {
            ids.push(id);
        }
        rest = &rest[end..];
    }
    ids
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn vocab_add_list_roundtrip(count in 1usize..6) {
        let temp = TempDir::new();
        let store = temp.store();
        prop_assert_eq!(run(&store, &["init"]).status.code(), Some(0));
        let mut index = 0usize;
        while index < count {
            let kind = format!("k{index}");
            prop_assert_eq!(run(&store, &["vocab", "add", &kind]).status.code(), Some(0));
            index += 1;
        }
        let state = oracle_state(&store);
        let kinds = oracle::kinds_of(&state);
        prop_assert_eq!(kinds.len(), count);
        prop_assert_eq!(ok(&store, &["vocab", "list"]), json_line(&kinds_json(&kinds)));
        prop_assert_eq!(
            ok(&store, &["--format", "text", "vocab", "list"]),
            text_line(&kinds.join("\n"))
        );
        let status = ok(&store, &["status"]);
        let last = 1 + count as u64;
        let needle = format!("\"lastId\":{last}");
        prop_assert!(status.contains(&needle));
        prop_assert_eq!(state.last_id(), last);
    }

    #[test]
    fn streamed_list_bytes_match_legacy_renderer(
        values in prop::collection::vec(rich_list_value(), 1..4)
    ) {
        let temp = TempDir::new();
        let store = temp.store();
        prop_assert_eq!(run(&store, &["init"]).status.code(), Some(0));
        prop_assert_eq!(run(&store, &["vocab", "add", "task"]).status.code(), Some(0));
        for value in &values {
            let created = run(
                &store,
                &["node", "create", "--kind", "task", "--value", value],
            );
            prop_assert_eq!(created.status.code(), Some(0));
        }
        let state = oracle_state(&store);
        let nodes = oracle::active_nodes(&state);
        prop_assert_eq!(nodes.len(), values.len());
        assert_nodes(&store, &["node", "list"], &nodes, &[]);
        assert_nodes(&store, &["node", "ready"], &nodes, &[]);
        assert_nodes(&store, &["node", "unclaimed"], &nodes, &[]);
        let events_ok = ok(&store, &["event", "list"]);
        prop_assert!(events_ok.ends_with('\n'));
        let text = ok(&store, &["--format", "text", "node", "list"]);
        prop_assert_eq!(text, text_line(&text_nodes(&nodes)));
    }

    #[test]
    fn node_record_list_matches_oracle(count in 1usize..6) {
        let temp = TempDir::new();
        let store = temp.store();
        prop_assert_eq!(run(&store, &["init"]).status.code(), Some(0));
        prop_assert_eq!(run(&store, &["vocab", "add", "person"]).status.code(), Some(0));
        let mut index = 0usize;
        while index < count {
            let value = format!("v{index}");
            let recorded = run(&store, &["node", "create", "--kind", "person", "--value", &value]);
            prop_assert_eq!(recorded.status.code(), Some(0));
            index += 1;
        }
        let state = oracle_state(&store);
        let nodes = oracle::active_nodes(&state);
        prop_assert_eq!(nodes.len(), count);
        assert_nodes(&store, &["node", "list"], &nodes, &[]);
        for view in &nodes {
            let got = ok(&store, &["node", "get", &view.node.to_string()]);
            prop_assert_eq!(got, json_line(&node_get_json(view)));
        }
    }

    #[test]
    fn edge_claim_commands_match_oracle(holders in 1usize..4) {
        let temp = TempDir::new();
        let store = temp.store();
        prop_assert_eq!(run(&store, &["init"]).status.code(), Some(0));
        prop_assert_eq!(run(&store, &["vocab", "add", "person"]).status.code(), Some(0));
        prop_assert_eq!(run(&store, &["vocab", "add", "knows"]).status.code(), Some(0));
        let left = json_id(&ok(&store, &["node", "create", "--kind", "person"]));
        let right = json_id(&ok(&store, &["node", "create", "--kind", "person"]));
        let edge = json_id(&ok(
            &store,
            &[
                "edge",
                "record",
                &left.to_string(),
                &right.to_string(),
                "knows",
            ],
        ));
        let mut index = 0usize;
        let mut last_claim = 0u64;
        while index < holders {
            if last_claim != 0 {
                let retired = run(&store, &["claim", "retire", &last_claim.to_string()]);
                prop_assert_eq!(retired.status.code(), Some(0));
            }
            let holder = format!("h{index}");
            last_claim = json_id(&ok(
                &store,
                &[
                    "claim",
                    "acquire",
                    &left.to_string(),
                    &holder,
                    "--expires-at",
                    "50",
                ],
            ));
            index += 1;
        }
        let state = oracle_state(&store);
        let oracle_edges = oracle::active_edges(&state);
        let oracle_claims = oracle::active_claims(&state, 10);
        prop_assert_eq!(oracle_edges.len(), 1);
        prop_assert_eq!(oracle_edges[0].edge, edge);
        prop_assert_eq!(oracle_claims.len(), 1);
        prop_assert_eq!(oracle_claims[0].claim, last_claim);
        prop_assert_eq!(
            ok(&store, &["edge", "list"]),
            json_line(&edges_json(&state, &oracle_edges, &[]))
        );
        prop_assert_eq!(
            ok(&store, &["--format", "text", "edge", "list"]),
            text_line(&text_edges(&state, &oracle_edges))
        );
        prop_assert_eq!(
            ok(&store, &["claim", "list"]),
            json_line(&claims_json(&oracle_claims, &[]))
        );
        prop_assert_eq!(
            ok(&store, &["--format", "text", "claim", "list"]),
            text_line(&text_claims(&oracle_claims))
        );
    }

    #[test]
    fn generated_reads_match_oracle(
        node_count in 3usize..8,
        edge_count in 0usize..5,
        claim_count in 0usize..3,
        retire_last in 0usize..2,
        as_of_shift in 0usize..2,
    ) {
        let temp = TempDir::new();
        let store = temp.store();
        let seed = seed_graph(&store, node_count, edge_count, claim_count, retire_last == 1);
        let live = oracle_state(&store);
        let as_of = if as_of_shift == 1 {
            Some(live.last_id().saturating_sub(1).max(1))
        } else {
            None
        };
        let state = view_state(&store, as_of);
        let ts = view_ts(&state, 10, as_of);
        let as_of_text = as_of.map(|id| id.to_string());
        let mut prefix: Vec<&str> = Vec::new();
        if let Some(text) = as_of_text.as_deref() {
            prefix.push("--as-of");
            prefix.push(text);
        }
        let listed = oracle::nodes_filtered(&state, &[], &[], &[], None, None);
        let mut list_args = prefix.clone();
        list_args.extend_from_slice(&["node", "list"]);
        assert_nodes(&store, &list_args, &listed, &[]);
        let kinded = oracle::nodes_filtered(
            &state,
            &[],
            &["task".to_string()],
            &[],
            None,
            None,
        );
        let mut kind_args = prefix.clone();
        kind_args.extend_from_slice(&["node", "list", "--kind", "task"]);
        assert_nodes(&store, &kind_args, &kinded, &[]);
        let excluded = oracle::nodes_filtered(
            &state,
            &[],
            &[],
            &["done".to_string()],
            None,
            None,
        );
        let mut exclude_args = prefix.clone();
        exclude_args.extend_from_slice(&["node", "list", "--exclude-kind", "done"]);
        assert_nodes(&store, &exclude_args, &excluded, &[]);
        let kind_excluded = oracle::nodes_filtered(
            &state,
            &[],
            &["task".to_string()],
            &["done".to_string()],
            None,
            None,
        );
        let mut kind_exclude_args = prefix.clone();
        kind_exclude_args.extend_from_slice(&[
            "node",
            "list",
            "--kind",
            "task",
            "--exclude-kind",
            "done",
        ]);
        assert_nodes(&store, &kind_exclude_args, &kind_excluded, &[]);
        let all_of = oracle::nodes_filtered(
            &state,
            &["task".to_string()],
            &[],
            &[],
            None,
            None,
        );
        let mut all_args = prefix.clone();
        all_args.extend_from_slice(&["node", "list", "--all-of", "task"]);
        assert_nodes(&store, &all_args, &all_of, &[]);
        let ready_all = oracle::ready_filtered(
            &state,
            ts,
            &[],
            &[],
            &["task".to_string()],
            &[],
            &[],
        );
        let mut ready_all_args = prefix.clone();
        ready_all_args.extend_from_slice(&["node", "ready", "--all-of", "task"]);
        assert_nodes(&store, &ready_all_args, &ready_all, &[]);
        let valued = oracle::nodes_filtered(
            &state,
            &[],
            &[],
            &[],
            Some(String::from("task")),
            Some(String::from("v0")),
        );
        let mut value_args = prefix.clone();
        value_args.extend_from_slice(&["node", "list", "--value", "v0", "--value-kind", "task"]);
        assert_nodes(&store, &value_args, &valued, &[]);
        if let Some(view) = oracle::node_by_key(&state, "k0") {
            let mut key_args = prefix.clone();
            key_args.extend_from_slice(&["node", "get", "--key", "k0"]);
            assert_stdout(&run(&store, &key_args), &json_line(&node_get_json(&view)));
            let mut list_key = prefix.clone();
            list_key.extend_from_slice(&["node", "list", "--key", "k0"]);
            assert_nodes(&store, &list_key, std::slice::from_ref(&view), &[]);
        }
        let ready = oracle::ready_filtered(&state, ts, &[], &[], &[], &[], &[]);
        let mut ready_args = prefix.clone();
        ready_args.extend_from_slice(&["node", "ready"]);
        assert_nodes(&store, &ready_args, &ready, &[]);
        let ready_done = oracle::ready_filtered(
            &state,
            ts,
            &["depends".to_string()],
            &["done".to_string()],
            &[],
            &[],
            &[],
        );
        let mut done_args = prefix.clone();
        done_args.extend_from_slice(&[
            "node",
            "ready",
            "--depends-on",
            "depends",
            "--done-kind",
            "done",
        ]);
        assert_nodes(&store, &done_args, &ready_done, &[]);
        let ready_excluded = oracle::ready_filtered(
            &state,
            ts,
            &[],
            &[],
            &[],
            &[],
            &["done".to_string()],
        );
        let mut ready_exclude_args = prefix.clone();
        ready_exclude_args.extend_from_slice(&["node", "ready", "--exclude-kind", "done"]);
        assert_nodes(&store, &ready_exclude_args, &ready_excluded, &[]);
        let unclaimed = oracle::unclaimed_filtered(&state, ts, &[], &[], &[]);
        let mut unclaimed_args = prefix.clone();
        unclaimed_args.extend_from_slice(&["node", "unclaimed"]);
        assert_nodes(&store, &unclaimed_args, &unclaimed, &[]);
        let unclaimed_excluded = oracle::unclaimed_filtered(
            &state,
            ts,
            &[],
            &[],
            &["done".to_string()],
        );
        let mut unclaimed_exclude_args = prefix.clone();
        unclaimed_exclude_args.extend_from_slice(&["node", "unclaimed", "--exclude-kind", "done"]);
        assert_nodes(&store, &unclaimed_exclude_args, &unclaimed_excluded, &[]);
        let edges = oracle::edges_filtered(&state, Some(String::from("depends")), None, None);
        let mut edge_args = prefix.clone();
        edge_args.extend_from_slice(&["edge", "list", "--kind", "depends"]);
        assert_stdout(
            &run(&store, &edge_args),
            &json_line(&edges_json(&state, &edges, &[])),
        );
        if let Some(src) = seed.nodes.first() {
            let src_edges = oracle::edges_filtered(&state, None, Some(*src), None);
            let src_text = src.to_string();
            let mut src_args = prefix.clone();
            src_args.extend_from_slice(&["edge", "list", "--src", &src_text]);
            assert_stdout(
                &run(&store, &src_args),
                &json_line(&edges_json(&state, &src_edges, &[])),
            );
        }
        let claims = filtered_claims(&state, ts, seed.nodes.first().copied(), &[]);
        if let Some(node) = seed.nodes.first() {
            let node_text = node.to_string();
            let mut claim_args = prefix.clone();
            claim_args.extend_from_slice(&["claim", "list", "--node", &node_text]);
            assert_stdout(
                &run(&store, &claim_args),
                &json_line(&claims_json(&claims, &[])),
            );
        }
        let unknown = oracle::unknown_kinds(&state, &["missing".to_string(), "ghost".to_string()]);
        let mut unknown_args = prefix.clone();
        unknown_args.extend_from_slice(&["node", "list", "--kind", "missing", "--kind", "ghost"]);
        assert_nodes(
            &store,
            &unknown_args,
            &oracle::nodes_filtered(
                &state,
                &[],
                &["missing".to_string(), "ghost".to_string()],
                &[],
                None,
                None,
            ),
            &unknown,
        );
        let mut claim_unknown = prefix.clone();
        claim_unknown.extend_from_slice(&["claim", "list", "--kind", "missing"]);
        let claim_rows = filtered_claims(&state, ts, None, &["missing".to_string()]);
        let claim_unknown_kinds = oracle::unknown_kinds(&state, &["missing".to_string()]);
        assert_stdout(
            &run(&store, &claim_unknown),
            &json_line(&claims_json(&claim_rows, &claim_unknown_kinds)),
        );
        let mut strict_args = prefix.clone();
        strict_args.extend_from_slice(&["node", "ready", "--kind", "missing", "--strict"]);
        let strict = run(&store, &strict_args);
        prop_assert_eq!(strict.status.code(), Some(3));
        prop_assert_eq!(stderr_text(&strict), strict_json(&claim_unknown_kinds));
        let unknown_cmd = ok(&store, &["unknown-kinds", "--kind", "missing", "--kind", "task"]);
        prop_assert_eq!(unknown_cmd, json_line(&kinds_json(&claim_unknown_kinds)));
        if let Some(id) = seed.nodes.first() {
            let entity = ok(&store, &["entity", &id.to_string()]);
            prop_assert_eq!(
                entity,
                json_line(&entity_json(*id, entity_name(oracle::entity_type(&live, *id))))
            );
        }
        let _ = seed.edges;
        let _ = seed.claims;
        let _ = seed.vocab;
    }

    #[test]
    fn windowing_matches_oracle(node_count in 3usize..8, limit in 1usize..4, tail in 1usize..4) {
        let temp = TempDir::new();
        let store = temp.store();
        seed_graph(&store, node_count, 0, 0, false);
        let state = oracle_state(&store);
        let listed = oracle::nodes_filtered(&state, &[], &[], &[], None, None);
        let (limited, total, truncated) = window_nodes(listed.clone(), Some(limit), None);
        let limit_text = limit.to_string();
        assert_windowed(
            &store,
            &["node", "list", "--limit", &limit_text],
            &limited,
            total.unwrap_or(0),
            truncated.unwrap_or(false),
            false,
        );
        let (tailed, tail_total, tail_truncated) = window_nodes(listed.clone(), None, Some(tail));
        let tail_text = tail.to_string();
        assert_windowed(
            &store,
            &["node", "list", "--tail", &tail_text],
            &tailed,
            tail_total.unwrap_or(0),
            tail_truncated.unwrap_or(false),
            false,
        );
        assert_windowed(
            &store,
            &["node", "list", "--limit", &limit_text, "--ids-only"],
            &limited,
            total.unwrap_or(0),
            truncated.unwrap_or(false),
            true,
        );
        let ready = oracle::ready_filtered(&state, 10, &[], &[], &[], &[], &[]);
        let (ready_limited, ready_total, ready_truncated) =
            window_nodes(ready, Some(limit), None);
        assert_windowed(
            &store,
            &["node", "ready", "--limit", &limit_text],
            &ready_limited,
            ready_total.unwrap_or(0),
            ready_truncated.unwrap_or(false),
            false,
        );
        let unclaimed = oracle::unclaimed_filtered(&state, 10, &[], &[], &[]);
        let (unclaimed_limited, unclaimed_total, unclaimed_truncated) =
            window_nodes(unclaimed, Some(limit), None);
        assert_windowed(
            &store,
            &["node", "unclaimed", "--limit", &limit_text],
            &unclaimed_limited,
            unclaimed_total.unwrap_or(0),
            unclaimed_truncated.unwrap_or(false),
            false,
        );
    }

    #[test]
    fn edge_windowing_matches_oracle(
        node_count in 3usize..6,
        edge_count in 2usize..5,
        limit in 1usize..4,
        tail in 1usize..4,
    ) {
        let temp = TempDir::new();
        let store = temp.store();
        seed_graph(&store, node_count, edge_count, 0, false);
        let state = oracle_state(&store);
        let listed = oracle::edges_filtered(&state, None, None, None);
        let (limited, total, truncated) = window_edges(listed.clone(), Some(limit), None);
        let limit_text = limit.to_string();
        assert_windowed_edges(
            &store,
            &state,
            &["edge", "list", "--limit", &limit_text],
            &limited,
            total.unwrap_or(0),
            truncated.unwrap_or(false),
            false,
        );
        let (tailed, tail_total, tail_truncated) = window_edges(listed.clone(), None, Some(tail));
        let tail_text = tail.to_string();
        assert_windowed_edges(
            &store,
            &state,
            &["edge", "list", "--tail", &tail_text],
            &tailed,
            tail_total.unwrap_or(0),
            tail_truncated.unwrap_or(false),
            false,
        );
        assert_windowed_edges(
            &store,
            &state,
            &["edge", "list", "--limit", &limit_text, "--ids-only"],
            &limited,
            total.unwrap_or(0),
            truncated.unwrap_or(false),
            true,
        );
    }

    #[test]
    fn event_limit_reports_truncated(node_count in 2usize..5, limit in 1usize..4) {
        let temp = TempDir::new();
        let store = temp.store();
        seed_graph(&store, node_count, 1, 0, false);
        let unbounded = ok(&store, &["event", "list"]);
        prop_assert!(!unbounded.contains("\"truncated\":"));
        let ids = event_ids(&unbounded);
        let total = ids.len() as u64;
        let truncated = ids.len() > limit;
        let kept: Vec<u64> = ids.into_iter().take(limit).collect();
        let limit_text = limit.to_string();
        let limited = ok(&store, &["event", "list", "--limit", &limit_text]);
        prop_assert_eq!(event_ids(&limited), kept);
        let total_field = format!("\"total\":{total}");
        let truncated_field = format!("\"truncated\":{truncated}");
        prop_assert!(limited.contains(&total_field));
        prop_assert!(limited.contains(&truncated_field));
        let after = ok(
            &store,
            &["event", "list", "--after", "1", "--limit", &limit_text],
        );
        let after_ids = event_ids(&unbounded)
            .into_iter()
            .filter(|id| *id > 1)
            .collect::<Vec<_>>();
        let after_total = after_ids.len() as u64;
        let after_truncated = after_ids.len() > limit;
        let after_kept: Vec<u64> = after_ids.into_iter().take(limit).collect();
        prop_assert_eq!(event_ids(&after), after_kept);
        let after_total_field = format!("\"total\":{after_total}");
        let after_truncated_field = format!("\"truncated\":{after_truncated}");
        prop_assert!(after.contains(&after_total_field));
        prop_assert!(after.contains(&after_truncated_field));
    }

    #[test]
    fn ttl_ms_matches_oracle(ttl in 1u64..20) {
        let temp = TempDir::new();
        let store = temp.store();
        prop_assert_eq!(run(&store, &["init"]).status.code(), Some(0));
        prop_assert_eq!(run(&store, &["vocab", "add", "task"]).status.code(), Some(0));
        let node = json_id(&ok(&store, &["node", "create", "--kind", "task"]));
        let zero = run(
            &store,
            &["claim", "acquire", &node.to_string(), "holder", "--ttl-ms", "0"],
        );
        prop_assert_eq!(zero.status.code(), Some(2));
        prop_assert_eq!(stderr_text(&zero), usage_json("ttlMs", "0"));
        let negative = run(
            &store,
            &[
                "claim",
                "acquire",
                &node.to_string(),
                "holder",
                "--ttl-ms",
                "-1",
            ],
        );
        prop_assert_eq!(negative.status.code(), Some(2));
        prop_assert_eq!(stderr_text(&negative), usage_json("ttlMs", "-1"));
        let exclusive = run(
            &store,
            &[
                "claim",
                "acquire",
                &node.to_string(),
                "holder",
                "--expires-at",
                "50",
                "--ttl-ms",
                "5",
            ],
        );
        prop_assert_eq!(exclusive.status.code(), Some(2));
        prop_assert_eq!(
            stderr_text(&exclusive),
            usage_json("exclusiveFlag", "--expires-at --ttl-ms")
        );
        prop_assert_eq!(
            run_now(&store, "100", &["vocab", "add", "note"]).status.code(),
            Some(0)
        );
        let ttl_text = ttl.to_string();
        let acquired = run_now(
            &store,
            "10",
            &[
                "claim",
                "acquire",
                &node.to_string(),
                "holder",
                "--ttl-ms",
                &ttl_text,
            ],
        );
        prop_assert_eq!(acquired.status.code(), Some(0));
        let claim = json_id(&stdout_text(&acquired));
        let state = oracle_state(&store);
        let row = latest_claim(&state, claim);
        let expected = oracle::effective_time(&state, 10).saturating_add(ttl as i64);
        prop_assert_eq!(row.expires_at, expected);
        prop_assert_eq!(
            ok(&store, &["claim", "get", &claim.to_string()]),
            json_line(&claim_get_json(&row, 10))
        );
        let transferred = run_now(
            &store,
            "10",
            &[
                "claim",
                "transfer",
                &claim.to_string(),
                "next",
                "--ttl-ms",
                &ttl_text,
            ],
        );
        prop_assert_eq!(transferred.status.code(), Some(0));
        let moved = json_id(&stdout_text(&transferred));
        let after = oracle_state(&store);
        let moved_row = latest_claim(&after, moved);
        prop_assert_eq!(
            moved_row.expires_at,
            oracle::effective_time(&after, 10).saturating_add(ttl as i64)
        );
        let overflow = run_now(
            &store,
            "9223372036854775807",
            &[
                "claim",
                "transfer",
                &moved.to_string(),
                "later",
                "--ttl-ms",
                "1",
            ],
        );
        prop_assert_eq!(overflow.status.code(), Some(2));
        prop_assert_eq!(stderr_text(&overflow), usage_json("ttlMs", "1"));
    }

    #[test]
    fn actual_type_matrix_matches_oracle(retire in 0usize..2) {
        let temp = TempDir::new();
        let store = temp.store();
        let seed = seed_graph(&store, 2, 1, 1, false);
        if retire == 1 {
            prop_assert_eq!(
                run(&store, &["vocab", "retire", "knows"]).status.code(),
                Some(0)
            );
            if let Some(node) = seed.nodes.get(1) {
                prop_assert_eq!(
                    run(&store, &["node", "retire", &node.to_string()])
                        .status
                        .code(),
                    Some(0)
                );
            }
            if let Some(edge) = seed.edges.first() {
                prop_assert_eq!(
                    run(&store, &["edge", "retire", &edge.to_string()])
                        .status
                        .code(),
                    Some(0)
                );
            }
            if let Some(claim) = seed.claims.first() {
                prop_assert_eq!(
                    run(&store, &["claim", "retire", &claim.to_string()])
                        .status
                        .code(),
                    Some(0)
                );
            }
        }
        let state = oracle_state(&store);
        let lookups = [
            ("node", 1u64),
            ("node", seed.vocab),
            ("node", seed.nodes[0]),
            ("node", seed.edges[0]),
            ("node", seed.claims[0]),
            ("node", 99),
            ("edge", seed.nodes[0]),
            ("claim", seed.nodes[0]),
        ];
        for (kind, id) in lookups {
            let command = match kind {
                "edge" => vec!["edge", "get"],
                "claim" => vec!["claim", "get"],
                _ => vec!["node", "get"],
            };
            let id_text = id.to_string();
            let mut args = command;
            args.push(&id_text);
            let output = run(&store, &args);
            let actual = oracle::entity_type(&state, id);
            if live_lookup(kind, actual) {
                prop_assert_eq!(output.status.code(), Some(0));
                continue;
            }
            prop_assert_eq!(output.status.code(), Some(3));
            let actual_name = if matches!(actual, EntityType::Unknown) {
                None
            } else {
                Some(entity_name(actual))
            };
            prop_assert_eq!(stderr_text(&output), not_found_json(kind, id, actual_name));
        }
        let write = run(&store, &["node", "retire", "1"]);
        prop_assert_eq!(write.status.code(), Some(3));
        prop_assert_eq!(stderr_text(&write), reject_json("nodeUnknown", "genesis"));
        let vocab_write = run(
            &store,
            &[
                "node",
                "set-kind",
                &seed.vocab.to_string(),
                "--kind",
                "task",
            ],
        );
        prop_assert_eq!(vocab_write.status.code(), Some(3));
        prop_assert_eq!(
            stderr_text(&vocab_write),
            reject_json("nodeUnknown", "vocab")
        );
        let edge_write = run(
            &store,
            &["edge", "retire", &seed.claims[0].to_string()],
        );
        prop_assert_eq!(edge_write.status.code(), Some(3));
        prop_assert_eq!(
            stderr_text(&edge_write),
            reject_json(
                "edgeUnknown",
                entity_name(oracle::entity_type(&state, seed.claims[0]))
            )
        );
    }

    #[test]
    fn key_unset_batch_and_value_file(extra in 0usize..3) {
        let temp = TempDir::new();
        let store = temp.store();
        prop_assert_eq!(run(&store, &["init"]).status.code(), Some(0));
        prop_assert_eq!(run(&store, &["vocab", "add", "task"]).status.code(), Some(0));
        prop_assert_eq!(run(&store, &["vocab", "add", "done"]).status.code(), Some(0));
        let node = json_id(&ok(
            &store,
            &[
                "node",
                "create",
                "--key",
                "keep",
                "--kind",
                "task",
                "--kind",
                "done",
                "--value",
                "one",
            ],
        ));
        if extra > 0 {
            prop_assert_eq!(
                run(
                    &store,
                    &["node", "unset-kind", &node.to_string(), "--kind", "done"],
                )
                .status
                .code(),
                Some(0)
            );
        }
        let state = oracle_state(&store);
        match oracle::node_by_key(&state, "keep") {
            Some(view) => {
                prop_assert_eq!(
                    ok(&store, &["node", "get", "--key", "keep"]),
                    json_line(&node_get_json(&view))
                );
                if extra > 0 {
                    prop_assert!(!view.kinds.iter().any(|pair| pair.0 == "done"));
                }
            }
            None => panic!("key"),
        }
        let value_path = temp.path.join("value.txt");
        if fs::write(&value_path, "from-file").is_err() {
            panic!("value file");
        }
        let filed = json_id(&ok(
            &store,
            &[
                "node",
                "create",
                "--kind",
                "task",
                "--value-file",
                value_path.to_str().unwrap_or("value.txt"),
            ],
        ));
        let after_file = oracle_state(&store);
        match oracle::node_view(&after_file, filed) {
            Some(view) => {
                prop_assert_eq!(
                    ok(&store, &["node", "get", &filed.to_string()]),
                    json_line(&node_get_json(&view))
                );
            }
            None => panic!("file node"),
        }
        let batch = run_stdin(
            &store,
            &["batch"],
            "[{\"op\":\"addKind\",\"kind\":\"batchk\"},{\"op\":\"createNode\",\"kind\":\"batchk\",\"key\":\"bk\",\"value\":\"bv\"}]",
        );
        prop_assert_eq!(batch.status.code(), Some(0));
        let after_batch = oracle_state(&store);
        let batch_id = after_batch.last_id();
        prop_assert_eq!(
            stdout_text(&batch),
            json_line(&batch_json(&[batch_id - 1, batch_id]))
        );
        match oracle::node_by_key(&after_batch, "bk") {
            Some(view) => {
                prop_assert_eq!(
                    ok(&store, &["node", "get", "--key", "bk"]),
                    json_line(&node_get_json(&view))
                );
            }
            None => panic!("batch key"),
        }
        let legacy_dir = temp.path.join("legacy");
        if fs::create_dir_all(&legacy_dir).is_err() {
            panic!("legacy dir");
        }
        if fs::write(legacy_dir.join("flygraph.db"), b"legacy").is_err() {
            panic!("legacy db");
        }
        let legacy = run(&legacy_dir, &["init"]);
        prop_assert_eq!(legacy.status.code(), Some(2));
        let legacy_err = stderr_text(&legacy);
        prop_assert!(legacy_err.contains("legacyStore"));
        prop_assert!(legacy_err.contains("legacy flygraph.db store; v2 uses log"));
    }

    #[test]
    fn usage_errors_and_wait_exit_codes(extra in 0usize..2) {
        let temp = TempDir::new();
        let store = temp.store();
        prop_assert_eq!(run(&store, &["init"]).status.code(), Some(0));
        let surplus = run(&store, &["vocab", "add", "task", "extra"]);
        prop_assert_eq!(surplus.status.code(), Some(2));
        let surplus_err = stderr_text(&surplus);
        prop_assert!(surplus_err.contains("unexpectedArg"));
        let unexpected = run(&store, &["vocab", "list", "--kind", "task"]);
        prop_assert_eq!(unexpected.status.code(), Some(2));
        let unexpected_err = stderr_text(&unexpected);
        prop_assert!(unexpected_err.contains("unexpectedFlag"));
        prop_assert!(unexpected_err.contains("validFlags"));
        let waited = run(&store, &["--wait", "5", "status"]);
        prop_assert_eq!(waited.status.code(), Some(0));
        if extra == 1 {
            let empty = run(&store, &["vocab", "add", ""]);
            prop_assert_eq!(empty.status.code(), Some(5));
        }
        prop_assert_eq!(run(&store, &["vocab", "add", "task"]).status.code(), Some(0));
        let listed = run(&store, &["claim", "list", "--kind", "missing"]);
        prop_assert_eq!(listed.status.code(), Some(0));
        let state = oracle_state(&store);
        let unknown = oracle::unknown_kinds(&state, &["missing".to_string()]);
        let claims = filtered_claims(&state, 10, None, &["missing".to_string()]);
        prop_assert_eq!(
            stdout_text(&listed),
            json_line(&claims_json(&claims, &unknown))
        );
        let value_file = run(&store, &["node", "list", "--value-file", "x"]);
        prop_assert_eq!(value_file.status.code(), Some(2));
        let now_status = run_now(&store, "25", &["status"]);
        prop_assert_eq!(now_status.status.code(), Some(0));
        prop_assert!(stdout_text(&now_status).contains("\"now\":25"));
        let as_of = run(&store, &["--as-of", "1", "node", "list"]);
        prop_assert_eq!(as_of.status.code(), Some(0));
        let genesis = oracle::as_of(&state, 1);
        let genesis_nodes = oracle::nodes_filtered(&genesis, &[], &[], &[], None, None);
        prop_assert_eq!(
            stdout_text(&as_of),
            json_line(&nodes_json(&genesis_nodes, None, None, &[]))
        );
    }

    #[test]
    fn node_ref_and_key_flags_match_oracle(use_key in any::<bool>()) {
        let temp = TempDir::new();
        let store = temp.store();
        prop_assert_eq!(run(&store, &["init"]).status.code(), Some(0));
        prop_assert_eq!(run(&store, &["vocab", "add", "task"]).status.code(), Some(0));
        prop_assert_eq!(run(&store, &["vocab", "add", "title"]).status.code(), Some(0));
        let body = if use_key {
            "[{\"op\":\"createNode\",\"key\":\"pk\",\"kind\":\"task\",\"value\":null},{\"op\":\"setNodeKind\",\"nodeKey\":\"pk\",\"kind\":\"title\",\"value\":\"v\"}]"
        } else {
            "[{\"op\":\"createNode\",\"key\":\"pk\",\"kind\":\"task\",\"value\":null},{\"op\":\"setNodeKind\",\"nodeOp\":0,\"kind\":\"title\",\"value\":\"v\"}]"
        };
        let batch = run_stdin(&store, &["batch"], body);
        prop_assert_eq!(batch.status.code(), Some(0));
        let after = oracle_state(&store);
        match oracle::node_by_key(&after, "pk") {
            Some(view) => {
                prop_assert_eq!(
                    ok(&store, &["node", "get", "--key", "pk"]),
                    json_line(&node_get_json(&view))
                );
                prop_assert_eq!(
                    run(
                        &store,
                        &["node", "set-kind", "--key", "pk", "--kind", "task", "--value", "z"],
                    )
                    .status
                    .code(),
                    Some(0)
                );
            }
            None => panic!("pk"),
        }
        let last = oracle_state(&store).last_id();
        let stale = run_stdin(
            &store,
            &["batch", "--expect-last-id", "1"],
            "[{\"op\":\"addKind\",\"kind\":\"late\"}]",
        );
        prop_assert_eq!(stale.status.code(), Some(4));
        prop_assert!(stderr_text(&stale).contains("expectLastId"));
        prop_assert_eq!(oracle_state(&store).last_id(), last);
        let missing = run(
            &store,
            &["node", "history", "--key", "absent"],
        );
        prop_assert_eq!(missing.status.code(), Some(3));
        prop_assert!(!stderr_text(&missing).contains("\"id\":0"));
    }

    #[test]
    fn timed_batch_replay_matches_oracle(count in 1usize..6, rewind in any::<bool>()) {
        let temp = TempDir::new();
        let store = temp.store();
        prop_assert_eq!(run(&store, &["init"]).status.code(), Some(0));
        prop_assert_eq!(run(&store, &["vocab", "add", "task"]).status.code(), Some(0));
        prop_assert_eq!(run(&store, &["vocab", "add", "depends"]).status.code(), Some(0));
        let before = oracle_state(&store).last_id();
        let mut body = String::from("[");
        body.push_str(
            "{\"time\":20,\"op\":\"createNode\",\"key\":\"k0\",\"kind\":\"task\",\"value\":\"v0\"}",
        );
        body.push_str(
            ",{\"time\":21,\"op\":\"setNodeKind\",\"nodeOp\":0,\"kind\":\"task\",\"value\":\"v0b\"}",
        );
        body.push_str(
            ",{\"time\":22,\"op\":\"createNode\",\"key\":\"k1\",\"kind\":\"task\",\"value\":\"v1\"}",
        );
        body.push_str(
            ",{\"time\":23,\"op\":\"createEdge\",\"srcOp\":0,\"dstOp\":2,\"kind\":\"depends\"}",
        );
        body.push_str(
            ",{\"time\":24,\"op\":\"acquireClaim\",\"nodeOp\":0,\"holder\":\"h\",\"expiresAt\":80}",
        );
        let mut index = 0usize;
        while index < count {
            let time = 30 + index as i64;
            body.push_str(&format!(
                ",{{\"time\":{time},\"op\":\"createNode\",\"key\":\"extra{index}\",\"kind\":\"task\",\"value\":\"e{index}\"}}"
            ));
            index += 1;
        }
        if rewind {
            body.push_str(",{\"time\":1,\"op\":\"addKind\",\"kind\":\"late\"}");
        }
        body.push(']');
        let batch = run_stdin(&store, &["batch", "--replay"], &body);
        if rewind {
            prop_assert_eq!(batch.status.code(), Some(5));
            prop_assert!(stderr_text(&batch).contains("clockRewind"));
            prop_assert_eq!(oracle_state(&store).last_id(), before);
        } else {
            prop_assert_eq!(batch.status.code(), Some(0));
            let state = oracle_state(&store);
            let mut ids = Vec::new();
            let mut next = before + 1;
            while next <= state.last_id() {
                ids.push(next);
                next += 1;
            }
            prop_assert_eq!(stdout_text(&batch), json_line(&batch_json(&ids)));
            prop_assert_eq!(oracle::active_nodes(&state).len(), 2 + count);
            for view in oracle::active_nodes(&state) {
                prop_assert_eq!(
                    ok(&store, &["node", "get", &view.node.to_string()]),
                    json_line(&node_get_json(&view))
                );
            }
            let edges = oracle::active_edges(&state);
            prop_assert_eq!(edges.len(), 1);
            let claims = oracle::active_claims(&state, 24);
            prop_assert_eq!(claims.len(), 1);
            prop_assert_eq!(state.last_id(), before + 5 + count as u64);
        }
        let last = oracle_state(&store).last_id();
        let stale = run_stdin(
            &store,
            &["batch", "--replay", "--expect-last-id", "1"],
            "[{\"time\":40,\"op\":\"addKind\",\"kind\":\"late\"}]",
        );
        prop_assert_eq!(stale.status.code(), Some(4));
        prop_assert!(stderr_text(&stale).contains("expectLastId"));
        prop_assert_eq!(oracle_state(&store).last_id(), last);
    }
}

fn seed_prop_claim(store: &Path) -> (u64, u64) {
    if run(store, &["init"]).status.code() != Some(0) {
        panic!("init");
    }
    if run(store, &["vocab", "add", "task"]).status.code() != Some(0) {
        panic!("vocab");
    }
    let node = json_id(&ok(store, &["node", "create", "--kind", "task"]));
    let claim = json_id(&ok(
        store,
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

fn assert_as_of_stable(store: &Path, as_of: &str, args: &[&str]) -> String {
    let mut as_of_args = vec!["--as-of", as_of];
    as_of_args.extend_from_slice(args);
    let first = run_wall(store, &as_of_args);
    let second = run_wall(store, &as_of_args);
    if first.status.code() != Some(0) || second.status.code() != Some(0) {
        panic!("as-of command");
    }
    if stdout_text(&first) != stdout_text(&second) {
        panic!("as-of drifted");
    }
    stdout_text(&second)
}

#[test]
fn as_of_claim_and_ready_ignore_advanced_now() {
    let temp = TempDir::new();
    let store = temp.store();
    let (node, claim) = seed_prop_claim(&store);
    let as_of = claim.to_string();
    let listed = assert_as_of_stable(&store, &as_of, &["claim", "list"]);
    if !listed.contains(&format!("\"claim\":{claim}")) {
        panic!("as-of dropped claim {listed}");
    }
    let ready = assert_as_of_stable(&store, &as_of, &["node", "ready"]);
    if ready.contains(&format!("\"node\":{node}")) {
        panic!("as-of ready leaked held node {ready}");
    }
    let live = run_now(&store, "40", &["claim", "list"]);
    if stdout_text(&live).contains(&format!("\"claim\":{claim}")) {
        panic!("live list kept expired {}", stdout_text(&live));
    }
    let got = run_wall(
        &store,
        &["--as-of", &as_of, "claim", "get", &claim.to_string()],
    );
    if !stdout_text(&got).contains("\"status\":\"leased\"") {
        panic!("as-of get {}", stdout_text(&got));
    }
    let expired = run_now(
        &store,
        "40",
        &["--as-of", &as_of, "claim", "get", &claim.to_string()],
    );
    if !stdout_text(&expired).contains("\"status\":\"expired\"") {
        panic!("explicit now as-of get {}", stdout_text(&expired));
    }
}

#[test]
fn retiring_node_drops_claim_list_and_keeps_as_of() {
    let temp = TempDir::new();
    let store = temp.store();
    let _ = ok(&store, &["init"]);
    let _ = ok(&store, &["vocab", "add", "task"]);
    let node = json_id(&ok(
        &store,
        &["node", "create", "--key", "task-a", "--kind", "task"],
    ));
    let claim = json_id(&ok(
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
    let listed = ok(&store, &["claim", "list"]);
    if !listed.contains(&format!("\"claim\":{claim}")) {
        panic!("listed {listed}");
    }
    let _ = ok(&store, &["node", "retire", &node.to_string()]);
    let after = ok(&store, &["claim", "list"]);
    if after.contains(&format!("\"claim\":{claim}")) {
        panic!("retired list {after}");
    }
    let got = ok(&store, &["claim", "get", &claim.to_string()]);
    if !got.contains("\"status\":\"leased\"") {
        panic!("get {got}");
    }
    let historical = ok(&store, &["--as-of", &claim.to_string(), "claim", "list"]);
    if !historical.contains(&format!("\"claim\":{claim}")) {
        panic!("as-of {historical}");
    }
}

#[test]
fn done_kind_ready_excludes_finished_nodes() {
    let temp = TempDir::new();
    let store = temp.store();
    let _ = ok(&store, &["init"]);
    let _ = ok(&store, &["vocab", "add", "task"]);
    let _ = ok(&store, &["vocab", "add", "done"]);
    let _ = ok(&store, &["vocab", "add", "depends"]);
    let src = json_id(&ok(&store, &["node", "create", "--kind", "task"]));
    let dst = json_id(&ok(&store, &["node", "create", "--kind", "task"]));
    let _ = ok(
        &store,
        &[
            "edge",
            "record",
            &src.to_string(),
            &dst.to_string(),
            "depends",
        ],
    );
    let _ = ok(
        &store,
        &["node", "set-kind", &dst.to_string(), "--kind", "done"],
    );
    let ready = ok(
        &store,
        &[
            "node",
            "ready",
            "--depends-on",
            "depends",
            "--done-kind",
            "done",
        ],
    );
    if !ready.contains(&format!("\"node\":{src}")) {
        panic!("src {ready}");
    }
    if ready.contains(&format!("\"node\":{dst}")) {
        panic!("dst {ready}");
    }
}

fn cli_header() -> Vec<u8> {
    flygraph_store_header()
}

fn flygraph_store_header() -> Vec<u8> {
    oracle::encode_header().to_vec()
}

fn cli_complete() -> Vec<u8> {
    let event = oracle::genesis_event(10);
    oracle::encode_file(std::slice::from_ref(&vec![event]))
}

fn write_cli_store(dir: &Path, lock: bool, log: Option<&[u8]>) {
    if fs::create_dir_all(dir).is_err() {
        panic!("dir");
    }
    if lock && fs::write(dir.join("lock"), []).is_err() {
        panic!("lock");
    }
    if let Some(bytes) = log
        && fs::write(log_path(dir), bytes).is_err()
    {
        panic!("log");
    }
}

fn cli_ancestor_is_file(dir: &Path) -> bool {
    let mut current = dir.to_path_buf();
    loop {
        match current.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => {
                if parent.exists() && !parent.is_dir() {
                    return true;
                }
                if parent.exists() {
                    return false;
                }
                current = parent.to_path_buf();
            }
            _ => return false,
        }
    }
}

fn cli_dir_state(dir: &Path) -> oracle::DirState {
    if dir.exists() && !dir.is_dir() {
        return oracle::DirState {
            lock: false,
            log: oracle::LogEntry::BadPath,
        };
    }
    if cli_ancestor_is_file(dir) {
        return oracle::DirState {
            lock: false,
            log: oracle::LogEntry::BadPath,
        };
    }
    if dir.join("flygraph.db").is_file() {
        return oracle::DirState {
            lock: dir.join("lock").is_file(),
            log: oracle::LogEntry::Legacy,
        };
    }
    let log_path = log_path(dir);
    oracle::DirState {
        lock: dir.join("lock").is_file(),
        log: cli_log_entry(&log_path),
    }
}

fn cli_log_entry(path: &Path) -> oracle::LogEntry {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => cli_followed_log(path),
        Ok(meta) if meta.is_file() => cli_read_log(path),
        Ok(_) => oracle::LogEntry::BadPath,
        Err(_) => oracle::LogEntry::Absent,
    }
}

fn cli_followed_log(path: &Path) -> oracle::LogEntry {
    match fs::metadata(path) {
        Ok(meta) if meta.is_file() => cli_read_log(path),
        _ => oracle::LogEntry::BadPath,
    }
}

fn cli_read_log(path: &Path) -> oracle::LogEntry {
    match fs::read(path) {
        Ok(bytes) => oracle::LogEntry::Bytes(bytes),
        Err(_) => oracle::LogEntry::BadPath,
    }
}

fn snapshot_cli(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    if !dir.exists() {
        return out;
    }
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return out,
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let bytes = fs::read(entry.path()).unwrap_or_default();
        out.push((name, bytes));
    }
    out.sort_by(|left, right| left.0.cmp(&right.0));
    out
}

fn expected_open(state: &oracle::DirState, kind: &str) -> oracle::LifecycleOut {
    match kind {
        "init" => oracle::create(state, 10),
        "write" => oracle::open_write(state),
        "read" => oracle::open_read(state),
        "export" => oracle::LifecycleOut {
            result: Ok(Vec::new()),
            dir: state.clone(),
            created: false,
            repairs: Vec::new(),
        },
        _ => panic!("kind"),
    }
}

fn expected_exit(state: &oracle::DirState, kind: &str) -> Option<i32> {
    if kind == "export" {
        return Some(export_exit(state));
    }
    match expected_open(state, kind).result {
        Ok(_) if kind == "init" => Some(0),
        Ok(_) => None,
        Err(error) => Some(oracle::open_error_exit(&error)),
    }
}

fn export_exit(state: &oracle::DirState) -> i32 {
    match &state.log {
        oracle::LogEntry::Legacy => 2,
        oracle::LogEntry::BadPath => 6,
        oracle::LogEntry::Absent => 3,
        oracle::LogEntry::Bytes(bytes) => match oracle::open_file(bytes) {
            Err(oracle::HeaderError::BadVersion) => {
                if v1_header(bytes) {
                    0
                } else {
                    6
                }
            }
            Err(_) => 6,
            Ok(_) => 6,
        },
    }
}

fn v1_header(bytes: &[u8]) -> bool {
    bytes.len() >= 12 && bytes[8] == 1 && bytes[9] == 0 && bytes[10] == 0 && bytes[11] == 0
}

struct CliCase {
    kind: &'static str,
    args: &'static [&'static str],
    stdin: Option<&'static str>,
}

fn cli_cases() -> &'static [CliCase] {
    &[
        CliCase {
            kind: "init",
            args: &["init"],
            stdin: None,
        },
        CliCase {
            kind: "read",
            args: &["status"],
            stdin: None,
        },
        CliCase {
            kind: "read",
            args: &["store"],
            stdin: None,
        },
        CliCase {
            kind: "read",
            args: &["clock"],
            stdin: None,
        },
        CliCase {
            kind: "write",
            args: &["vocab", "add", "task"],
            stdin: None,
        },
        CliCase {
            kind: "write",
            args: &["vocab", "retire", "task"],
            stdin: None,
        },
        CliCase {
            kind: "read",
            args: &["vocab", "list"],
            stdin: None,
        },
        CliCase {
            kind: "write",
            args: &["node", "create", "--kind", "task"],
            stdin: None,
        },
        CliCase {
            kind: "write",
            args: &["node", "set-kind", "1", "--kind", "task"],
            stdin: None,
        },
        CliCase {
            kind: "write",
            args: &["node", "unset-kind", "1", "--kind", "task"],
            stdin: None,
        },
        CliCase {
            kind: "write",
            args: &["node", "retire", "1"],
            stdin: None,
        },
        CliCase {
            kind: "read",
            args: &["node", "get", "1"],
            stdin: None,
        },
        CliCase {
            kind: "read",
            args: &["node", "list"],
            stdin: None,
        },
        CliCase {
            kind: "read",
            args: &["node", "ready"],
            stdin: None,
        },
        CliCase {
            kind: "read",
            args: &["node", "unclaimed"],
            stdin: None,
        },
        CliCase {
            kind: "read",
            args: &["node", "history", "1"],
            stdin: None,
        },
        CliCase {
            kind: "write",
            args: &["edge", "record", "1", "1", "depends"],
            stdin: None,
        },
        CliCase {
            kind: "write",
            args: &["edge", "label", "1", "depends"],
            stdin: None,
        },
        CliCase {
            kind: "write",
            args: &["edge", "retire", "1"],
            stdin: None,
        },
        CliCase {
            kind: "read",
            args: &["edge", "get", "1"],
            stdin: None,
        },
        CliCase {
            kind: "read",
            args: &["edge", "list"],
            stdin: None,
        },
        CliCase {
            kind: "read",
            args: &["edge", "history", "1"],
            stdin: None,
        },
        CliCase {
            kind: "write",
            args: &["claim", "acquire", "1", "holder", "--expires-at", "100"],
            stdin: None,
        },
        CliCase {
            kind: "write",
            args: &["claim", "transfer", "1", "holder", "--expires-at", "100"],
            stdin: None,
        },
        CliCase {
            kind: "write",
            args: &["claim", "retire", "1"],
            stdin: None,
        },
        CliCase {
            kind: "read",
            args: &["claim", "get", "1"],
            stdin: None,
        },
        CliCase {
            kind: "read",
            args: &["claim", "list"],
            stdin: None,
        },
        CliCase {
            kind: "read",
            args: &["claim", "history", "1"],
            stdin: None,
        },
        CliCase {
            kind: "read",
            args: &["event", "list"],
            stdin: None,
        },
        CliCase {
            kind: "write",
            args: &["batch"],
            stdin: Some("[{\"op\":\"addKind\",\"kind\":\"task\"}]"),
        },
        CliCase {
            kind: "export",
            args: &["export-v1"],
            stdin: None,
        },
        CliCase {
            kind: "read",
            args: &["entity", "1"],
            stdin: None,
        },
        CliCase {
            kind: "read",
            args: &["unknown-kinds"],
            stdin: None,
        },
    ]
}

fn run_cli_command(store: &Path, case: &CliCase) -> Output {
    match case.stdin {
        Some(stdin) => run_stdin(store, case.args, stdin),
        None => run(store, case.args),
    }
}

fn repairs_text(repairs: &[oracle::Repair]) -> String {
    let items: Vec<String> = repairs.iter().map(repair_text).collect();
    format!("[{}]", items.join(","))
}

fn repair_text(repair: &oracle::Repair) -> String {
    match repair {
        oracle::Repair::TruncatedTorn { bytes } => {
            format!("{{\"kind\":\"truncatedTorn\",\"bytes\":{bytes}}}")
        }
        oracle::Repair::RecreatedLock => String::from("{\"kind\":\"recreatedLock\"}"),
        oracle::Repair::CompletedGenesis => String::from("{\"kind\":\"completedGenesis\"}"),
    }
}

fn assert_cli_output(case: &CliCase, state: &oracle::DirState, output: &Output) {
    if let Some(want) = expected_exit(state, case.kind)
        && output.status.code() != Some(want)
    {
        panic!(
            "{:?} exit {:?} want {want} stderr {}",
            case.args,
            output.status.code(),
            stderr_text(output)
        );
    }
    assert_report_fields(case, state, output);
    assert_header_detail(case, state, output);
    assert_hint(case, state, output);
}

fn assert_header_detail(case: &CliCase, state: &oracle::DirState, output: &Output) {
    if case.kind == "export" || output.status.code() == Some(0) {
        return;
    }
    let opened = expected_open(state, case.kind);
    if !matches!(opened.result, Err(oracle::OpenError::HeaderOnly)) {
        return;
    }
    let body = stderr_text(output);
    if !body.contains("\"detail\":\"headerOnly\"") {
        panic!("headerOnly detail {body}");
    }
}

fn assert_report_fields(case: &CliCase, state: &oracle::DirState, output: &Output) {
    let body = result_body(output);
    if case.kind == "init" && output.status.code() == Some(0) {
        let want = expected_open(state, "init");
        assert_created(&body, want.created);
        assert_repairs(&body, &want.repairs);
        return;
    }
    if case.kind == "init" || case.kind == "write" {
        if body.contains("\"created\":") {
            panic!("created {:?}", case.args);
        }
        assert_repairs(&body, &expected_open(state, case.kind).repairs);
        return;
    }
    if body.contains("\"created\":") || body.contains("\"repairs\":") {
        panic!("read fields {body}");
    }
}

fn result_body(output: &Output) -> String {
    if output.status.code() == Some(0) {
        stdout_text(output)
    } else {
        stderr_text(output)
    }
}

fn assert_created(body: &str, created: bool) {
    let want = if created {
        "\"created\":true"
    } else {
        "\"created\":false"
    };
    if !body.contains(want) {
        panic!("created {body}");
    }
}

fn assert_repairs(body: &str, repairs: &[oracle::Repair]) {
    let want = format!("\"repairs\":{}", repairs_text(repairs));
    if !body.contains(&want) {
        panic!("repairs want {want} body {body}");
    }
}

fn assert_hint(case: &CliCase, state: &oracle::DirState, output: &Output) {
    if output.status.code() == Some(0) {
        return;
    }
    let body = stderr_text(output);
    let code_lock = body.contains("\"code\":\"lockMissing\"");
    let code_torn = body.contains("\"code\":\"torn\"");
    if !code_lock && !code_torn {
        return;
    }
    let init_ok = oracle::create(state, 10).result.is_ok();
    let has_init = body.contains("init to repair the store");
    if init_ok != has_init {
        panic!("hint {:?} {body}", case.args);
    }
    if has_init && !body.contains("--dir") {
        panic!("dir hint {body}");
    }
}

fn run_cli_case(setup: impl Fn(&Path)) {
    for case in cli_cases() {
        let temp = TempDir::new();
        let store = temp.store();
        setup(&store);
        run_cli_store(&store, case);
    }
}

fn run_cli_store(store: &Path, case: &CliCase) {
    let before = snapshot_cli(store);
    let state = cli_dir_state(store);
    let output = run_cli_command(store, case);
    assert_cli_output(case, &state, &output);
    let opened = expected_open(&state, case.kind);
    if opened.result.is_err() && snapshot_cli(store) != before {
        panic!("{:?} changed disk", case.args);
    }
}

fn run_cli_path_case(store: &Path) {
    for case in cli_cases() {
        run_cli_store(store, case);
    }
}

#[test]
fn lifecycle_cli_matrix_matches_oracle() {
    let complete = cli_complete();
    let mut torn = complete.clone();
    torn.extend_from_slice(&[1, 2, 3]);
    let header = cli_header();
    let mut header_torn = header.clone();
    header_torn.extend_from_slice(&[1, 2, 3]);
    run_cli_case(|_| {});
    run_cli_case(|dir| {
        if let Some(parent) = dir.parent()
            && fs::create_dir_all(parent).is_err()
        {
            panic!("parent");
        }
    });
    run_cli_case(|dir| write_cli_store(dir, true, None));
    run_cli_case(|dir| {
        write_cli_store(dir, true, None);
        if fs::write(dir.join("log.tmp"), b"partial").is_err() {
            panic!("tmp");
        }
    });
    run_cli_case(|dir| write_cli_store(dir, true, Some(&header)));
    run_cli_case(|dir| write_cli_store(dir, false, Some(&header)));
    run_cli_case(|dir| write_cli_store(dir, true, Some(&header_torn)));
    run_cli_case(|dir| write_cli_store(dir, false, Some(&header_torn)));
    run_cli_case(|dir| write_cli_store(dir, true, Some(&complete)));
    run_cli_case(|dir| write_cli_store(dir, true, Some(&torn)));
    run_cli_case(|dir| write_cli_store(dir, false, Some(&complete)));
    run_cli_case(|dir| write_cli_store(dir, false, Some(&torn)));
    let mut halted = complete.clone();
    halted.extend_from_slice(&[0u8; 8]);
    run_cli_case(|dir| write_cli_store(dir, true, Some(&halted)));
    run_cli_case(|dir| write_cli_store(dir, false, Some(&halted)));
    run_cli_case(|dir| write_cli_store(dir, true, Some(&[])));
    run_cli_case(|dir| write_cli_store(dir, false, Some(&[])));
    let mut v1 = oracle::encode_header_v(1, 1).to_vec();
    v1.extend(oracle::encode_frame(std::slice::from_ref(
        &oracle::genesis_event(10),
    )));
    run_cli_case(|dir| write_cli_store(dir, true, Some(&v1)));
    run_cli_case(|dir| write_cli_store(dir, false, Some(&v1)));
    let mut bad_checksum = complete.clone();
    if let Some(last) = bad_checksum.last_mut() {
        *last ^= 0xff;
    }
    run_cli_case(|dir| write_cli_store(dir, true, Some(&bad_checksum)));
    run_cli_case(|dir| write_cli_store(dir, false, Some(&bad_checksum)));
    run_cli_case(|dir| {
        write_cli_store(dir, true, Some(&complete));
        if fs::write(dir.join("flygraph.db"), b"sqlite").is_err() {
            panic!("legacy");
        }
    });
    run_cli_case(|dir| {
        if fs::create_dir_all(dir).is_err() {
            panic!("dir");
        }
        if fs::create_dir(dir.join("log")).is_err() {
            panic!("log dir");
        }
    });
    run_cli_case(|dir| {
        if fs::write(dir, b"file").is_err() {
            panic!("file");
        }
    });
    let temp = TempDir::new();
    let file = temp.path.join("not-a-dir");
    if fs::write(&file, b"x").is_err() {
        panic!("file");
    }
    let nested = file.join("store");
    run_cli_path_case(&nested);
    for case in cli_cases() {
        let deep = TempDir::new();
        run_cli_store(&deep.path.join("a").join("b").join("store"), case);
    }
    #[cfg(unix)]
    {
        run_cli_case(|dir| {
            if fs::create_dir_all(dir).is_err() {
                panic!("dir");
            }
            if std::os::unix::fs::symlink(dir.join("missing"), dir.join("log")).is_err() {
                panic!("symlink");
            }
        });
    }
    frame_prefix_torn_samples();
}

fn frame_prefix_torn_samples() {
    let header = cli_header();
    let genesis = oracle::encode_frame(std::slice::from_ref(&oracle::genesis_event(10)));
    if genesis.len() != 37 {
        panic!("genesis frame {}", genesis.len());
    }
    for extra in [1usize, 7, 8, 16, genesis.len() - 1] {
        let mut torn = header.clone();
        torn.extend_from_slice(&genesis[..extra]);
        assert_cli_header_torn_prefix(&torn, extra);
    }
    let complete = cli_complete();
    let later = cli_later_frame();
    for extra in [1usize, 7, 8, 16, later.len() - 1] {
        let mut torn = complete.clone();
        torn.extend_from_slice(&later[..extra]);
        assert_cli_complete_torn_prefix(&torn, extra);
    }
}

fn cli_later_frame() -> Vec<u8> {
    let store = oracle::genesis(10);
    let op = oracle::Op::AddKind {
        kind: String::from("task"),
    };
    let (event, _) = match oracle::write_event(&store, 10, &op) {
        Ok(pair) => pair,
        Err(_) => panic!("later"),
    };
    oracle::encode_frame(std::slice::from_ref(&event))
}

fn assert_cli_header_torn_prefix(bytes: &[u8], extra: usize) {
    let read_dir = TempDir::new();
    let read_store = read_dir.store();
    write_cli_store(&read_store, true, Some(bytes));
    let read = run(&read_store, &["status"]);
    if read.status.code() != Some(6) {
        panic!("header torn read {:?}", read.status.code());
    }
    let read_err = stderr_text(&read);
    if !read_err.contains("\"code\":\"torn\"") {
        panic!("header torn class {read_err}");
    }
    let init_dir = TempDir::new();
    let init_store = init_dir.store();
    write_cli_store(&init_store, true, Some(bytes));
    let init = run(&init_store, &["init"]);
    if init.status.code() != Some(0) {
        panic!("header torn init {}", stderr_text(&init));
    }
    let body = stdout_text(&init);
    let needle = format!("\"kind\":\"truncatedTorn\",\"bytes\":{extra}");
    if !body.contains(&needle) {
        panic!("header torn repairs {body}");
    }
}

fn assert_cli_complete_torn_prefix(bytes: &[u8], extra: usize) {
    let read_dir = TempDir::new();
    let read_store = read_dir.store();
    write_cli_store(&read_store, true, Some(bytes));
    let read = run(&read_store, &["status"]);
    if read.status.code() != Some(6) {
        panic!("complete torn read {:?}", read.status.code());
    }
    let read_err = stderr_text(&read);
    if !read_err.contains("\"code\":\"torn\"") {
        panic!("complete torn class {read_err}");
    }
    let write_dir = TempDir::new();
    let write_store = write_dir.store();
    write_cli_store(&write_store, true, Some(bytes));
    let write = run(&write_store, &["vocab", "add", "task"]);
    if write.status.code() != Some(0) {
        panic!("complete torn write {}", stderr_text(&write));
    }
    let body = stdout_text(&write);
    let needle = format!("\"kind\":\"truncatedTorn\",\"bytes\":{extra}");
    if !body.contains(&needle) {
        panic!("complete torn repairs {body}");
    }
}

#[test]
fn empty_batch_exits_before_open() {
    let absent = TempDir::new();
    let missing = absent.store();
    let absent_out = run_stdin(&missing, &["batch"], "[]");
    if absent_out.status.code() != Some(2) {
        panic!("absent empty batch {:?}", absent_out.status.code());
    }
    let temp = TempDir::new();
    let store = temp.store();
    if run(&store, &["init"]).status.code() != Some(0) {
        panic!("init");
    }
    let complete_out = run_stdin(&store, &["batch"], "[]");
    if complete_out.status.code() != Some(2) {
        panic!("complete empty batch {:?}", complete_out.status.code());
    }
}

#[test]
fn input_errors_leave_torn_store_unchanged() {
    let complete = cli_complete();
    let mut torn = complete.clone();
    torn.extend_from_slice(&[1, 2, 3]);
    input_error_case(&torn, false, &["batch"], Some("{"));
    input_error_case(&torn, false, &["batch"], Some("[{\"op\":\"nope\"}]"));
    input_error_case(&torn, false, &["batch"], Some(""));
    input_error_case(&torn, false, &["batch"], Some("[]"));
    input_error_case(&torn, false, &["node", "create"], None);
    input_error_case(
        &torn,
        false,
        &[
            "node",
            "create",
            "--kind",
            "task",
            "--value-file",
            "/no/such/flygraph-value",
        ],
        None,
    );
    input_error_case(&torn, true, &["batch"], Some("{"));
    input_error_case(&torn, true, &["node", "create"], None);
}

fn input_error_case(log: &[u8], lock: bool, args: &[&str], stdin: Option<&str>) {
    let temp = TempDir::new();
    let store = temp.store();
    write_cli_store(&store, lock, Some(log));
    let before = snapshot_cli(&store);
    let output = match stdin {
        Some(text) => run_stdin(&store, args, text),
        None => run(&store, args),
    };
    if args.contains(&"--value-file") {
        if output.status.code() != Some(6) {
            panic!(
                "value-file exit {:?} {}",
                output.status.code(),
                stderr_text(&output)
            );
        }
    } else if output.status.code() != Some(2) {
        panic!(
            "input exit {:?} {}",
            output.status.code(),
            stderr_text(&output)
        );
    }
    if snapshot_cli(&store) != before {
        panic!("input changed disk {:?}", args);
    }
    let err = stderr_text(&output);
    if !err.contains("\"repairs\":[]") {
        panic!("input repairs {err}");
    }
}

#[test]
fn write_after_repair_reports_repairs() {
    let temp = TempDir::new();
    let store = temp.store();
    let complete = cli_complete();
    let mut torn = complete.clone();
    torn.extend_from_slice(&[1, 2, 3]);
    write_cli_store(&store, false, Some(&torn));
    let output = run(&store, &["node", "create", "--kind", "missing"]);
    if output.status.code() == Some(0) {
        panic!("write succeeded");
    }
    let err = stderr_text(&output);
    if !err.contains("\"kind\":\"recreatedLock\"") || !err.contains("\"kind\":\"truncatedTorn\"") {
        panic!("repair report {err}");
    }
}

#[test]
fn text_format_shows_created_and_repairs() {
    let temp = TempDir::new();
    let store = temp.store();
    let output = run(&store, &["--format", "text", "init"]);
    if output.status.code() != Some(0) {
        panic!("text init {}", stderr_text(&output));
    }
    let text = stdout_text(&output);
    if !text.contains("created true") || !text.contains("repairs") {
        panic!("text init {text}");
    }
    let write = run(&store, &["--format", "text", "vocab", "add", "task"]);
    if write.status.code() != Some(0) {
        panic!("text write {}", stderr_text(&write));
    }
    let write_text = stdout_text(&write);
    if !write_text.contains("repairs") {
        panic!("text write {write_text}");
    }
}

#[cfg(unix)]
#[test]
fn readonly_log_reports_recreated_lock() {
    if unsafe_root() {
        return;
    }
    let temp = TempDir::new();
    let store = temp.store();
    if run(&store, &["init"]).status.code() != Some(0) {
        panic!("init");
    }
    if fs::remove_file(store.join("lock")).is_err() {
        panic!("lock");
    }
    let log = log_path(&store);
    let mut perms = match fs::metadata(&log) {
        Ok(meta) => meta.permissions(),
        Err(_) => panic!("meta"),
    };
    perms.set_readonly(true);
    if fs::set_permissions(&log, perms).is_err() {
        panic!("chmod");
    }
    let write = run(&store, &["vocab", "add", "task"]);
    assert_readonly_repair(&store, &write);
    if fs::remove_file(store.join("lock")).is_err() {
        panic!("lock");
    }
    let init = run(&store, &["init"]);
    restore_writable(&log);
    assert_readonly_repair(&store, &init);
}

#[cfg(unix)]
fn assert_readonly_repair(store: &Path, output: &Output) {
    if output.status.code() != Some(6) {
        panic!("readonly exit {:?}", output.status.code());
    }
    let err = stderr_text(output);
    if !store.join("lock").is_file() {
        panic!("readonly lock");
    }
    if !err.contains("\"kind\":\"recreatedLock\"") {
        panic!("readonly repairs {err}");
    }
}

#[cfg(unix)]
fn unsafe_root() -> bool {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|text| {
            text.lines()
                .find(|line| line.starts_with("Uid:"))
                .and_then(|line| line.split_whitespace().nth(1))
                .map(|uid| uid == "0")
        })
        .unwrap_or(false)
}

#[cfg(unix)]
fn restore_writable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if fs::set_permissions(path, fs::Permissions::from_mode(0o644)).is_err() {
        panic!("chmod");
    }
}

#[test]
fn closed_stdout_keeps_repairs() {
    let temp = TempDir::new();
    let store = temp.store();
    if run(&store, &["init"]).status.code() != Some(0) {
        panic!("init");
    }
    if fs::remove_file(store.join("lock")).is_err() {
        panic!("lock");
    }
    let (reader, writer) = match std::io::pipe() {
        Ok(pair) => pair,
        Err(_) => panic!("pipe"),
    };
    drop(reader);
    let mut command = Command::new(flygraph_bin());
    command.arg("--dir").arg(&store);
    command.args(["vocab", "add", "task"]);
    command.env("FLYGRAPH_NOW", "10");
    command.stdout(writer);
    command.stderr(Stdio::piped());
    let child = match command.spawn() {
        Ok(child) => child,
        Err(_) => panic!("spawn"),
    };
    let output = match child.wait_with_output() {
        Ok(output) => output,
        Err(_) => panic!("wait"),
    };
    if output.status.code() != Some(6) {
        panic!("stdout exit {:?}", output.status.code());
    }
    let err = stderr_text(&output);
    if !err.contains("\"kind\":\"recreatedLock\"") {
        panic!("stdout repairs {err}");
    }
}

#[test]
fn hint_quotes_dir_with_special_characters() {
    for name in ["with space", "with$dollar", "with'quote", "with;semi"] {
        assert_quoted_hint(name);
    }
}

fn assert_quoted_hint(name: &str) {
    let temp = TempDir::new();
    let store = temp.path.join(name);
    if run(&store, &["init"]).status.code() != Some(0) {
        panic!("init");
    }
    let complete = match fs::read(log_path(&store)) {
        Ok(bytes) => bytes,
        Err(_) => panic!("log"),
    };
    let mut torn = complete;
    torn.extend_from_slice(&[1, 2, 3]);
    if fs::write(log_path(&store), torn).is_err() {
        panic!("torn");
    }
    let output = run(&store, &["status"]);
    let err = stderr_text(&output);
    let quoted = shell_quote_path(&store).replace('\\', "\\\\");
    if !err.contains(&format!("--dir {quoted}")) {
        panic!("quoted hint {err}");
    }
}

fn shell_quote_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    let mut out = String::from("'");
    for ch in text.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}
