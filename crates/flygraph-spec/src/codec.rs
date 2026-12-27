use crate::ids::{
    ClaimId, EdgeId, MAX_PAYLOAD, NodeId, TAG_ACQUIRE_CLAIM, TAG_ADD_KIND, TAG_CREATE_EDGE,
    TAG_CREATE_NODE, TAG_GENESIS, TAG_LABEL_EDGE, TAG_RETIRE_CLAIM, TAG_RETIRE_EDGE,
    TAG_RETIRE_KIND, TAG_RETIRE_NODE, TAG_SET_NODE_KIND, TAG_TRANSFER_CLAIM, TAG_UNSET_NODE_KIND,
};
use crate::op::{Op, Record};
use crate::wire::{
    encode_i64, encode_u32, encode_u64, read_i64, read_u32, read_u64, split_at, u32_len,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodecError {
    TooLarge,
    Empty,
    InvalidTag,
    Truncated,
    InvalidUtf8,
    InvalidOption,
    TrailingBytes,
}

impl CodecError {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TooLarge => "tooLarge",
            Self::Empty => "empty",
            Self::InvalidTag => "invalidTag",
            Self::Truncated => "truncated",
            Self::InvalidUtf8 => "invalidUtf8",
            Self::InvalidOption => "invalidOption",
            Self::TrailingBytes => "trailingBytes",
        }
    }
}

impl std::fmt::Display for CodecError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::error::Error for CodecError {}

pub fn encode_record(record: &Record) -> Result<Vec<u8>, CodecError> {
    let bytes = match record {
        Record::Genesis => vec![TAG_GENESIS],
        Record::Op(op) => encode_op(op)?,
    };
    if bytes.len() > MAX_PAYLOAD {
        Err(CodecError::TooLarge)
    } else {
        Ok(bytes)
    }
}

fn encode_op(op: &Op) -> Result<Vec<u8>, CodecError> {
    match op {
        Op::AddKind { kind } => tagged_string(TAG_ADD_KIND, kind),
        Op::RetireKind { kind } => tagged_string(TAG_RETIRE_KIND, kind),
        Op::CreateNode { key, kind, value } => encode_create_node(key, kind, value),
        Op::SetNodeKind { node, kind, value } => encode_set_node_kind(*node, kind, value),
        Op::UnsetNodeKind { node, kind } => encode_unset_node_kind(*node, kind),
        Op::RetireNode { node } => Ok(tagged_id(TAG_RETIRE_NODE, node.get())),
        Op::CreateEdge { src, dst, kind } => encode_create_edge(*src, *dst, kind),
        Op::LabelEdge { edge, kind } => encode_label_edge(*edge, kind),
        Op::RetireEdge { edge } => Ok(tagged_id(TAG_RETIRE_EDGE, edge.get())),
        Op::AcquireClaim {
            node,
            holder,
            expires_at,
        } => tagged_claim(TAG_ACQUIRE_CLAIM, node.get(), holder, *expires_at),
        Op::RetireClaim { claim } => Ok(tagged_id(TAG_RETIRE_CLAIM, claim.get())),
        Op::TransferClaim {
            old,
            holder,
            expires_at,
        } => tagged_claim(TAG_TRANSFER_CLAIM, old.get(), holder, *expires_at),
    }
}

fn tagged_string(tag: u8, text: &str) -> Result<Vec<u8>, CodecError> {
    let mut out = vec![tag];
    out.extend(encode_string(text)?);
    Ok(out)
}

fn tagged_id(tag: u8, id: u64) -> Vec<u8> {
    let mut out = vec![tag];
    out.extend_from_slice(&encode_u64(id));
    out
}

fn tagged_claim(tag: u8, id: u64, holder: &str, expires_at: i64) -> Result<Vec<u8>, CodecError> {
    let mut out = vec![tag];
    out.extend_from_slice(&encode_u64(id));
    out.extend(encode_string(holder)?);
    out.extend_from_slice(&encode_i64(expires_at));
    Ok(out)
}

fn encode_create_node(
    key: &Option<String>,
    kind: &str,
    value: &Option<String>,
) -> Result<Vec<u8>, CodecError> {
    let mut out = vec![TAG_CREATE_NODE];
    out.extend(encode_opt_string(key)?);
    out.extend(encode_string(kind)?);
    out.extend(encode_opt_string(value)?);
    Ok(out)
}

