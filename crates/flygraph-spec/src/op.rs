use crate::ids::{ClaimId, EdgeId, MAX_PAYLOAD, NodeId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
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
        node: NodeId,
        kind: String,
        value: Option<String>,
    },
    UnsetNodeKind {
        node: NodeId,
        kind: String,
    },
    RetireNode {
        node: NodeId,
    },
    CreateEdge {
        src: NodeId,
        dst: NodeId,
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
        node: NodeId,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Record {
    Genesis,
    Op(Op),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reject {
    TooLarge,
    IdsExhausted,
    ClockRewind,
    EmptyKind,
    KindWasRetired,
    KindExists,
    KindUnknown,
    KindAlreadyRetired,
    EmptyKey,
    KeyWasRetired,
    KeyExists,
    KindInactive,
    NodeUnknown,
    NodeRetired,
    NodeKindNotPresent,
    EdgeUnknown,
    EdgeRetired,
    EndpointUnknown,
    EndpointRetired,
    EdgeExists,
    ClaimNodeUnknown,
    ClaimNodeRetired,
    ExpiryNotFuture,
    NodeHeld,
    ClaimUnknown,
    ClaimAlreadyRetired,
    TransferNodeRetired,
    ClaimExpired,
}

impl Reject {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TooLarge => "tooLarge",
            Self::IdsExhausted => "idsExhausted",
            Self::ClockRewind => "clockRewind",
            Self::EmptyKind => "emptyKind",
            Self::KindWasRetired => "kindWasRetired",
            Self::KindExists => "kindExists",
            Self::KindUnknown => "kindUnknown",
            Self::KindAlreadyRetired => "kindAlreadyRetired",
            Self::EmptyKey => "emptyKey",
            Self::KeyWasRetired => "keyWasRetired",
            Self::KeyExists => "keyExists",
            Self::KindInactive => "kindInactive",
            Self::NodeUnknown => "nodeUnknown",
            Self::NodeRetired => "nodeRetired",
            Self::NodeKindNotPresent => "nodeKindNotPresent",
            Self::EdgeUnknown => "edgeUnknown",
            Self::EdgeRetired => "edgeRetired",
            Self::EndpointUnknown => "endpointUnknown",
            Self::EndpointRetired => "endpointRetired",
            Self::EdgeExists => "edgeExists",
            Self::ClaimNodeUnknown => "claimNodeUnknown",
            Self::ClaimNodeRetired => "claimNodeRetired",
            Self::ExpiryNotFuture => "expiryNotFuture",
            Self::NodeHeld => "nodeHeld",
            Self::ClaimUnknown => "claimUnknown",
            Self::ClaimAlreadyRetired => "claimAlreadyRetired",
            Self::TransferNodeRetired => "transferNodeRetired",
            Self::ClaimExpired => "claimExpired",
        }
    }
}

impl std::fmt::Display for Reject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::error::Error for Reject {}

pub fn text_size(text: &str) -> usize {
    4 + text.len()
}

pub fn value_size(value: &Option<String>) -> usize {
    match value {
        None => 1,
        Some(text) => 1 + text_size(text),
    }
}

pub fn op_size(op: &Op) -> usize {
    match op {
        Op::AddKind { kind } | Op::RetireKind { kind } => 1 + text_size(kind),
        Op::CreateNode { key, kind, value } => {
            1 + value_size(key) + text_size(kind) + value_size(value)
        }
        Op::SetNodeKind { kind, value, .. } => 1 + 8 + text_size(kind) + value_size(value),
        Op::UnsetNodeKind { kind, .. } | Op::LabelEdge { kind, .. } => 1 + 8 + text_size(kind),
        Op::RetireNode { .. } | Op::RetireEdge { .. } | Op::RetireClaim { .. } => 1 + 8,
        Op::CreateEdge { kind, .. } => 1 + 8 + 8 + text_size(kind),
        Op::AcquireClaim { holder, .. } | Op::TransferClaim { holder, .. } => {
            1 + 8 + text_size(holder) + 8
        }
    }
}

pub fn record_size(record: &Record) -> usize {
    match record {
        Record::Genesis => 1,
        Record::Op(op) => op_size(op),
    }
}

pub fn record_fits(record: &Record) -> bool {
    record_size(record) <= MAX_PAYLOAD
}
