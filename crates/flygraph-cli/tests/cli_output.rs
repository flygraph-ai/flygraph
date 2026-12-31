use flygraph_core::{
    ClaimRow, ClaimStatus, EdgeEntry, EdgeRow, EdgeView, EventId, FixedClock, Graph, LogEvent,
    NodeAction, NodeKindAction, NodeKindRow, NodeRow, NodeView, Op, Record, State, claims_filtered,
    decode_record, edges_filtered, kinds_of, node_key, nodes_filtered, observation_time,
    ready_filtered, unclaimed_filtered, unknown_kinds,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_DIR: AtomicU64 = AtomicU64::new(1);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> Self {
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("flygraph-cli-out-{}-{}", std::process::id(), id));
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

fn flygraph_bin() -> &'static str {
    env!("CARGO_BIN_EXE_flygraph")
}

fn run(dir: &Path, args: &[&str]) -> Output {
    run_stdin(dir, args, None)
}

fn run_stdin(dir: &Path, args: &[&str], stdin: Option<&str>) -> Output {
    let mut command = Command::new(flygraph_bin());
    command.arg("--dir").arg(dir);
    command.args(args);
    command.env("FLYGRAPH_NOW", "10");
    if stdin.is_some() {
        command.stdin(Stdio::piped());
    }
    command.stdout(Stdio::piped());
    command.stderr(Stdio::piped());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(_) => panic!("spawn"),
    };
    if let Some(text) = stdin
        && let Some(mut pipe) = child.stdin.take()
    {
        use std::io::Write;
        if pipe.write_all(text.as_bytes()).is_err() {
            panic!("stdin");
        }
    }
    match child.wait_with_output() {
        Ok(output) => output,
        Err(_) => panic!("wait"),
    }
}

