use crate::json::{
    array, bool_text, escape, i64_text, object, opt_string, u64_text, write_escape,
    write_string_list,
};
use flygraph_core::{
    ClaimRow, ClaimStatus, EdgeEntry, EdgeRow, EdgeView, LogEvent, NodeAction, NodeKindAction,
    NodeKindRow, NodeRow, NodeView, Op, Record, State, V1Export, V1TimedOp, decode_record,
    node_key, observed_claim_status,
};
use std::io::{self, Write};

pub fn ok_id(id: u64, repairs: &[flygraph_core::Repair]) -> String {
    object(&[
        ("ok", bool_text(true)),
        ("id", u64_text(id)),
        ("repairs", repairs_json(repairs)),
    ])
}

pub fn status_json(dir: &str, last_id: u64, last_time: i64, now: i64, effective: i64) -> String {
    object(&[
        ("ok", bool_text(true)),
        ("dir", escape(dir)),
        ("lastId", u64_text(last_id)),
        ("lastTime", i64_text(last_time)),
        ("now", i64_text(now)),
        ("effectiveTime", i64_text(effective)),
        (
            "formatVersion",
            u64_text(u64::from(flygraph_core::FORMAT_VERSION)),
        ),
    ])
}

pub fn init_json(
    dir: &str,
    last_id: u64,
    last_time: i64,
    now: i64,
    effective: i64,
    created: bool,
    repairs: &[flygraph_core::Repair],
) -> String {
    object(&[
        ("ok", bool_text(true)),
        ("dir", escape(dir)),
        ("lastId", u64_text(last_id)),
        ("lastTime", i64_text(last_time)),
        ("now", i64_text(now)),
        ("effectiveTime", i64_text(effective)),
        (
            "formatVersion",
            u64_text(u64::from(flygraph_core::FORMAT_VERSION)),
        ),
        ("created", bool_text(created)),
        ("repairs", repairs_json(repairs)),
    ])
}

pub fn repairs_json(repairs: &[flygraph_core::Repair]) -> String {
    let mut items = Vec::new();
    for repair in repairs {
        items.push(repair_json(repair));
    }
    array(&items)
}

pub fn write_repairs_json(
    out: &mut impl Write,
    repairs: &[flygraph_core::Repair],
) -> io::Result<()> {
    out.write_all(b"[")?;
    for (index, repair) in repairs.iter().enumerate() {
        if index > 0 {
            out.write_all(b",")?;
        }
        out.write_all(repair_json(repair).as_bytes())?;
    }
    out.write_all(b"]")
}

fn repair_json(repair: &flygraph_core::Repair) -> String {
    match repair {
        flygraph_core::Repair::TruncatedTorn { bytes } => object(&[
            ("kind", escape("truncatedTorn")),
            ("bytes", u64_text(*bytes)),
        ]),
        flygraph_core::Repair::RecreatedLock => object(&[("kind", escape("recreatedLock"))]),
        flygraph_core::Repair::CompletedGenesis => object(&[("kind", escape("completedGenesis"))]),
    }
}

pub fn clock_json(now: i64, effective: i64, last_time: i64) -> String {
    object(&[
        ("ok", bool_text(true)),
        ("now", i64_text(now)),
        ("effectiveTime", i64_text(effective)),
        ("lastTime", i64_text(last_time)),
    ])
}

pub fn help_json(text: &str) -> String {
    object(&[("ok", bool_text(true)), ("help", escape(text))])
}

pub fn version_json() -> String {
    object(&[
        ("ok", bool_text(true)),
        ("name", escape("flygraph")),
        ("version", escape(env!("CARGO_PKG_VERSION"))),
    ])
}

pub fn write_kinds_json(out: &mut impl Write, kinds: &[String]) -> io::Result<()> {
    out.write_all(b"{\"ok\":true,\"kinds\":")?;
    write_string_list(out, kinds)?;
    out.write_all(b"}\n")
}

pub struct ListMeta<'a> {
    pub total: Option<u64>,
    pub truncated: Option<bool>,
    pub unknown_kinds: &'a [String],
}

pub fn write_nodes_json(
    out: &mut impl Write,
    nodes: &[NodeView],
    meta: ListMeta<'_>,
) -> io::Result<()> {
    write_list_json(out, "nodes", nodes, meta, node_json)
}

pub fn write_ids_json(out: &mut impl Write, ids: &[u64], meta: ListMeta<'_>) -> io::Result<()> {
    write_list_json(out, "ids", ids, meta, |id| u64_text(*id))
}

