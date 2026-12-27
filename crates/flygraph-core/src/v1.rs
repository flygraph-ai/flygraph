use crate::error::{CoreError, map_store};
use flygraph_spec::{ClaimId, Damage, EdgeId, HEADER_LEN, LogEvent, MAX_PAYLOAD, NodeId, Op};
use flygraph_store::read_v1_events;
use std::path::Path;

const TAG_GENESIS: u8 = 0x10;
const TAG_ADD_KIND: u8 = 0x11;
const TAG_RETIRE_KIND: u8 = 0x12;
const TAG_CREATE_NODE: u8 = 0x13;
const TAG_LABEL_NODE: u8 = 0x14;
const TAG_RETIRE_NODE: u8 = 0x15;
const TAG_CREATE_EDGE: u8 = 0x16;
const TAG_LABEL_EDGE: u8 = 0x17;
const TAG_RETIRE_EDGE: u8 = 0x18;
const TAG_ACQUIRE_CLAIM: u8 = 0x19;
const TAG_RETIRE_CLAIM: u8 = 0x1A;
const TAG_TRANSFER_CLAIM: u8 = 0x1B;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct V1Export {
    pub genesis_time: i64,
    pub ops: Vec<V1TimedOp>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct V1TimedOp {
    pub time: i64,
    pub op: Op,
}

enum V1Record {
    Genesis,
    Op(V1Op),
}

enum V1Op {
    AddKind {
        kind: String,
    },
    RetireKind {
        kind: String,
    },
    CreateNode {
        kind: String,
        value: Option<String>,
    },
    LabelNode {
        node: u64,
        kind: String,
        value: Option<String>,
    },
    RetireNode {
        node: u64,
    },
    CreateEdge {
        src: u64,
        dst: u64,
        kind: String,
    },
    LabelEdge {
        edge: u64,
        kind: String,
    },
    RetireEdge {
        edge: u64,
    },
    AcquireClaim {
        node: u64,
        holder: String,
        expires_at: i64,
    },
    RetireClaim {
        claim: u64,
    },
    TransferClaim {
        old: u64,
        holder: String,
        expires_at: i64,
    },
}

struct MapState {
    next_id: u64,
    nodes: Vec<(u64, u64)>,
    edges: Vec<(u64, u64)>,
    claims: Vec<(u64, u64)>,
    kinds: Vec<(u64, String)>,
    live_edges: Vec<LiveEdge>,
}

struct LiveEdge {
    edge: u64,
    src: u64,
    dst: u64,
    kind: String,
}

pub fn export_v1_store(dir: &Path) -> Result<V1Export, CoreError> {
    let events = read_v1_events(dir).map_err(map_store)?;
    map_v1_events(&events)
}

fn map_v1_events(events: &[LogEvent]) -> Result<V1Export, CoreError> {
    let genesis = match events.first() {
        Some(event) => event,
        None => {
            return Err(CoreError::Corrupt {
                offset: HEADER_LEN as u64,
                damage: Damage::BadBody,
            });
        }
    };
    match decode_v1_record(&genesis.payload)? {
        V1Record::Genesis => {}
        V1Record::Op(_) => {
            return Err(CoreError::Corrupt {
                offset: HEADER_LEN as u64,
                damage: Damage::BadBody,
            });
        }
    }
    let mut state = MapState {
        next_id: 2,
        nodes: Vec::new(),
        edges: Vec::new(),
        claims: Vec::new(),
        kinds: Vec::new(),
        live_edges: Vec::new(),
    };
    let mut ops = Vec::new();
    let mut prev_time = genesis.timestamp;
    for event in events.iter().skip(1) {
        if event.timestamp < prev_time {
            return Err(CoreError::Corrupt {
                offset: HEADER_LEN as u64,
                damage: Damage::BadBody,
            });
        }
        prev_time = event.timestamp;
        map_v1_event(&mut state, event, &mut ops)?;
    }
    Ok(V1Export {
        genesis_time: genesis.timestamp,
        ops,
    })
}

fn map_v1_event(
    state: &mut MapState,
    event: &LogEvent,
    ops: &mut Vec<V1TimedOp>,
) -> Result<(), CoreError> {
    match decode_v1_record(&event.payload)? {
        V1Record::Genesis => Err(CoreError::Corrupt {
            offset: HEADER_LEN as u64,
            damage: Damage::BadBody,
        }),
        V1Record::Op(op) => emit_v1_op(state, event.seq, event.timestamp, op, ops),
    }
}

fn emit_v1_op(
    state: &mut MapState,
    v1_seq: u64,
    time: i64,
    op: V1Op,
    ops: &mut Vec<V1TimedOp>,
) -> Result<(), CoreError> {
    match op {
        V1Op::AddKind { kind } => emit_kind(state, v1_seq, time, kind, true, ops),
        V1Op::RetireKind { kind } => emit_kind(state, v1_seq, time, kind, false, ops),
        V1Op::CreateNode { kind, value } => emit_create_node(state, v1_seq, time, kind, value, ops),
        V1Op::LabelNode { node, kind, value } => {
            emit_label_node(state, v1_seq, time, node, kind, value, ops)
        }
        V1Op::RetireNode { node } => emit_retire_node(state, time, node, ops),
        V1Op::CreateEdge { src, dst, kind } => {
            emit_create_edge(state, v1_seq, time, src, dst, kind, ops)
        }
        V1Op::LabelEdge { edge, kind } => emit_label_edge(state, v1_seq, time, edge, kind, ops),
        V1Op::RetireEdge { edge } => emit_retire_edge(state, time, edge, ops),
        V1Op::AcquireClaim {
            node,
            holder,
            expires_at,
        } => emit_acquire(state, v1_seq, time, node, holder, expires_at, ops),
        V1Op::RetireClaim { claim } => emit_retire_claim(state, time, claim, ops),
        V1Op::TransferClaim {
            old,
            holder,
            expires_at,
        } => emit_transfer(state, v1_seq, time, old, holder, expires_at, ops),
    }
}

fn emit_kind(
    state: &mut MapState,
    v1_seq: u64,
    time: i64,
    kind: String,
    add: bool,
    ops: &mut Vec<V1TimedOp>,
) -> Result<(), CoreError> {
    reject_empty_kind(v1_seq, &kind)?;
    let op = if add {
        Op::AddKind { kind }
    } else {
        Op::RetireKind { kind }
    };
    push_op(state, ops, time, op)
}

fn reject_empty_kind(seq: u64, kind: &str) -> Result<(), CoreError> {
    if kind.is_empty() {
        Err(CoreError::ExportV1 {
            seq,
            code: "emptyKind",
        })
    } else {
        Ok(())
    }
}

fn emit_create_node(
    state: &mut MapState,
    v1_seq: u64,
    time: i64,
    kind: String,
    value: Option<String>,
    ops: &mut Vec<V1TimedOp>,
) -> Result<(), CoreError> {
    reject_empty_kind(v1_seq, &kind)?;
    let v2_id = state.next_id;
    push_op(
        state,
        ops,
        time,
        Op::CreateNode {
            key: None,
            kind: kind.clone(),
            value,
        },
    )?;
    state.nodes.push((v1_seq, v2_id));
    state.kinds.push((v2_id, kind));
    Ok(())
}

fn emit_label_node(
    state: &mut MapState,
    v1_seq: u64,
    time: i64,
    node: u64,
    kind: String,
    value: Option<String>,
    ops: &mut Vec<V1TimedOp>,
) -> Result<(), CoreError> {
    reject_empty_kind(v1_seq, &kind)?;
    let v2_node = lookup(&state.nodes, node)?;
    let current = current_kind(state, v2_node)?;
    if current != kind {
        push_op(
            state,
            ops,
            time,
            Op::UnsetNodeKind {
                node: NodeId::new(v2_node),
                kind: current,
            },
        )?;
    }
    push_op(
        state,
        ops,
        time,
        Op::SetNodeKind {
            node: NodeId::new(v2_node),
            kind: kind.clone(),
            value,
        },
    )?;
    set_kind(state, v2_node, kind);
    Ok(())
}

fn emit_retire_node(
    state: &mut MapState,
    time: i64,
    node: u64,
    ops: &mut Vec<V1TimedOp>,
) -> Result<(), CoreError> {
    let v2_node = lookup(&state.nodes, node)?;
    push_op(
        state,
        ops,
        time,
        Op::RetireNode {
            node: NodeId::new(v2_node),
        },
    )
}

fn emit_create_edge(
    state: &mut MapState,
    v1_seq: u64,
    time: i64,
    src: u64,
    dst: u64,
    kind: String,
    ops: &mut Vec<V1TimedOp>,
) -> Result<(), CoreError> {
    reject_empty_kind(v1_seq, &kind)?;
    let v2_src = lookup(&state.nodes, src)?;
    let v2_dst = lookup(&state.nodes, dst)?;
    reject_live_triple(state, v1_seq, v2_src, v2_dst, &kind)?;
    let v2_edge = state.next_id;
    push_op(
        state,
        ops,
        time,
        Op::CreateEdge {
            src: NodeId::new(v2_src),
            dst: NodeId::new(v2_dst),
            kind: kind.clone(),
        },
    )?;
    state.edges.push((v1_seq, v2_edge));
    state.live_edges.push(LiveEdge {
        edge: v2_edge,
        src: v2_src,
        dst: v2_dst,
        kind,
    });
    Ok(())
}

fn emit_label_edge(
    state: &mut MapState,
    v1_seq: u64,
    time: i64,
    edge: u64,
    kind: String,
    ops: &mut Vec<V1TimedOp>,
) -> Result<(), CoreError> {
    reject_empty_kind(v1_seq, &kind)?;
    let v2_edge = lookup(&state.edges, edge)?;
    let (src, dst) = live_ends(state, v2_edge)?;
    reject_live_triple(state, v1_seq, src, dst, &kind)?;
    push_op(
        state,
        ops,
        time,
        Op::LabelEdge {
            edge: EdgeId::new(v2_edge),
            kind: kind.clone(),
        },
    )?;
    set_live_kind(state, v2_edge, kind);
    Ok(())
}

fn reject_live_triple(
    state: &MapState,
    seq: u64,
    src: u64,
    dst: u64,
    kind: &str,
) -> Result<(), CoreError> {
    let clash = state
        .live_edges
        .iter()
        .any(|row| row.src == src && row.dst == dst && row.kind == kind);
    if clash {
        Err(CoreError::ExportV1 {
            seq,
            code: "edgeExists",
        })
    } else {
        Ok(())
    }
}

fn live_ends(state: &MapState, edge: u64) -> Result<(u64, u64), CoreError> {
    state
        .live_edges
        .iter()
        .find(|row| row.edge == edge)
        .map(|row| (row.src, row.dst))
        .ok_or(bad_body())
}

fn set_live_kind(state: &mut MapState, edge: u64, kind: String) {
    if let Some(row) = state.live_edges.iter_mut().find(|row| row.edge == edge) {
        row.kind = kind;
    }
}

fn emit_retire_edge(
    state: &mut MapState,
    time: i64,
    edge: u64,
    ops: &mut Vec<V1TimedOp>,
) -> Result<(), CoreError> {
    let v2_edge = lookup(&state.edges, edge)?;
    push_op(
        state,
        ops,
        time,
        Op::RetireEdge {
            edge: EdgeId::new(v2_edge),
        },
    )?;
    state.live_edges.retain(|row| row.edge != v2_edge);
    Ok(())
}

fn emit_acquire(
    state: &mut MapState,
    v1_seq: u64,
    time: i64,
    node: u64,
    holder: String,
    expires_at: i64,
    ops: &mut Vec<V1TimedOp>,
) -> Result<(), CoreError> {
    let v2_node = lookup(&state.nodes, node)?;
    let v2_claim = state.next_id;
    push_op(
        state,
        ops,
        time,
        Op::AcquireClaim {
            node: NodeId::new(v2_node),
            holder,
            expires_at,
        },
    )?;
    state.claims.push((v1_seq, v2_claim));
    Ok(())
}

fn emit_retire_claim(
    state: &mut MapState,
    time: i64,
    claim: u64,
    ops: &mut Vec<V1TimedOp>,
) -> Result<(), CoreError> {
    let v2_claim = lookup(&state.claims, claim)?;
    push_op(
        state,
        ops,
        time,
        Op::RetireClaim {
            claim: ClaimId::new(v2_claim),
        },
    )
}

fn emit_transfer(
    state: &mut MapState,
    v1_seq: u64,
    time: i64,
    old: u64,
    holder: String,
    expires_at: i64,
    ops: &mut Vec<V1TimedOp>,
) -> Result<(), CoreError> {
    let v2_old = lookup(&state.claims, old)?;
    let v2_claim = state.next_id;
    push_op(
        state,
        ops,
        time,
        Op::TransferClaim {
            old: ClaimId::new(v2_old),
            holder,
            expires_at,
        },
    )?;
    state.claims.push((v1_seq, v2_claim));
    Ok(())
}

fn push_op(
    state: &mut MapState,
    ops: &mut Vec<V1TimedOp>,
    time: i64,
    op: Op,
) -> Result<(), CoreError> {
    ops.push(V1TimedOp { time, op });
    state.next_id = state
        .next_id
        .checked_add(1)
        .ok_or(CoreError::SeqExhausted)?;
    Ok(())
}

fn lookup(rows: &[(u64, u64)], id: u64) -> Result<u64, CoreError> {
    rows.iter()
        .find(|(from, _)| *from == id)
        .map(|(_, to)| *to)
        .ok_or(CoreError::Corrupt {
            offset: HEADER_LEN as u64,
            damage: Damage::BadBody,
        })
}

fn current_kind(state: &MapState, node: u64) -> Result<String, CoreError> {
    state
        .kinds
        .iter()
        .find(|(id, _)| *id == node)
        .map(|(_, kind)| kind.clone())
        .ok_or(CoreError::Corrupt {
            offset: HEADER_LEN as u64,
            damage: Damage::BadBody,
        })
}

fn set_kind(state: &mut MapState, node: u64, kind: String) {
    if let Some((_, current)) = state.kinds.iter_mut().find(|(id, _)| *id == node) {
        *current = kind;
    }
}

fn decode_v1_record(bytes: &[u8]) -> Result<V1Record, CoreError> {
    if bytes.len() > MAX_PAYLOAD {
        return Err(bad_body());
    }
    let Some((&tag, rest)) = bytes.split_first() else {
        return Err(bad_body());
    };
    let (record, leftover) = decode_v1_body(tag, rest)?;
    if leftover.is_empty() {
        Ok(record)
    } else {
        Err(bad_body())
    }
}

fn decode_v1_body(tag: u8, rest: &[u8]) -> Result<(V1Record, &[u8]), CoreError> {
    match tag {
        TAG_GENESIS => Ok((V1Record::Genesis, rest)),
        TAG_ADD_KIND => decode_v1_kind(rest, true),
        TAG_RETIRE_KIND => decode_v1_kind(rest, false),
        TAG_CREATE_NODE => decode_v1_create_node(rest),
        TAG_LABEL_NODE => decode_v1_label_node(rest),
        TAG_RETIRE_NODE => decode_v1_retire_node(rest),
        TAG_CREATE_EDGE => decode_v1_create_edge(rest),
        TAG_LABEL_EDGE => decode_v1_label_edge(rest),
        TAG_RETIRE_EDGE => decode_v1_retire_edge(rest),
        TAG_ACQUIRE_CLAIM => decode_v1_acquire(rest),
        TAG_RETIRE_CLAIM => decode_v1_retire_claim(rest),
        TAG_TRANSFER_CLAIM => decode_v1_transfer(rest),
        _ => Err(bad_body()),
    }
}

fn decode_v1_kind(rest: &[u8], add: bool) -> Result<(V1Record, &[u8]), CoreError> {
    let (kind, leftover) = decode_string(rest)?;
    let op = if add {
        V1Op::AddKind { kind }
    } else {
        V1Op::RetireKind { kind }
    };
    Ok((V1Record::Op(op), leftover))
}

fn decode_v1_create_node(rest: &[u8]) -> Result<(V1Record, &[u8]), CoreError> {
    let (kind, after_kind) = decode_string(rest)?;
    let (value, leftover) = decode_opt_string(after_kind)?;
    Ok((V1Record::Op(V1Op::CreateNode { kind, value }), leftover))
}

fn decode_v1_label_node(rest: &[u8]) -> Result<(V1Record, &[u8]), CoreError> {
    let (node, after_node) = take_u64(rest)?;
    let (kind, after_kind) = decode_string(after_node)?;
    let (value, leftover) = decode_opt_string(after_kind)?;
    Ok((
        V1Record::Op(V1Op::LabelNode { node, kind, value }),
        leftover,
    ))
}

fn decode_v1_retire_node(rest: &[u8]) -> Result<(V1Record, &[u8]), CoreError> {
    let (node, leftover) = take_u64(rest)?;
    Ok((V1Record::Op(V1Op::RetireNode { node }), leftover))
}

fn decode_v1_create_edge(rest: &[u8]) -> Result<(V1Record, &[u8]), CoreError> {
    let (src, after_src) = take_u64(rest)?;
    let (dst, after_dst) = take_u64(after_src)?;
    let (kind, leftover) = decode_string(after_dst)?;
    Ok((V1Record::Op(V1Op::CreateEdge { src, dst, kind }), leftover))
}

fn decode_v1_label_edge(rest: &[u8]) -> Result<(V1Record, &[u8]), CoreError> {
    let (edge, after_edge) = take_u64(rest)?;
    let (kind, leftover) = decode_string(after_edge)?;
    Ok((V1Record::Op(V1Op::LabelEdge { edge, kind }), leftover))
}

fn decode_v1_retire_edge(rest: &[u8]) -> Result<(V1Record, &[u8]), CoreError> {
    let (edge, leftover) = take_u64(rest)?;
    Ok((V1Record::Op(V1Op::RetireEdge { edge }), leftover))
}

fn decode_v1_retire_claim(rest: &[u8]) -> Result<(V1Record, &[u8]), CoreError> {
    let (claim, leftover) = take_u64(rest)?;
    Ok((V1Record::Op(V1Op::RetireClaim { claim }), leftover))
}

fn decode_v1_acquire(rest: &[u8]) -> Result<(V1Record, &[u8]), CoreError> {
    let (node, holder, expires_at, leftover) = decode_claim_fields(rest)?;
    Ok((
        V1Record::Op(V1Op::AcquireClaim {
            node,
            holder,
            expires_at,
        }),
        leftover,
    ))
}

fn decode_v1_transfer(rest: &[u8]) -> Result<(V1Record, &[u8]), CoreError> {
    let (old, holder, expires_at, leftover) = decode_claim_fields(rest)?;
    Ok((
        V1Record::Op(V1Op::TransferClaim {
            old,
            holder,
            expires_at,
        }),
        leftover,
    ))
}

fn decode_claim_fields(rest: &[u8]) -> Result<(u64, String, i64, &[u8]), CoreError> {
    let (id, after_id) = take_u64(rest)?;
    let (holder, after_holder) = decode_string(after_id)?;
    let (expires_at, leftover) = take_i64(after_holder)?;
    Ok((id, holder, expires_at, leftover))
}

fn take_u64(bytes: &[u8]) -> Result<(u64, &[u8]), CoreError> {
    let Some((head, rest)) = bytes.split_at_checked(8) else {
        return Err(bad_body());
    };
    let array = <[u8; 8]>::try_from(head).map_err(|_| bad_body())?;
    Ok((u64::from_le_bytes(array), rest))
}

fn take_i64(bytes: &[u8]) -> Result<(i64, &[u8]), CoreError> {
    let Some((head, rest)) = bytes.split_at_checked(8) else {
        return Err(bad_body());
    };
    let array = <[u8; 8]>::try_from(head).map_err(|_| bad_body())?;
    Ok((i64::from_le_bytes(array), rest))
}

fn decode_string(bytes: &[u8]) -> Result<(String, &[u8]), CoreError> {
    let Some((head, rest)) = bytes.split_at_checked(4) else {
        return Err(bad_body());
    };
    let array = <[u8; 4]>::try_from(head).map_err(|_| bad_body())?;
    let len = u32::from_le_bytes(array) as usize;
    let Some((raw, leftover)) = rest.split_at_checked(len) else {
        return Err(bad_body());
    };
    let text = std::str::from_utf8(raw).map_err(|_| bad_body())?;
    Ok((text.to_string(), leftover))
}

fn decode_opt_string(bytes: &[u8]) -> Result<(Option<String>, &[u8]), CoreError> {
    let Some((&tag, rest)) = bytes.split_first() else {
        return Err(bad_body());
    };
    match tag {
        0 => Ok((None, rest)),
        1 => {
            let (text, leftover) = decode_string(rest)?;
            Ok((Some(text), leftover))
        }
        _ => Err(bad_body()),
    }
}

fn bad_body() -> CoreError {
    CoreError::Corrupt {
        offset: HEADER_LEN as u64,
        damage: Damage::BadBody,
    }
}