fn assert_ok(output: &Output) {
    if output.status.code() != Some(0) {
        panic!(
            "ok {} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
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

fn u64_text(value: u64) -> String {
    value.to_string()
}

fn i64_text(value: i64) -> String {
    value.to_string()
}

fn bool_text(value: bool) -> String {
    if value {
        String::from("true")
    } else {
        String::from("false")
    }
}

fn null() -> String {
    String::from("null")
}

fn opt_string(value: &Option<String>) -> String {
    match value {
        Some(text) => escape(text),
        None => null(),
    }
}

fn string_list(items: &[String]) -> String {
    let encoded: Vec<String> = items.iter().map(|item| escape(item)).collect();
    array(&encoded)
}

struct ListMeta<'a> {
    total: Option<u64>,
    truncated: Option<bool>,
    unknown_kinds: &'a [String],
}

fn list_json(key: &'static str, items: String, meta: ListMeta<'_>) -> String {
    let mut fields = vec![("ok", bool_text(true)), (key, items)];
    if let Some(total) = meta.total {
        fields.push(("total", u64_text(total)));
    }
    if let Some(truncated) = meta.truncated {
        fields.push(("truncated", bool_text(truncated)));
    }
    if !meta.unknown_kinds.is_empty() {
        fields.push(("unknownKinds", string_list(meta.unknown_kinds)));
    }
    object(&fields)
}

fn kinds_json(kinds: &[String]) -> String {
    object(&[("ok", bool_text(true)), ("kinds", string_list(kinds))])
}

fn nodes_json(nodes: &[NodeView], meta: ListMeta<'_>) -> String {
    let items: Vec<String> = nodes.iter().map(node_json).collect();
    list_json("nodes", array(&items), meta)
}

fn ids_json(ids: &[u64], meta: ListMeta<'_>) -> String {
    let items: Vec<String> = ids.iter().map(|id| u64_text(*id)).collect();
    list_json("ids", array(&items), meta)
}

fn node_json(view: &NodeView) -> String {
    object(&[
        ("node", u64_text(view.node.get())),
        ("key", opt_string(&view.key)),
        ("kinds", kinds_json_array(&view.kinds)),
    ])
}

fn kinds_json_array(kinds: &[(String, Option<String>)]) -> String {
    let items: Vec<String> = kinds
        .iter()
        .map(|(kind, value)| object(&[("kind", escape(kind)), ("value", opt_string(value))]))
        .collect();
    array(&items)
}

fn edges_json(state: &State, edges: &[EdgeView], meta: ListMeta<'_>) -> String {
    let items: Vec<String> = edges.iter().map(|view| edge_json(state, view)).collect();
    list_json("edges", array(&items), meta)
}

fn edge_json(state: &State, view: &EdgeView) -> String {
    object(&[
        ("edge", u64_text(view.edge.get())),
        ("src", u64_text(view.src.get())),
        ("dst", u64_text(view.dst.get())),
        ("kind", escape(&view.kind)),
        ("srcKey", opt_string(&node_key(state, view.src))),
        ("dstKey", opt_string(&node_key(state, view.dst))),
    ])
}

fn claims_json(claims: &[ClaimRow], unknown: &[String]) -> String {
    let items: Vec<String> = claims.iter().map(claim_json).collect();
    let mut fields = vec![("ok", bool_text(true)), ("claims", array(&items))];
    if !unknown.is_empty() {
        fields.push(("unknownKinds", string_list(unknown)));
    }
    object(&fields)
}

fn claim_json(row: &ClaimRow) -> String {
    object(&[
        ("eventId", u64_text(row.event_id.get())),
        ("claim", u64_text(row.claim.get())),
        ("node", u64_text(row.node.get())),
        ("holder", escape(&row.holder)),
        ("status", escape(claim_status(row.status))),
        ("expiresAt", i64_text(row.expires_at)),
    ])
}

fn claim_status(status: ClaimStatus) -> &'static str {
    match status {
        ClaimStatus::Leased => "leased",
        ClaimStatus::Retired => "retired",
    }
}

fn events_json(events: &[LogEvent], meta: ListMeta<'_>) -> String {
    let items: Vec<String> = events.iter().map(event_json).collect();
    list_json("events", array(&items), meta)
}

fn event_json(event: &LogEvent) -> String {
    let mut fields = vec![
        ("id", u64_text(event.seq)),
        ("time", i64_text(event.timestamp)),
        ("payload", escape(&payload_hex(&event.payload))),
    ];
    if let Ok(record) = decode_record(&event.payload) {
        push_record_fields(&mut fields, &record);
    }
    object(&fields)
}

fn push_record_fields(fields: &mut Vec<(&'static str, String)>, record: &Record) {
    match record {
        Record::Genesis => fields.push(("op", escape("genesis"))),
        Record::Op(op) => push_op_fields(fields, op),
    }
}

fn push_op_fields(fields: &mut Vec<(&'static str, String)>, op: &Op) {
    match op {
        Op::AddKind { kind } => {
            fields.push(("op", escape("addKind")));
            fields.push(("kind", escape(kind)));
        }
        Op::RetireKind { kind } => {
            fields.push(("op", escape("retireKind")));
            fields.push(("kind", escape(kind)));
        }
        Op::CreateNode { key, kind, value } => {
            fields.push(("op", escape("createNode")));
            fields.push(("key", opt_string(key)));
            fields.push(("kind", escape(kind)));
            fields.push(("value", opt_string(value)));
        }
        Op::SetNodeKind { node, kind, value } => {
            fields.push(("op", escape("setNodeKind")));
            fields.push(("node", u64_text(node.get())));
            fields.push(("kind", escape(kind)));
            fields.push(("value", opt_string(value)));
        }
        Op::UnsetNodeKind { node, kind } => {
            fields.push(("op", escape("unsetNodeKind")));
            fields.push(("node", u64_text(node.get())));
            fields.push(("kind", escape(kind)));
        }
        Op::RetireNode { node } => {
            fields.push(("op", escape("retireNode")));
            fields.push(("node", u64_text(node.get())));
        }
        Op::CreateEdge { src, dst, kind } => {
            fields.push(("op", escape("createEdge")));
            fields.push(("src", u64_text(src.get())));
            fields.push(("dst", u64_text(dst.get())));
            fields.push(("kind", escape(kind)));
        }
        Op::LabelEdge { edge, kind } => {
            fields.push(("op", escape("labelEdge")));
            fields.push(("edge", u64_text(edge.get())));
            fields.push(("kind", escape(kind)));
        }
        Op::RetireEdge { edge } => {
            fields.push(("op", escape("retireEdge")));
            fields.push(("edge", u64_text(edge.get())));
        }
        Op::AcquireClaim {
            node,
            holder,
            expires_at,
        } => {
            fields.push(("op", escape("acquireClaim")));
            fields.push(("node", u64_text(node.get())));
            fields.push(("holder", escape(holder)));
            fields.push(("expiresAt", i64_text(*expires_at)));
        }
        Op::RetireClaim { claim } => {
            fields.push(("op", escape("retireClaim")));
            fields.push(("claim", u64_text(claim.get())));
        }
        Op::TransferClaim {
            old,
            holder,
            expires_at,
        } => {
            fields.push(("op", escape("transferClaim")));
            fields.push(("claim", u64_text(old.get())));
            fields.push(("holder", escape(holder)));
            fields.push(("expiresAt", i64_text(*expires_at)));
        }
    }
}

fn node_history_json(rows: &[NodeRow], kinds: &[NodeKindRow]) -> String {
    let mut items: Vec<(u64, String)> = rows
        .iter()
        .map(|row| (row.event_id.get(), node_row_json(row)))
        .collect();
    for row in kinds {
        items.push((row.event_id.get(), node_kind_row_json(row)));
    }
    items.sort_by_key(|item| item.0);
    let encoded: Vec<String> = items.into_iter().map(|item| item.1).collect();
    object(&[("ok", bool_text(true)), ("history", array(&encoded))])
}

fn node_kind_row_json(row: &NodeKindRow) -> String {
    match &row.action {
        NodeKindAction::Set { value } => object(&[
            ("eventId", u64_text(row.event_id.get())),
            ("node", u64_text(row.node.get())),
            ("entry", escape("set")),
            ("kind", escape(&row.kind)),
            ("value", opt_string(value)),
        ]),
        NodeKindAction::Unset => object(&[
            ("eventId", u64_text(row.event_id.get())),
            ("node", u64_text(row.node.get())),
            ("entry", escape("unset")),
            ("kind", escape(&row.kind)),
        ]),
    }
}

fn node_row_json(row: &NodeRow) -> String {
    match &row.action {
        NodeAction::Create { key } => object(&[
            ("eventId", u64_text(row.event_id.get())),
            ("node", u64_text(row.node.get())),
            ("entry", escape("create")),
            ("key", opt_string(key)),
        ]),
        NodeAction::Retire => object(&[
            ("eventId", u64_text(row.event_id.get())),
            ("node", u64_text(row.node.get())),
            ("entry", escape("retire")),
        ]),
    }
}

fn text_node_history(rows: &[NodeRow], kinds: &[NodeKindRow]) -> String {
    let mut lines: Vec<(u64, String)> = rows
        .iter()
        .map(|row| (row.event_id.get(), text_node_row(row)))
        .collect();
    for row in kinds {
        lines.push((row.event_id.get(), text_node_kind_row(row)));
    }
    lines.sort_by_key(|item| item.0);
    lines
        .into_iter()
        .map(|item| item.1)
        .collect::<Vec<_>>()
        .join("\n")
}

fn text_node_row(row: &NodeRow) -> String {
    match &row.action {
        NodeAction::Create { key: Some(key) } => {
            format!("{} {} create {}", row.event_id.get(), row.node.get(), key)
        }
        NodeAction::Create { key: None } => {
            format!("{} {} create", row.event_id.get(), row.node.get())
        }
        NodeAction::Retire => {
            format!("{} {} retire", row.event_id.get(), row.node.get())
        }
    }
}

fn text_node_kind_row(row: &NodeKindRow) -> String {
    match &row.action {
        NodeKindAction::Set { value: Some(value) } => format!(
            "{} {} set {} {}",
            row.event_id.get(),
            row.node.get(),
            row.kind,
            value
        ),
        NodeKindAction::Set { value: None } => {
            format!("{} {} set {}", row.event_id.get(), row.node.get(), row.kind)
        }
        NodeKindAction::Unset => {
            format!(
                "{} {} unset {}",
                row.event_id.get(),
                row.node.get(),
                row.kind
            )
        }
    }
}

fn claim_history_json(rows: &[ClaimRow]) -> String {
    let items: Vec<String> = rows.iter().map(claim_json).collect();
    object(&[("ok", bool_text(true)), ("history", array(&items))])
}

fn edge_history_json(rows: &[EdgeRow]) -> String {
    let items: Vec<String> = rows.iter().map(edge_row_json).collect();
    object(&[("ok", bool_text(true)), ("history", array(&items))])
}

fn edge_row_json(row: &EdgeRow) -> String {
    match &row.entry {
        EdgeEntry::Linked { kind } => object(&[
            ("eventId", u64_text(row.event_id.get())),
            ("edge", u64_text(row.edge.get())),
            ("src", u64_text(row.src.get())),
            ("dst", u64_text(row.dst.get())),
            ("entry", escape("linked")),
            ("kind", escape(kind)),
        ]),
        EdgeEntry::Retired => object(&[
            ("eventId", u64_text(row.event_id.get())),
            ("edge", u64_text(row.edge.get())),
            ("src", u64_text(row.src.get())),
            ("dst", u64_text(row.dst.get())),
            ("entry", escape("retired")),
        ]),
    }
}

fn text_edge_history(rows: &[EdgeRow]) -> String {
    rows.iter()
        .map(|row| match &row.entry {
            EdgeEntry::Linked { kind } => format!(
                "{} {} {} {} linked {}",
                row.event_id.get(),
                row.edge.get(),
                row.src.get(),
                row.dst.get(),
                kind
            ),
            EdgeEntry::Retired => format!(
                "{} {} {} {} retired",
                row.event_id.get(),
                row.edge.get(),
                row.src.get(),
                row.dst.get()
            ),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn render(json_mode: bool, json: &str, text: &str) -> String {
    if json_mode {
        let mut out = String::from(json);
        out.push('\n');
        out
    } else {
        let mut out = String::from(text);
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out
    }
}

fn text_kinds(kinds: &[String]) -> String {
    kinds.join("\n")
}

fn text_ids(ids: &[u64]) -> String {
    ids.iter()
        .map(|id| id.to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

fn text_nodes(nodes: &[NodeView]) -> String {
    nodes.iter().map(text_node).collect::<Vec<_>>().join("\n")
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
        Some(key) => format!("{} {} {}", view.node.get(), key, kinds),
        None => format!("{} {}", view.node.get(), kinds),
    }
}

fn text_edges(state: &State, edges: &[EdgeView]) -> String {
    edges
        .iter()
        .map(|view| text_edge(state, view))
        .collect::<Vec<_>>()
        .join("\n")
}

fn text_edge(state: &State, view: &EdgeView) -> String {
    format!(
        "{} {} {} {} {} {}",
        view.edge.get(),
        view.src.get(),
        view.dst.get(),
        view.kind,
        text_key(node_key(state, view.src)),
        text_key(node_key(state, view.dst))
    )
}

fn text_key(key: Option<String>) -> String {
    match key {
        Some(text) => text,
        None => String::from("-"),
    }
}

fn text_claims(claims: &[ClaimRow]) -> String {
    claims
        .iter()
        .map(|row| {
            format!(
                "{} {} {} {} {}",
                row.claim.get(),
                row.node.get(),
                row.holder,
                claim_status(row.status),
                row.expires_at
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn text_events(events: &[LogEvent]) -> String {
    events
        .iter()
        .map(|event| {
            format!(
                "{} {} {}",
                event.seq,
                event.timestamp,
                payload_hex(&event.payload)
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn payload_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(hex_digit(byte >> 4));
        out.push(hex_digit(byte & 0x0F));
    }
    out
}

fn hex_digit(n: u8) -> char {
    if n < 10 {
        char::from(b'0' + n)
    } else {
        char::from(b'a' + (n - 10))
    }
}

fn open_graph(dir: &Path) -> Graph {
    match Graph::open_shared_with_clock(dir, FixedClock::new(10)) {
        Ok(graph) => graph,
        Err(_) => panic!("open"),
    }
}

fn view_state(graph: &Graph, as_of: Option<u64>) -> State {
    match as_of {
        Some(id) => match graph.as_of(EventId::new(id)) {
            Ok(state) => state,
            Err(_) => panic!("as-of"),
        },
        None => match graph.state() {
            Some(state) => state.clone(),
            None => panic!("state"),
        },
    }
}

fn view_ts(state: &State, graph: &Graph) -> i64 {
    observation_time(state, graph.now_ms(), false)
}

fn window_items<T>(
    items: Vec<T>,
    limit: Option<usize>,
    tail: Option<usize>,
) -> (Vec<T>, Option<u64>, Option<bool>) {
    let total = items.len() as u64;
    if let Some(count) = limit {
        let truncated = items.len() > count;
        return (
            items.into_iter().take(count).collect(),
            Some(total),
            Some(truncated),
        );
    }
    if let Some(count) = tail {
        let truncated = items.len() > count;
        let skip = items.len().saturating_sub(count);
        return (
            items.into_iter().skip(skip).collect(),
            Some(total),
            Some(truncated),
        );
    }
    (items, None, None)
}

fn seed_empty(dir: &Path) {
    assert_ok(&run(dir, &["init"]));
}

fn seed_one(dir: &Path) {
    assert_ok(&run(dir, &["init"]));
    assert_ok(&run(dir, &["vocab", "add", "task"]));
    assert_ok(&run(
        dir,
        &["node", "create", "--key", "only", "--kind", "task"],
    ));
}

fn seed_many(dir: &Path) {
    assert_ok(&run(dir, &["init"]));
    let mut ops = vec![
        String::from("{\"op\":\"addKind\",\"kind\":\"task\"}"),
        String::from("{\"op\":\"addKind\",\"kind\":\"depends\"}"),
        String::from("{\"op\":\"addKind\",\"kind\":\"note\"}"),
        String::from("{\"op\":\"addKind\",\"kind\":\"gone\"}"),
    ];
    let mut index = 0usize;
    while index < 24 {
        ops.push(format!(
            "{{\"op\":\"createNode\",\"key\":\"k{index}\",\"kind\":\"task\",\"value\":\"v{index}\"}}"
        ));
        index += 1;
    }
    ops.push(String::from(
        "{\"op\":\"setNodeKind\",\"nodeKey\":\"k0\",\"kind\":\"note\",\"value\":\"n\"}",
    ));
    ops.push(String::from(
        "{\"op\":\"createEdge\",\"srcKey\":\"k1\",\"dstKey\":\"k0\",\"kind\":\"depends\"}",
    ));
    ops.push(String::from(
        "{\"op\":\"createEdge\",\"srcKey\":\"k2\",\"dstKey\":\"k1\",\"kind\":\"depends\"}",
    ));
    ops.push(String::from(
        "{\"op\":\"acquireClaim\",\"nodeKey\":\"k0\",\"holder\":\"ann\",\"expiresAt\":1000}",
    ));
    ops.push(String::from(
        "{\"op\":\"acquireClaim\",\"nodeKey\":\"k3\",\"holder\":\"bob\",\"expiresAt\":1000}",
    ));
    ops.push(String::from("{\"op\":\"retireNode\",\"nodeKey\":\"k4\"}"));
    ops.push(String::from("{\"op\":\"retireKind\",\"kind\":\"gone\"}"));
    ops.push(String::from(
        "{\"op\":\"unsetNodeKind\",\"nodeKey\":\"k0\",\"kind\":\"note\"}",
    ));
    let body = format!("[{}]", ops.join(","));
    assert_ok(&run_stdin(dir, &["batch"], Some(&body)));
    retire_first_claim_and_edge(dir);
}

fn retire_first_claim_and_edge(dir: &Path) {
    let (edge, claim, second_edge) = seed_ids(dir);
    assert_ok(&run(dir, &["edge", "label", edge.as_str(), "note"]));
    assert_ok(&run(dir, &["claim", "retire", claim.as_str()]));
    assert_ok(&run(dir, &["edge", "retire", second_edge.as_str()]));
}

fn seed_ids(dir: &Path) -> (String, String, String) {
    let graph = open_graph(dir);
    let state = view_state(&graph, None);
    let edge = match state.edges().first() {
        Some(row) => row.edge.get().to_string(),
        None => panic!("edge"),
    };
    let second_edge = match state.edges().get(1) {
        Some(row) => row.edge.get().to_string(),
        None => panic!("edge2"),
    };
    let claim = match state.claims().iter().find(|row| row.holder == "bob") {
        Some(row) => row.claim.get().to_string(),
        None => panic!("claim"),
    };
    (edge, claim, second_edge)
}

fn compare_stdout(dir: &Path, args: &[&str], expected: &str) {
    let output = run(dir, args);
    assert_ok(&output);
    if output.stdout != expected.as_bytes() {
        panic!(
            "bytes {:?} got {:?} want {:?}",
            args,
            String::from_utf8_lossy(&output.stdout),
            expected
        );
    }
}

fn both_formats(dir: &Path, args: &[&str], json: &str, text: &str) {
    compare_stdout(dir, args, &render(true, json, text));
    let mut text_args = vec!["--format", "text"];
    text_args.extend_from_slice(args);
    compare_stdout(dir, &text_args, &render(false, json, text));
}

fn check_vocab(dir: &Path, as_of: Option<u64>) {
    let graph = open_graph(dir);
    let state = view_state(&graph, as_of);
    let kinds = kinds_of(&state);
    let mut args = Vec::new();
    let as_of_text;
    if let Some(id) = as_of {
        as_of_text = id.to_string();
        args.push("--as-of");
        args.push(as_of_text.as_str());
    }
    args.extend(["vocab", "list"]);
    both_formats(dir, &args, &kinds_json(&kinds), &text_kinds(&kinds));
}

fn check_nodes(
    dir: &Path,
    command: &[&str],
    as_of: Option<u64>,
    limit: Option<usize>,
    tail: Option<usize>,
    ids_only: bool,
) {
    let graph = open_graph(dir);
    let state = view_state(&graph, as_of);
    let unknown = unknown_kinds(&state, &[]);
    let nodes = node_command_views(command, &state, &graph);
    let (nodes, total, truncated) = window_items(nodes, limit, tail);
    let meta = ListMeta {
        total,
        truncated,
        unknown_kinds: &unknown,
    };
    let args = node_args(command, as_of, limit, tail, ids_only);
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    if ids_only {
        let ids: Vec<u64> = nodes.iter().map(|view| view.node.get()).collect();
        both_formats(dir, &arg_refs, &ids_json(&ids, meta), &text_ids(&ids));
        return;
    }
    both_formats(
        dir,
        &arg_refs,
        &nodes_json(&nodes, meta),
        &text_nodes(&nodes),
    );
}

fn node_command_views(command: &[&str], state: &State, graph: &Graph) -> Vec<NodeView> {
    match command {
        ["node", "list"] => nodes_filtered(state, &[], &[], &[], None, None),
        ["node", "ready"] => ready_filtered(state, view_ts(state, graph), &[], &[], &[], &[], &[]),
        ["node", "unclaimed"] => unclaimed_filtered(state, view_ts(state, graph), &[], &[]),
        _ => panic!("node command"),
    }
}

fn node_args(
    command: &[&str],
    as_of: Option<u64>,
    limit: Option<usize>,
    tail: Option<usize>,
    ids_only: bool,
) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(id) = as_of {
        args.push(String::from("--as-of"));
        args.push(id.to_string());
    }
    for part in command {
        args.push(String::from(*part));
    }
    if let Some(count) = limit {
        args.push(String::from("--limit"));
        args.push(count.to_string());
    }
    if let Some(count) = tail {
        args.push(String::from("--tail"));
        args.push(count.to_string());
    }
    if ids_only {
        args.push(String::from("--ids-only"));
    }
    args
}

fn check_edges(
    dir: &Path,
    as_of: Option<u64>,
    limit: Option<usize>,
    tail: Option<usize>,
    ids_only: bool,
) {
    let graph = open_graph(dir);
    let state = view_state(&graph, as_of);
    let unknown = unknown_kinds(&state, &[]);
    let edges = edges_filtered(&state, None, None, None);
    let (edges, total, truncated) = window_items(edges, limit, tail);
    let meta = ListMeta {
        total,
        truncated,
        unknown_kinds: &unknown,
    };
    let args = node_args(&["edge", "list"], as_of, limit, tail, ids_only);
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    if ids_only {
        let ids: Vec<u64> = edges.iter().map(|view| view.edge.get()).collect();
        both_formats(dir, &arg_refs, &ids_json(&ids, meta), &text_ids(&ids));
        return;
    }
    both_formats(
        dir,
        &arg_refs,
        &edges_json(&state, &edges, meta),
        &text_edges(&state, &edges),
    );
}

fn check_claims(dir: &Path, as_of: Option<u64>) {
    let graph = open_graph(dir);
    let state = view_state(&graph, as_of);
    let unknown = unknown_kinds(&state, &[]);
    let claims = claims_filtered(&state, view_ts(&state, &graph), None);
    let args = node_args(&["claim", "list"], as_of, None, None, false);
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    both_formats(
        dir,
        &arg_refs,
        &claims_json(&claims, &unknown),
        &text_claims(&claims),
    );
}

fn check_events(
    dir: &Path,
    as_of: Option<u64>,
    after: Option<u64>,
    limit: Option<usize>,
    tail: Option<usize>,
) {
    let graph = open_graph(dir);
    let mut events = graph.log_events();
    if let Some(id) = as_of {
        events.retain(|event| event.seq <= id);
    }
    if let Some(id) = after {
        events.retain(|event| event.seq > id);
    }
    let (events, total, truncated) = window_items(events, limit, tail);
    let meta = ListMeta {
        total,
        truncated,
        unknown_kinds: &[],
    };
    let args = event_args(as_of, after, limit, tail);
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    both_formats(
        dir,
        &arg_refs,
        &events_json(&events, meta),
        &text_events(&events),
    );
}

fn event_args(
    as_of: Option<u64>,
    after: Option<u64>,
    limit: Option<usize>,
    tail: Option<usize>,
) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(id) = as_of {
        args.push(String::from("--as-of"));
        args.push(id.to_string());
    }
    args.push(String::from("event"));
    args.push(String::from("list"));
    if let Some(id) = after {
        args.push(String::from("--after"));
        args.push(id.to_string());
    }
    if let Some(count) = limit {
        args.push(String::from("--limit"));
        args.push(count.to_string());
    }
    if let Some(count) = tail {
        args.push(String::from("--tail"));
        args.push(count.to_string());
    }
    args
}

fn check_unknown(dir: &Path) {
    let graph = open_graph(dir);
    let state = view_state(&graph, None);
    let unknown = unknown_kinds(&state, &["missing"]);
    both_formats(
        dir,
        &["unknown-kinds", "--kind", "missing"],
        &kinds_json(&unknown),
        &text_kinds(&unknown),
    );
}

fn check_histories(dir: &Path, node: u64, edge: u64, claim: u64) {
    let graph = open_graph(dir);
    let state = view_state(&graph, None);
    let rows: Vec<_> = state
        .nodes()
        .iter()
        .filter(|row| row.node.get() == node)
        .cloned()
        .collect();
    let kinds: Vec<_> = state
        .node_kinds()
        .iter()
        .filter(|row| row.node.get() == node)
        .cloned()
        .collect();
    let node_id = node.to_string();
    both_formats(
        dir,
        &["node", "history", node_id.as_str()],
        &node_history_json(&rows, &kinds),
        &text_node_history(&rows, &kinds),
    );
    let edge_rows: Vec<_> = state
        .edges()
        .iter()
        .filter(|row| row.edge.get() == edge)
        .cloned()
        .collect();
    let edge_id = edge.to_string();
    both_formats(
        dir,
        &["edge", "history", edge_id.as_str()],
        &edge_history_json(&edge_rows),
        &text_edge_history(&edge_rows),
    );
    let claim_rows: Vec<_> = state
        .claims()
        .iter()
        .filter(|row| row.claim.get() == claim)
        .cloned()
        .collect();
    let claim_id = claim.to_string();
    both_formats(
        dir,
        &["claim", "history", claim_id.as_str()],
        &claim_history_json(&claim_rows),
        &text_claims(&claim_rows),
    );
}

fn check_all_lists(dir: &Path) {
    check_vocab(dir, None);
    check_vocab(dir, Some(3));
    check_nodes(dir, &["node", "list"], None, None, None, false);
    check_nodes(dir, &["node", "list"], None, Some(1), None, false);
    check_nodes(dir, &["node", "list"], None, None, Some(2), false);
    check_nodes(dir, &["node", "list"], Some(8), None, None, false);
    check_nodes(dir, &["node", "list"], None, None, None, true);
    check_nodes(dir, &["node", "ready"], None, None, None, false);
    check_nodes(dir, &["node", "ready"], None, Some(1), None, false);
    check_nodes(dir, &["node", "unclaimed"], None, None, None, false);
    check_nodes(dir, &["node", "unclaimed"], Some(8), Some(1), None, true);
    check_edges(dir, None, None, None, false);
    check_edges(dir, None, Some(1), None, false);
    check_edges(dir, Some(8), None, Some(1), true);
    check_claims(dir, None);
    check_claims(dir, Some(8));
    check_events(dir, None, None, None, None);
    check_events(dir, None, None, Some(1), None);
    check_events(dir, None, None, None, Some(2));
    check_events(dir, Some(6), Some(1), None, Some(2));
    check_unknown(dir);
}

fn first_ids(dir: &Path) -> (u64, u64, u64) {
    let graph = open_graph(dir);
    let state = view_state(&graph, None);
    let node = match state.nodes().first() {
        Some(row) => row.node.get(),
        None => panic!("node"),
    };
    let edge = match state.edges().first() {
        Some(row) => row.edge.get(),
        None => panic!("edge"),
    };
    let claim = match state.claims().first() {
        Some(row) => row.claim.get(),
        None => panic!("claim"),
    };
    (node, edge, claim)
}

#[test]
fn many_list_bytes_match_legacy_renderer() {
    let temp = TempDir::new();
    let store = temp.store();
    seed_many(store.as_path());
    check_all_lists(store.as_path());
    let (node, edge, claim) = first_ids(store.as_path());
    check_histories(store.as_path(), node, edge, claim);
}

#[test]
fn empty_list_bytes_match_legacy_renderer() {
    let temp = TempDir::new();
    let store = temp.store();
    seed_empty(store.as_path());
    check_vocab(store.as_path(), None);
    check_nodes(store.as_path(), &["node", "list"], None, None, None, false);
    check_nodes(store.as_path(), &["node", "ready"], None, None, None, false);
    check_nodes(
        store.as_path(),
        &["node", "unclaimed"],
        None,
        None,
        None,
        false,
    );
    check_edges(store.as_path(), None, None, None, false);
    check_claims(store.as_path(), None);
    check_events(store.as_path(), None, None, None, None);
    check_events(store.as_path(), None, Some(1), None, None);
    check_unknown(store.as_path());
}

#[test]
fn single_item_list_bytes_match_legacy_renderer() {
    let temp = TempDir::new();
    let store = temp.store();
    seed_one(store.as_path());
    check_vocab(store.as_path(), None);
    check_nodes(store.as_path(), &["node", "list"], None, None, None, false);
    check_nodes(store.as_path(), &["node", "list"], None, None, None, true);
    check_nodes(store.as_path(), &["node", "ready"], None, None, None, false);
    check_nodes(
        store.as_path(),
        &["node", "unclaimed"],
        None,
        None,
        None,
        false,
    );
    check_edges(store.as_path(), None, None, None, false);
    check_claims(store.as_path(), None);
    check_events(store.as_path(), None, Some(2), Some(1), None);
    let graph = open_graph(store.as_path());
    let state = view_state(&graph, None);
    let node = match state.nodes().first() {
        Some(row) => row.node.get(),
        None => panic!("node"),
    };
    let rows: Vec<_> = state
        .nodes()
        .iter()
        .filter(|row| row.node.get() == node)
        .cloned()
        .collect();
    let kinds: Vec<_> = state
        .node_kinds()
        .iter()
        .filter(|row| row.node.get() == node)
        .cloned()
        .collect();
    let node_id = node.to_string();
    both_formats(
        store.as_path(),
        &["node", "history", node_id.as_str()],
        &node_history_json(&rows, &kinds),
        &text_node_history(&rows, &kinds),
    );
}

#[test]
fn query_failure_writes_no_stdout() {
    let temp = TempDir::new();
    let store = temp.store();
    seed_empty(store.as_path());
    let missing = run(store.as_path(), &["node", "get", "99"]);
    if missing.status.code() != Some(3) {
        panic!("exit {}", String::from_utf8_lossy(&missing.stderr));
    }
    if !missing.stdout.is_empty() {
        panic!("stdout {}", String::from_utf8_lossy(&missing.stdout));
    }
    if !String::from_utf8_lossy(&missing.stderr).contains("\"code\":\"notFound\"") {
        panic!("stderr {}", String::from_utf8_lossy(&missing.stderr));
    }
    let history = run(store.as_path(), &["node", "history", "99"]);
    if history.status.code() != Some(3) {
        panic!("history exit {}", String::from_utf8_lossy(&history.stderr));
    }
    if !history.stdout.is_empty() {
        panic!(
            "history stdout {}",
            String::from_utf8_lossy(&history.stdout)
        );
    }
}

fn check_text_and_json_lists(dir: &Path) {
    check_vocab(dir, None);
    check_nodes(dir, &["node", "list"], None, None, None, false);
    check_nodes(dir, &["node", "list"], None, None, None, true);
    check_nodes(dir, &["node", "ready"], None, None, None, false);
    check_nodes(dir, &["node", "unclaimed"], None, None, None, false);
    check_edges(dir, None, None, None, false);
    check_edges(dir, None, None, None, true);
    check_claims(dir, None);
    check_events(dir, None, None, None, None);
    check_unknown_named(dir, "missing\n");
}

fn check_unknown_named(dir: &Path, kind: &str) {
    let graph = open_graph(dir);
    let state = view_state(&graph, None);
    let unknown = unknown_kinds(&state, &[kind]);
    both_formats(
        dir,
        &["unknown-kinds", "--kind", kind],
        &kinds_json(&unknown),
        &text_kinds(&unknown),
    );
}

fn seed_newline_nodes(dir: &Path, values: &[&str]) {
    assert_ok(&run(dir, &["init"]));
    assert_ok(&run(dir, &["vocab", "add", "task\n"]));
    for value in values {
        assert_ok(&run(
            dir,
            &["node", "create", "--kind", "task\n", "--value", value],
        ));
    }
}

fn seed_newline_graph(dir: &Path, last_value: &str, middle_value: &str) {
    assert_ok(&run(dir, &["init"]));
    assert_ok(&run(dir, &["vocab", "add", "task\n"]));
    assert_ok(&run(dir, &["vocab", "add", "rel\n"]));
    assert_ok(&run(
        dir,
        &[
            "node",
            "create",
            "--key",
            "a\n",
            "--kind",
            "task\n",
            "--value",
            middle_value,
        ],
    ));
    assert_ok(&run(
        dir,
        &[
            "node", "create", "--key", "b\n", "--kind", "task\n", "--value", last_value,
        ],
    ));
    assert_ok(&run(
        dir,
        &[
            "edge",
            "record",
            "--src-key",
            "a\n",
            "--dst-key",
            "b\n",
            "rel\n",
        ],
    ));
    assert_ok(&run(
        dir,
        &[
            "claim",
            "acquire",
            "--node-key",
            "b\n",
            "hold\n",
            "--expires-at",
            "1000",
        ],
    ));
}

fn check_seeded_histories(dir: &Path) {
    let (node, edge, claim) = first_ids(dir);
    check_histories(dir, node, edge, claim);
}

#[test]
fn trailing_newline_only_item_matches_legacy_renderer() {
    let temp = TempDir::new();
    let store = temp.store();
    seed_newline_nodes(store.as_path(), &["only\n"]);
    check_text_and_json_lists(store.as_path());
    let graph = open_graph(store.as_path());
    let state = view_state(&graph, None);
    let node = match state.nodes().first() {
        Some(row) => row.node.get(),
        None => panic!("node"),
    };
    check_histories_node_only(store.as_path(), node);
}

fn check_histories_node_only(dir: &Path, node: u64) {
    let graph = open_graph(dir);
    let state = view_state(&graph, None);
    let rows: Vec<_> = state
        .nodes()
        .iter()
        .filter(|row| row.node.get() == node)
        .cloned()
        .collect();
    let kinds: Vec<_> = state
        .node_kinds()
        .iter()
        .filter(|row| row.node.get() == node)
        .cloned()
        .collect();
    let node_id = node.to_string();
    both_formats(
        dir,
        &["node", "history", node_id.as_str()],
        &node_history_json(&rows, &kinds),
        &text_node_history(&rows, &kinds),
    );
}

#[test]
fn trailing_newline_last_item_matches_legacy_renderer() {
    let temp = TempDir::new();
    let store = temp.store();
    seed_newline_graph(store.as_path(), "last\n", "mid");
    check_text_and_json_lists(store.as_path());
    check_seeded_histories(store.as_path());
}

#[test]
fn trailing_newline_middle_item_matches_legacy_renderer() {
    let temp = TempDir::new();
    let store = temp.store();
    seed_newline_graph(store.as_path(), "last", "mid\n");
    check_text_and_json_lists(store.as_path());
    check_seeded_histories(store.as_path());
}

#[test]
fn escaped_and_utf8_values_match_legacy_renderer() {
    let temp = TempDir::new();
    let store = temp.store();
    assert_ok(&run(store.as_path(), &["init"]));
    assert_ok(&run(store.as_path(), &["vocab", "add", "task"]));
    let value = "q\"b\\\t\u{7}é優先😀";
    assert_ok(&run(
        store.as_path(),
        &[
            "node", "create", "--key", "k\"\\\t", "--kind", "task", "--value", value,
        ],
    ));
    check_text_and_json_lists(store.as_path());
    let graph = open_graph(store.as_path());
    let state = view_state(&graph, None);
    let node = match state.nodes().first() {
        Some(row) => row.node.get(),
        None => panic!("node"),
    };
    check_histories_node_only(store.as_path(), node);
}

#[test]
fn large_list_output_matches_legacy_renderer() {
    let temp = TempDir::new();
    let store = temp.store();
    assert_ok(&run(store.as_path(), &["init"]));
    assert_ok(&run(store.as_path(), &["vocab", "add", "task"]));
    let value = "v".repeat(200);
    let mut index = 0usize;
    while index < 60 {
        assert_ok(&run(
            store.as_path(),
            &["node", "create", "--kind", "task", "--value", &value],
        ));
        index += 1;
    }
    let json = run(store.as_path(), &["node", "list"]);
    assert_ok(&json);
    if json.stdout.len() <= 8192 {
        panic!("json bytes {}", json.stdout.len());
    }
    let text = run(store.as_path(), &["--format", "text", "node", "list"]);
    assert_ok(&text);
    if text.stdout.len() <= 8192 {
        panic!("text bytes {}", text.stdout.len());
    }
    check_nodes(store.as_path(), &["node", "list"], None, None, None, false);
    check_events(store.as_path(), None, None, None, None);
}
