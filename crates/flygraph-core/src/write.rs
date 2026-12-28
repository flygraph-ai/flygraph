use crate::error::{CoreError, reject_detail};
use crate::observe::{KeyLookup, key_lookup};
use crate::replay::stage_event;
use crate::state::State;
use flygraph_spec::{ClaimId, EdgeId, EventId, LogEvent, NodeId, Op, Reject};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeRef {
    Id(NodeId),
    Key(String),
    BatchOp(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteOp {
    AddKind {
        kind: String,
    },
    RetireKind {
        kind: String,
    },
    CreateNode {
        key: Option<String>,
        kind: String,
        value: Option<String>,
    },
    SetNodeKind {
        node: NodeRef,
        kind: String,
        value: Option<String>,
    },
    UnsetNodeKind {
        node: NodeRef,
        kind: String,
    },
    RetireNode {
        node: NodeRef,
    },
    CreateEdge {
        src: NodeRef,
        dst: NodeRef,
        kind: String,
    },
    LabelEdge {
        edge: EdgeId,
        kind: String,
    },
    RetireEdge {
        edge: EdgeId,
    },
    AcquireClaim {
        node: NodeRef,
        holder: String,
        expires_at: i64,
    },
    RetireClaim {
        claim: ClaimId,
    },
    TransferClaim {
        old: ClaimId,
        holder: String,
        expires_at: i64,
    },
}

impl WriteOp {
    pub fn from_op(op: &Op) -> Self {
        match op {
            Op::AddKind { kind } => Self::AddKind { kind: kind.clone() },
            Op::RetireKind { kind } => Self::RetireKind { kind: kind.clone() },
            Op::CreateNode { key, kind, value } => Self::CreateNode {
                key: key.clone(),
                kind: kind.clone(),
                value: value.clone(),
            },
            Op::SetNodeKind { node, kind, value } => Self::SetNodeKind {
                node: NodeRef::Id(*node),
                kind: kind.clone(),
                value: value.clone(),
            },
            Op::UnsetNodeKind { node, kind } => Self::UnsetNodeKind {
                node: NodeRef::Id(*node),
                kind: kind.clone(),
            },
            Op::RetireNode { node } => Self::RetireNode {
                node: NodeRef::Id(*node),
            },
            Op::CreateEdge { src, dst, kind } => Self::CreateEdge {
                src: NodeRef::Id(*src),
                dst: NodeRef::Id(*dst),
                kind: kind.clone(),
            },
            Op::LabelEdge { edge, kind } => Self::LabelEdge {
                edge: *edge,
                kind: kind.clone(),
            },
            Op::RetireEdge { edge } => Self::RetireEdge { edge: *edge },
            Op::AcquireClaim {
                node,
                holder,
                expires_at,
            } => Self::AcquireClaim {
                node: NodeRef::Id(*node),
                holder: holder.clone(),
                expires_at: *expires_at,
            },
            Op::RetireClaim { claim } => Self::RetireClaim { claim: *claim },
            Op::TransferClaim {
                old,
                holder,
                expires_at,
            } => Self::TransferClaim {
                old: *old,
                holder: holder.clone(),
                expires_at: *expires_at,
            },
        }
    }
}

pub fn write_ops_from_ops(ops: &[Op]) -> Vec<WriteOp> {
    ops.iter().map(WriteOp::from_op).collect()
}

pub fn apply_write_ops(
    state: &State,
    now: i64,
    ops: &[WriteOp],
    expect_last_id: Option<u64>,
) -> Result<(Vec<LogEvent>, Vec<EventId>, State), CoreError> {
    if let Some(expected) = expect_last_id
        && state.last_id() != expected
    {
        return Err(CoreError::LastIdMismatch {
            expected,
            actual: state.last_id(),
        });
    }
    let mut current = state.clone();
    let mut events = Vec::new();
    let mut ids = Vec::new();
    let mut created = Vec::new();
    for (index, write_op) in ops.iter().enumerate() {
        let op = lower_write_op(&current, ops, &created, index, write_op)?;
        let creates_node = matches!(op, Op::CreateNode { .. });
        let event = stage_event(&mut current, now, &op).map_err(|reject| {
            let detail = reject_detail(&op, reject);
            CoreError::BatchRejected {
                index,
                reject,
                detail,
            }
        })?;
        let seq = event.seq;
        ids.push(EventId::new(seq));
        events.push(event);
        created.push(creates_node.then_some(NodeId::new(seq)));
    }
    Ok((events, ids, current))
}

pub fn apply_timed_write_ops(
    state: &State,
    ops: &[(i64, WriteOp)],
    expect_last_id: Option<u64>,
) -> Result<(Vec<LogEvent>, Vec<EventId>, State), CoreError> {
    if let Some(expected) = expect_last_id
        && state.last_id() != expected
    {
        return Err(CoreError::LastIdMismatch {
            expected,
            actual: state.last_id(),
        });
    }
    let write_ops: Vec<WriteOp> = ops.iter().map(|(_, op)| op.clone()).collect();
    let mut current = state.clone();
    let mut events = Vec::new();
    let mut ids = Vec::new();
    let mut created = Vec::new();
    let mut prev_time = state.last_time();
    for (index, (op_time, write_op)) in ops.iter().enumerate() {
        if *op_time < prev_time {
            return Err(CoreError::BatchRejected {
                index,
                reject: Reject::ClockRewind,
                detail: None,
            });
        }
        let op = lower_write_op(&current, &write_ops, &created, index, write_op)?;
        let creates_node = matches!(op, Op::CreateNode { .. });
        let event = stage_event(&mut current, *op_time, &op).map_err(|reject| {
            let detail = reject_detail(&op, reject);
            CoreError::BatchRejected {
                index,
                reject,
                detail,
            }
        })?;
        prev_time = event.timestamp;
        let seq = event.seq;
        ids.push(EventId::new(seq));
        events.push(event);
        created.push(creates_node.then_some(NodeId::new(seq)));
    }
    Ok((events, ids, current))
}

fn lower_write_op(
    state: &State,
    ops: &[WriteOp],
    created: &[Option<NodeId>],
    index: usize,
    write_op: &WriteOp,
) -> Result<Op, CoreError> {
    match write_op {
        WriteOp::AddKind { kind } => Ok(Op::AddKind { kind: kind.clone() }),
        WriteOp::RetireKind { kind } => Ok(Op::RetireKind { kind: kind.clone() }),
        WriteOp::CreateNode { key, kind, value } => Ok(Op::CreateNode {
            key: key.clone(),
            kind: kind.clone(),
            value: value.clone(),
        }),
        WriteOp::SetNodeKind { node, kind, value } => Ok(Op::SetNodeKind {
            node: resolve_node(state, ops, created, index, "node", node)?,
            kind: kind.clone(),
            value: value.clone(),
        }),
        WriteOp::UnsetNodeKind { node, kind } => Ok(Op::UnsetNodeKind {
            node: resolve_node(state, ops, created, index, "node", node)?,
            kind: kind.clone(),
        }),
        WriteOp::RetireNode { node } => Ok(Op::RetireNode {
            node: resolve_node(state, ops, created, index, "node", node)?,
        }),
        WriteOp::CreateEdge { src, dst, kind } => Ok(Op::CreateEdge {
            src: resolve_node(state, ops, created, index, "src", src)?,
            dst: resolve_node(state, ops, created, index, "dst", dst)?,
            kind: kind.clone(),
        }),
        WriteOp::LabelEdge { edge, kind } => Ok(Op::LabelEdge {
            edge: *edge,
            kind: kind.clone(),
        }),
        WriteOp::RetireEdge { edge } => Ok(Op::RetireEdge { edge: *edge }),
        WriteOp::AcquireClaim {
            node,
            holder,
            expires_at,
        } => Ok(Op::AcquireClaim {
            node: resolve_node(state, ops, created, index, "node", node)?,
            holder: holder.clone(),
            expires_at: *expires_at,
        }),
        WriteOp::RetireClaim { claim } => Ok(Op::RetireClaim { claim: *claim }),
        WriteOp::TransferClaim {
            old,
            holder,
            expires_at,
        } => Ok(Op::TransferClaim {
            old: *old,
            holder: holder.clone(),
            expires_at: *expires_at,
        }),
    }
}

fn resolve_node(
    state: &State,
    ops: &[WriteOp],
    created: &[Option<NodeId>],
    index: usize,
    field: &'static str,
    node: &NodeRef,
) -> Result<NodeId, CoreError> {
    match node {
        NodeRef::Id(id) => Ok(*id),
        NodeRef::Key(key) => resolve_key(state, index, key),
        NodeRef::BatchOp(target) => resolve_batch_op(ops, created, index, field, *target),
    }
}

fn resolve_key(state: &State, index: usize, key: &str) -> Result<NodeId, CoreError> {
    match key_lookup(state, key) {
        KeyLookup::Active(id) => Ok(id),
        KeyLookup::Retired(id) => Err(CoreError::KeyRetired {
            key: key.to_string(),
            id: id.get(),
            index: Some(index),
        }),
        KeyLookup::Missing => Err(CoreError::KeyMissing {
            key: key.to_string(),
            index: Some(index),
        }),
    }
}

fn resolve_batch_op(
    ops: &[WriteOp],
    created: &[Option<NodeId>],
    index: usize,
    field: &'static str,
    target: usize,
) -> Result<NodeId, CoreError> {
    if target >= index {
        return Err(CoreError::BatchRef {
            index,
            field,
            code: "batchOpRange",
        });
    }
    match ops.get(target) {
        Some(WriteOp::CreateNode { .. }) => match created.get(target).copied().flatten() {
            Some(id) => Ok(id),
            None => Err(CoreError::BatchRef {
                index,
                field,
                code: "batchOpKind",
            }),
        },
        _ => Err(CoreError::BatchRef {
            index,
            field,
            code: "batchOpKind",
        }),
    }
}