fn encode_set_node_kind(
    node: NodeId,
    kind: &str,
    value: &Option<String>,
) -> Result<Vec<u8>, CodecError> {
    let mut out = vec![TAG_SET_NODE_KIND];
    out.extend_from_slice(&encode_u64(node.get()));
    out.extend(encode_string(kind)?);
    out.extend(encode_opt_string(value)?);
    Ok(out)
}

fn encode_unset_node_kind(node: NodeId, kind: &str) -> Result<Vec<u8>, CodecError> {
    let mut out = vec![TAG_UNSET_NODE_KIND];
    out.extend_from_slice(&encode_u64(node.get()));
    out.extend(encode_string(kind)?);
    Ok(out)
}

fn encode_create_edge(src: NodeId, dst: NodeId, kind: &str) -> Result<Vec<u8>, CodecError> {
    let mut out = vec![TAG_CREATE_EDGE];
    out.extend_from_slice(&encode_u64(src.get()));
    out.extend_from_slice(&encode_u64(dst.get()));
    out.extend(encode_string(kind)?);
    Ok(out)
}

fn encode_label_edge(edge: EdgeId, kind: &str) -> Result<Vec<u8>, CodecError> {
    let mut out = vec![TAG_LABEL_EDGE];
    out.extend_from_slice(&encode_u64(edge.get()));
    out.extend(encode_string(kind)?);
    Ok(out)
}

pub fn encode_string(text: &str) -> Result<Vec<u8>, CodecError> {
    let raw = text.as_bytes();
    let len = u32_len(raw.len()).ok_or(CodecError::TooLarge)?;
    let mut out = Vec::with_capacity(4 + raw.len());
    out.extend_from_slice(&encode_u32(len));
    out.extend_from_slice(raw);
    Ok(out)
}

pub fn encode_opt_string(value: &Option<String>) -> Result<Vec<u8>, CodecError> {
    match value {
        None => Ok(vec![0]),
        Some(text) => {
            let mut out = vec![1];
            out.extend(encode_string(text)?);
            Ok(out)
        }
    }
}

pub fn decode_record(bytes: &[u8]) -> Result<Record, CodecError> {
    if bytes.len() > MAX_PAYLOAD {
        return Err(CodecError::TooLarge);
    }
    let Some((&tag, rest)) = bytes.split_first() else {
        return Err(CodecError::Empty);
    };
    let (record, leftover) = decode_body(tag, rest)?;
    if leftover.is_empty() {
        Ok(record)
    } else {
        Err(CodecError::TrailingBytes)
    }
}

fn decode_body(tag: u8, rest: &[u8]) -> Result<(Record, &[u8]), CodecError> {
    match tag {
        TAG_GENESIS => Ok((Record::Genesis, rest)),
        TAG_ADD_KIND => decode_kind_op(rest, true),
        TAG_RETIRE_KIND => decode_kind_op(rest, false),
        TAG_CREATE_NODE => decode_create_node(rest),
        TAG_SET_NODE_KIND => decode_set_node_kind(rest),
        TAG_UNSET_NODE_KIND => decode_unset_node_kind(rest),
        TAG_RETIRE_NODE => decode_retire_node(rest),
        TAG_CREATE_EDGE => decode_create_edge(rest),
        TAG_LABEL_EDGE => decode_label_edge(rest),
        TAG_RETIRE_EDGE => decode_retire_edge(rest),
        TAG_ACQUIRE_CLAIM => decode_acquire_claim(rest),
        TAG_RETIRE_CLAIM => decode_retire_claim(rest),
        TAG_TRANSFER_CLAIM => decode_transfer_claim(rest),
        _ => Err(CodecError::InvalidTag),
    }
}

fn decode_kind_op(rest: &[u8], add: bool) -> Result<(Record, &[u8]), CodecError> {
    let (kind, leftover) = decode_string(rest)?;
    let op = if add {
        Op::AddKind { kind }
    } else {
        Op::RetireKind { kind }
    };
    Ok((Record::Op(op), leftover))
}

fn decode_create_node(rest: &[u8]) -> Result<(Record, &[u8]), CodecError> {
    let (key, after_key) = decode_opt_string(rest)?;
    let (kind, after_kind) = decode_string(after_key)?;
    let (value, leftover) = decode_opt_string(after_kind)?;
    Ok((Record::Op(Op::CreateNode { key, kind, value }), leftover))
}

fn decode_set_node_kind(rest: &[u8]) -> Result<(Record, &[u8]), CodecError> {
    let (node, after_node) = take_u64(rest)?;
    let (kind, after_kind) = decode_string(after_node)?;
    let (value, leftover) = decode_opt_string(after_kind)?;
    Ok((
        Record::Op(Op::SetNodeKind {
            node: NodeId::new(node),
            kind,
            value,
        }),
        leftover,
    ))
}