fn write_list_json<T>(
    out: &mut impl Write,
    key: &str,
    items: &[T],
    meta: ListMeta<'_>,
    encode: impl Fn(&T) -> String,
) -> io::Result<()> {
    out.write_all(b"{\"ok\":true,")?;
    write_escape(out, key)?;
    out.write_all(b":[")?;
    write_json_items(out, items, encode)?;
    out.write_all(b"]")?;
    write_list_meta(out, meta)?;
    out.write_all(b"}\n")
}

fn write_json_items<T>(
    out: &mut impl Write,
    items: &[T],
    encode: impl Fn(&T) -> String,
) -> io::Result<()> {
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            out.write_all(b",")?;
        }
        out.write_all(encode(item).as_bytes())?;
    }
    Ok(())
}

fn write_list_meta(out: &mut impl Write, meta: ListMeta<'_>) -> io::Result<()> {
    if let Some(total) = meta.total {
        out.write_all(b",\"total\":")?;
        out.write_all(u64_text(total).as_bytes())?;
    }
    if let Some(truncated) = meta.truncated {
        out.write_all(b",\"truncated\":")?;
        out.write_all(bool_text(truncated).as_bytes())?;
    }
    if !meta.unknown_kinds.is_empty() {
        out.write_all(b",\"unknownKinds\":")?;
        write_string_list(out, meta.unknown_kinds)?;
    }
    Ok(())
}

pub fn node_json(view: &NodeView) -> String {
    object(&[
        ("node", u64_text(view.node.get())),
        ("key", opt_string(&view.key)),
        ("kinds", kinds_json_array(&view.kinds)),
    ])
}

