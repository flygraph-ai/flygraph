use crate::args::Format;
use crate::json::{array, bool_text, escape, i64_text, object, opt_string, string_list, u64_text};
use flygraph_core::{
    ClaimRow, ClaimStatus, EdgeEntry, EdgeRow, EdgeView, Event, NodeAction, NodeRow, NodeView,
};

pub fn ok_id(id: u64) -> String {
    object(&[("ok", bool_text(true)), ("id", u64_text(id))])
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

pub fn edges_json(edges: &[EdgeView], meta: ListMeta<'_>) -> String {
    let items: Vec<String> = edges.iter().map(edge_json).collect();
    list_json("edges", array(&items), meta)
}

pub fn edge_json(view: &EdgeView) -> String {
    object(&[
        ("edge", u64_text(view.edge.get())),
        ("src", u64_text(view.src.get())),
        ("dst", u64_text(view.dst.get())),
        ("kind", escape(&view.kind)),
    ])
}

pub fn edge_get_json(view: &EdgeView) -> String {
    object(&[
        ("ok", bool_text(true)),
        ("edge", u64_text(view.edge.get())),
        ("src", u64_text(view.src.get())),
        ("dst", u64_text(view.dst.get())),
        ("kind", escape(&view.kind)),
    ])
}

pub fn claims_json(claims: &[ClaimRow]) -> String {
    let items: Vec<String> = claims.iter().map(claim_json).collect();
    object(&[("ok", bool_text(true)), ("claims", array(&items))])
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

pub fn claim_get_json(row: &ClaimRow) -> String {
    object(&[
        ("ok", bool_text(true)),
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

pub fn events_json(events: &[Event]) -> String {
    let items: Vec<String> = events.iter().map(event_json).collect();
    object(&[("ok", bool_text(true)), ("events", array(&items))])
}

fn event_json(event: &Event) -> String {
    object(&[
        ("id", u64_text(event.id.get())),
        ("time", i64_text(event.time)),
        ("payload", escape(&payload_hex(&event.payload))),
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

pub fn node_history_json(rows: &[NodeRow]) -> String {
    let items: Vec<String> = rows.iter().map(node_row_json).collect();
    object(&[("ok", bool_text(true)), ("history", array(&items))])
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

pub fn text_node_history(rows: &[NodeRow]) -> String {
    rows.iter()
        .map(|row| match &row.action {
            NodeAction::Create { key: Some(key) } => {
                format!("{} {} create {}", row.event_id.get(), row.node.get(), key)
            }
            NodeAction::Create { key: None } => {
                format!("{} {} create", row.event_id.get(), row.node.get())
            }
            NodeAction::Retire => {
                format!("{} {} retire", row.event_id.get(), row.node.get())
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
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

pub fn text_ok_id(id: u64) -> String {
    format!("id {id}")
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

pub fn text_edges(edges: &[EdgeView]) -> String {
    edges
        .iter()
        .map(|view| {
            format!(
                "{} {} {} {}",
                view.edge.get(),
                view.src.get(),
                view.dst.get(),
                view.kind
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn text_edge(view: &EdgeView) -> String {
    format!(
        "{} {} {} {}",
        view.edge.get(),
        view.src.get(),
        view.dst.get(),
        view.kind
    )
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

pub fn text_claim(row: &ClaimRow) -> String {
    format!(
        "{} {} {} {} {}",
        row.claim.get(),
        row.node.get(),
        row.holder,
        claim_status(row.status),
        row.expires_at
    )
}

pub fn text_events(events: &[Event]) -> String {
    events
        .iter()
        .map(|event| {
            format!(
                "{} {} {}",
                event.id.get(),
                event.time,
                payload_hex(&event.payload)
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}