fn decode_unset_node_kind(rest: &[u8]) -> Result<(Record, &[u8]), CodecError> {
    let (node, after_node) = take_u64(rest)?;
    let (kind, leftover) = decode_string(after_node)?;
    Ok((
        Record::Op(Op::UnsetNodeKind {
            node: NodeId::new(node),
            kind,
        }),
        leftover,
    ))
}

fn decode_retire_node(rest: &[u8]) -> Result<(Record, &[u8]), CodecError> {
    let (node, leftover) = take_u64(rest)?;
    Ok((
        Record::Op(Op::RetireNode {
            node: NodeId::new(node),
        }),
        leftover,
    ))
}

fn decode_create_edge(rest: &[u8]) -> Result<(Record, &[u8]), CodecError> {
    let (src, after_src) = take_u64(rest)?;
    let (dst, after_dst) = take_u64(after_src)?;
    let (kind, leftover) = decode_string(after_dst)?;
    Ok((
        Record::Op(Op::CreateEdge {
            src: NodeId::new(src),
            dst: NodeId::new(dst),
            kind,
        }),
        leftover,
    ))
}

fn decode_label_edge(rest: &[u8]) -> Result<(Record, &[u8]), CodecError> {
    let (edge, after_edge) = take_u64(rest)?;
    let (kind, leftover) = decode_string(after_edge)?;
    Ok((
        Record::Op(Op::LabelEdge {
            edge: EdgeId::new(edge),
            kind,
        }),
        leftover,
    ))
}

fn decode_retire_edge(rest: &[u8]) -> Result<(Record, &[u8]), CodecError> {
    let (edge, leftover) = take_u64(rest)?;
    Ok((
        Record::Op(Op::RetireEdge {
            edge: EdgeId::new(edge),
        }),
        leftover,
    ))
}

fn decode_retire_claim(rest: &[u8]) -> Result<(Record, &[u8]), CodecError> {
    let (claim, leftover) = take_u64(rest)?;
    Ok((
        Record::Op(Op::RetireClaim {
            claim: ClaimId::new(claim),
        }),
        leftover,
    ))
}

fn decode_acquire_claim(rest: &[u8]) -> Result<(Record, &[u8]), CodecError> {
    let (node, holder, expires_at, leftover) = decode_claim_fields(rest)?;
    Ok((
        Record::Op(Op::AcquireClaim {
            node: NodeId::new(node),
            holder,
            expires_at,
        }),
        leftover,
    ))
}

fn decode_transfer_claim(rest: &[u8]) -> Result<(Record, &[u8]), CodecError> {
    let (old, holder, expires_at, leftover) = decode_claim_fields(rest)?;
    Ok((
        Record::Op(Op::TransferClaim {
            old: ClaimId::new(old),
            holder,
            expires_at,
        }),
        leftover,
    ))
}

fn decode_claim_fields(rest: &[u8]) -> Result<(u64, String, i64, &[u8]), CodecError> {
    let (id, after_id) = take_u64(rest)?;
    let (holder, after_holder) = decode_string(after_id)?;
    let (expires_at, leftover) = take_i64(after_holder)?;
    Ok((id, holder, expires_at, leftover))
}

fn take_u64(bytes: &[u8]) -> Result<(u64, &[u8]), CodecError> {
    read_u64(bytes).ok_or(CodecError::Truncated)
}

fn take_i64(bytes: &[u8]) -> Result<(i64, &[u8]), CodecError> {
    read_i64(bytes).ok_or(CodecError::Truncated)
}

fn decode_string(bytes: &[u8]) -> Result<(String, &[u8]), CodecError> {
    let (len, rest) = read_u32(bytes).ok_or(CodecError::Truncated)?;
    let (raw, leftover) = split_at(rest, len as usize).ok_or(CodecError::Truncated)?;
    let text = std::str::from_utf8(raw).map_err(|_| CodecError::InvalidUtf8)?;
    Ok((text.to_string(), leftover))
}

fn decode_opt_string(bytes: &[u8]) -> Result<(Option<String>, &[u8]), CodecError> {
    let Some((&tag, rest)) = bytes.split_first() else {
        return Err(CodecError::Truncated);
    };
    match tag {
        0 => Ok((None, rest)),
        1 => {
            let (text, leftover) = decode_string(rest)?;
            Ok((Some(text), leftover))
        }
        _ => Err(CodecError::InvalidOption),
    }
}