pub fn node_get_json(view: &NodeView) -> String {
    object(&[
        ("ok", bool_text(true)),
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

pub fn write_edges_json(
    out: &mut impl Write,
    state: &State,
    edges: &[EdgeView],
    meta: ListMeta<'_>,
) -> io::Result<()> {
    write_list_json(out, "edges", edges, meta, |view| edge_json(state, view))
}

pub fn edge_json(state: &State, view: &EdgeView) -> String {
    object(&[
        ("edge", u64_text(view.edge.get())),
        ("src", u64_text(view.src.get())),
        ("dst", u64_text(view.dst.get())),
        ("kind", escape(&view.kind)),
        ("srcKey", opt_string(&node_key(state, view.src))),
        ("dstKey", opt_string(&node_key(state, view.dst))),
    ])
}

pub fn edge_get_json(state: &State, view: &EdgeView) -> String {
    object(&[
        ("ok", bool_text(true)),
        ("edge", u64_text(view.edge.get())),
        ("src", u64_text(view.src.get())),
        ("dst", u64_text(view.dst.get())),
        ("kind", escape(&view.kind)),
        ("srcKey", opt_string(&node_key(state, view.src))),
        ("dstKey", opt_string(&node_key(state, view.dst))),
    ])
}

pub fn write_claims_json(
    out: &mut impl Write,
    claims: &[ClaimRow],
    unknown_kinds: &[String],
) -> io::Result<()> {
    let meta = ListMeta {
        total: None,
        truncated: None,
        unknown_kinds,
    };
    write_list_json(out, "claims", claims, meta, claim_json)
}

pub fn claim_json(row: &ClaimRow) -> String {
    object(&[
        ("eventId", u64_text(row.event_id.get())),
        ("claim", u64_text(row.claim.get())),
        ("node", u64_text(row.node.get())),
        ("holder", escape(&row.holder)),
        ("status", escape(claim_status(row.status))),
        ("expiresAt", i64_text(row.expires_at)),
    ])
}

pub fn claim_get_json(row: &ClaimRow, ts: i64) -> String {
    object(&[
        ("ok", bool_text(true)),
        ("eventId", u64_text(row.event_id.get())),
        ("claim", u64_text(row.claim.get())),
        ("node", u64_text(row.node.get())),
        ("holder", escape(&row.holder)),
        ("status", escape(observed_claim_status(row, ts).as_str())),
        ("expiresAt", i64_text(row.expires_at)),
    ])
}

fn claim_status(status: ClaimStatus) -> &'static str {
    match status {
        ClaimStatus::Leased => "leased",
        ClaimStatus::Retired => "retired",
    }
}

pub fn write_events_json(
    out: &mut impl Write,
    events: &[LogEvent],
    meta: ListMeta<'_>,
) -> io::Result<()> {
    write_list_json(out, "events", events, meta, event_json)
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

pub fn write_batch_json(
    out: &mut impl Write,
    ids: &[u64],
    repairs: &[flygraph_core::Repair],
) -> io::Result<()> {
    out.write_all(b"{\"ok\":true,\"ids\":[")?;
    write_json_items(out, ids, |id| u64_text(*id))?;
    out.write_all(b"],\"repairs\":")?;
    write_repairs_json(out, repairs)?;
    out.write_all(b"}\n")
}

pub fn write_export_v1_json(out: &mut impl Write, exported: &V1Export) -> io::Result<()> {
    out.write_all(b"{\"ok\":true,\"genesisTime\":")?;
    out.write_all(i64_text(exported.genesis_time).as_bytes())?;
    out.write_all(b",\"ops\":[")?;
    write_json_items(out, &exported.ops, timed_op_json)?;
    out.write_all(b"]}\n")
}

fn timed_op_json(item: &V1TimedOp) -> String {
    let mut fields = vec![("time", i64_text(item.time))];
    push_op_fields(&mut fields, &item.op);
    object(&fields)
}

pub fn write_export_v1_text(out: &mut impl Write, exported: &V1Export) -> io::Result<()> {
    out.write_all(format!("genesisTime {}", exported.genesis_time).as_bytes())?;
    let mut trailing = false;
    for item in &exported.ops {
        out.write_all(b"\n")?;
        let line = timed_op_json(item);
        trailing = line.ends_with('\n');
        out.write_all(line.as_bytes())?;
    }
    write_text_end(out, false, trailing)
}

pub fn entity_json(id: u64, kind: &str) -> String {
    object(&[
        ("ok", bool_text(true)),
        ("id", u64_text(id)),
        ("type", escape(kind)),
    ])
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

pub fn write_node_history_json(
    out: &mut impl Write,
    rows: &[NodeRow],
    kinds: &[NodeKindRow],
) -> io::Result<()> {
    let items = node_history_items(rows, kinds);
    out.write_all(b"{\"ok\":true,\"history\":[")?;
    write_json_items(out, &items, |item| item.1.clone())?;
    out.write_all(b"]}\n")
}

fn node_history_items(rows: &[NodeRow], kinds: &[NodeKindRow]) -> Vec<(u64, String)> {
    let mut items: Vec<(u64, String)> = rows
        .iter()
        .map(|row| (row.event_id.get(), node_row_json(row)))
        .collect();
    for row in kinds {
        items.push((row.event_id.get(), node_kind_row_json(row)));
    }
    items.sort_by_key(|item| item.0);
    items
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

pub fn write_text_node_history(
    out: &mut impl Write,
    rows: &[NodeRow],
    kinds: &[NodeKindRow],
) -> io::Result<()> {
    let mut lines: Vec<(u64, String)> = rows
        .iter()
        .map(|row| (row.event_id.get(), text_node_row(row)))
        .collect();
    for row in kinds {
        lines.push((row.event_id.get(), text_node_kind_row(row)));
    }
    lines.sort_by_key(|item| item.0);
    write_text_items(out, &lines, |item| item.1.clone())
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

pub fn write_claim_history_json(out: &mut impl Write, rows: &[ClaimRow]) -> io::Result<()> {
    out.write_all(b"{\"ok\":true,\"history\":[")?;
    write_json_items(out, rows, claim_json)?;
    out.write_all(b"]}\n")
}

pub fn write_edge_history_json(out: &mut impl Write, rows: &[EdgeRow]) -> io::Result<()> {
    out.write_all(b"{\"ok\":true,\"history\":[")?;
    write_json_items(out, rows, edge_row_json)?;
    out.write_all(b"]}\n")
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

pub fn write_text_edge_history(out: &mut impl Write, rows: &[EdgeRow]) -> io::Result<()> {
    write_text_items(out, rows, text_edge_row)
}

fn text_edge_row(row: &EdgeRow) -> String {
    match &row.entry {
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
    }
}

pub fn write_json_body(out: &mut impl Write, json: &str) -> io::Result<()> {
    out.write_all(json.as_bytes())?;
    out.write_all(b"\n")
}

pub fn write_text_body(out: &mut impl Write, text: &str) -> io::Result<()> {
    out.write_all(text.as_bytes())?;
    if !text.ends_with('\n') {
        out.write_all(b"\n")?;
    }
    Ok(())
}

fn write_text_items<T>(
    out: &mut impl Write,
    items: &[T],
    encode: impl Fn(&T) -> String,
) -> io::Result<()> {
    let mut trailing = false;
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            out.write_all(b"\n")?;
        }
        let text = encode(item);
        trailing = text.ends_with('\n');
        out.write_all(text.as_bytes())?;
    }
    write_text_end(out, items.is_empty(), trailing)
}

fn write_text_end(out: &mut impl Write, empty: bool, trailing: bool) -> io::Result<()> {
    if empty || !trailing {
        out.write_all(b"\n")?;
    }
    Ok(())
}

pub fn text_ok_id(id: u64, repairs: &[flygraph_core::Repair]) -> String {
    format!("id {id}\n{}", text_repairs(repairs))
}

pub fn text_repairs(repairs: &[flygraph_core::Repair]) -> String {
    if repairs.is_empty() {
        return String::from("repairs");
    }
    let mut parts = vec![String::from("repairs")];
    for repair in repairs {
        match repair {
            flygraph_core::Repair::TruncatedTorn { bytes } => {
                parts.push(format!("truncatedTorn {bytes}"));
            }
            flygraph_core::Repair::RecreatedLock => parts.push(String::from("recreatedLock")),
            flygraph_core::Repair::CompletedGenesis => parts.push(String::from("completedGenesis")),
        }
    }
    parts.join(" ")
}

pub fn text_init(
    dir: &str,
    last_id: u64,
    last_time: i64,
    now: i64,
    effective: i64,
    created: bool,
    repairs: &[flygraph_core::Repair],
) -> String {
    format!(
        "{}\ncreated {created}\n{}",
        text_status(dir, last_id, last_time, now, effective),
        text_repairs(repairs)
    )
}

pub fn text_status(dir: &str, last_id: u64, last_time: i64, now: i64, effective: i64) -> String {
    format!(
        "dir {dir}\nlastId {last_id}\nlastTime {last_time}\nnow {now}\neffectiveTime {effective}\nformatVersion {}",
        flygraph_core::FORMAT_VERSION
    )
}

pub fn text_clock(now: i64, effective: i64, last_time: i64) -> String {
    format!("now {now}\neffectiveTime {effective}\nlastTime {last_time}")
}

pub fn write_text_kinds(out: &mut impl Write, kinds: &[String]) -> io::Result<()> {
    write_text_items(out, kinds, |kind| kind.clone())
}

pub fn write_text_ids(out: &mut impl Write, ids: &[u64]) -> io::Result<()> {
    write_text_items(out, ids, |id| id.to_string())
}

pub fn write_text_nodes(out: &mut impl Write, nodes: &[NodeView]) -> io::Result<()> {
    write_text_items(out, nodes, text_node)
}

pub fn text_node(view: &NodeView) -> String {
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

pub fn write_text_edges(out: &mut impl Write, state: &State, edges: &[EdgeView]) -> io::Result<()> {
    write_text_items(out, edges, |view| text_edge(state, view))
}

pub fn text_edge(state: &State, view: &EdgeView) -> String {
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

pub fn write_text_claims(out: &mut impl Write, claims: &[ClaimRow]) -> io::Result<()> {
    write_text_items(out, claims, text_claim_row)
}

fn text_claim_row(row: &ClaimRow) -> String {
    format!(
        "{} {} {} {} {}",
        row.claim.get(),
        row.node.get(),
        row.holder,
        claim_status(row.status),
        row.expires_at
    )
}

pub fn text_claim(row: &ClaimRow, ts: i64) -> String {
    format!(
        "{} {} {} {} {}",
        row.claim.get(),
        row.node.get(),
        row.holder,
        observed_claim_status(row, ts).as_str(),
        row.expires_at
    )
}

pub fn write_text_events(out: &mut impl Write, events: &[LogEvent]) -> io::Result<()> {
    write_text_items(out, events, text_event)
}

fn text_event(event: &LogEvent) -> String {
    format!(
        "{} {} {}",
        event.seq,
        event.timestamp,
        payload_hex(&event.payload)
    )
}

pub fn write_text_ids_line(
    out: &mut impl Write,
    ids: &[u64],
    repairs: &[flygraph_core::Repair],
) -> io::Result<()> {
    write_text_id_lines(out, ids)?;
    let repairs = text_repairs(repairs);
    out.write_all(repairs.as_bytes())?;
    write_text_end(out, false, repairs.ends_with('\n'))
}

fn write_text_id_lines(out: &mut impl Write, ids: &[u64]) -> io::Result<()> {
    if ids.is_empty() {
        return out.write_all(b"\n");
    }
    for id in ids {
        out.write_all(id.to_string().as_bytes())?;
        out.write_all(b"\n")?;
    }
    Ok(())
}

pub fn text_entity(id: u64, kind: &str) -> String {
    format!("{id} {kind}")
}
