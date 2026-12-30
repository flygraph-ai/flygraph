use crate::args::Format;
use crate::json::{array, bool_text, escape, i64_text, object, opt_string, string_list, u64_text};
use flygraph_core::{
    ClaimRow, ClaimStatus, EdgeEntry, EdgeRow, EdgeView, LogEvent, NodeAction, NodeKindAction,
    NodeKindRow, NodeRow, NodeView, Op, Record, State, V1Export, V1TimedOp, decode_record,
    node_key, observed_claim_status,
};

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
    let items: Vec<String> = repairs.iter().map(repair_json).collect();
    array(&items)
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

pub fn kinds_json(kinds: &[String]) -> String {
    object(&[("ok", bool_text(true)), ("kinds", string_list(kinds))])
}

pub struct ListMeta<'a> {
    pub total: Option<u64>,
    pub truncated: Option<bool>,
    pub unknown_kinds: &'a [String],
}

pub fn nodes_json(nodes: &[NodeView], meta: ListMeta<'_>) -> String {
    let items: Vec<String> = nodes.iter().map(node_json).collect();
    list_json("nodes", array(&items), meta)
}

pub fn ids_json(ids: &[u64], meta: ListMeta<'_>) -> String {
    let items: Vec<String> = ids.iter().map(|id| u64_text(*id)).collect();
    list_json("ids", array(&items), meta)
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

pub fn edges_json(state: &State, edges: &[EdgeView], meta: ListMeta<'_>) -> String {
    let items: Vec<String> = edges.iter().map(|view| edge_json(state, view)).collect();
    list_json("edges", array(&items), meta)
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

pub fn claims_json(claims: &[ClaimRow], unknown_kinds: &[String]) -> String {
    let items: Vec<String> = claims.iter().map(claim_json).collect();
    let mut fields = vec![("ok", bool_text(true)), ("claims", array(&items))];
    if !unknown_kinds.is_empty() {
        fields.push(("unknownKinds", string_list(unknown_kinds)));
    }
    object(&fields)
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

pub fn events_json(events: &[LogEvent], meta: ListMeta<'_>) -> String {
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

pub fn batch_json(ids: &[u64], repairs: &[flygraph_core::Repair]) -> String {
    let items: Vec<String> = ids.iter().map(|id| u64_text(*id)).collect();
    object(&[
        ("ok", bool_text(true)),
        ("ids", array(&items)),
        ("repairs", repairs_json(repairs)),
    ])
}

pub fn export_v1_json(exported: &V1Export) -> String {
    let items: Vec<String> = exported.ops.iter().map(timed_op_json).collect();
    object(&[
        ("ok", bool_text(true)),
        ("genesisTime", i64_text(exported.genesis_time)),
        ("ops", array(&items)),
    ])
}

fn timed_op_json(item: &V1TimedOp) -> String {
    let mut fields = vec![("time", i64_text(item.time))];
    push_op_fields(&mut fields, &item.op);
    object(&fields)
}

pub fn export_v1_text(exported: &V1Export) -> String {
    let mut lines = vec![format!("genesisTime {}", exported.genesis_time)];
    for item in &exported.ops {
        lines.push(timed_op_json(item));
    }
    lines.join("\n")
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

pub fn node_history_json(rows: &[NodeRow], kinds: &[NodeKindRow]) -> String {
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

pub fn text_node_history(rows: &[NodeRow], kinds: &[NodeKindRow]) -> String {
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

pub fn claim_history_json(rows: &[ClaimRow]) -> String {
    let items: Vec<String> = rows.iter().map(claim_json).collect();
    object(&[("ok", bool_text(true)), ("history", array(&items))])
}

pub fn edge_history_json(rows: &[EdgeRow]) -> String {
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

pub fn text_edge_history(rows: &[EdgeRow]) -> String {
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

pub fn render(format: Format, json: &str, text: &str) -> String {
    match format {
        Format::Json => {
            let mut out = String::from(json);
            out.push('\n');
            out
        }
        Format::Text => {
            let mut out = String::from(text);
            if !out.ends_with('\n') {
                out.push('\n');
            }
            out
        }
    }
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

pub fn text_kinds(kinds: &[String]) -> String {
    kinds.join("\n")
}

pub fn text_ids(ids: &[u64]) -> String {
    ids.iter()
        .map(|id| id.to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn text_nodes(nodes: &[NodeView]) -> String {
    nodes.iter().map(text_node).collect::<Vec<_>>().join("\n")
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

pub fn text_edges(state: &State, edges: &[EdgeView]) -> String {
    edges
        .iter()
        .map(|view| text_edge(state, view))
        .collect::<Vec<_>>()
        .join("\n")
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

pub fn text_claims(claims: &[ClaimRow]) -> String {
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

pub fn text_events(events: &[LogEvent]) -> String {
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

pub fn text_ids_line(ids: &[u64], repairs: &[flygraph_core::Repair]) -> String {
    format!("{}\n{}", text_ids(ids), text_repairs(repairs))
}

pub fn text_entity(id: u64, kind: &str) -> String {
    format!("{id} {kind}")
}
