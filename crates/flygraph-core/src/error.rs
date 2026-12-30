use crate::replay::Reason;
use flygraph_spec::{Damage, FrameError, Op, Reject};
use flygraph_store::StoreError;
use std::fmt::{Display, Formatter};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RejectDetail {
    KindName(String),
    Key(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    InvalidInput,
    NotFound,
    Conflict,
    Invariant,
    Storage,
}

impl Category {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidInput => "invalidInput",
            Self::NotFound => "notFound",
            Self::Conflict => "conflict",
            Self::Invariant => "invariant",
            Self::Storage => "storage",
        }
    }

    pub const fn exit_code(self) -> i32 {
        match self {
            Self::InvalidInput => 2,
            Self::NotFound => 3,
            Self::Conflict => 4,
            Self::Invariant => 5,
            Self::Storage => 6,
        }
    }
}

impl Display for Category {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug)]
pub enum CoreError {
    InvalidInput {
        code: &'static str,
    },
    NotFound {
        kind: &'static str,
        id: u64,
    },
    Rejected {
        reject: Reject,
        detail: Option<RejectDetail>,
    },
    BatchRejected {
        index: usize,
        reject: Reject,
        detail: Option<RejectDetail>,
    },
    LastIdMismatch {
        expected: u64,
        actual: u64,
    },
    KeyMissing {
        key: String,
        index: Option<usize>,
    },
    KeyRetired {
        key: String,
        id: u64,
        index: Option<usize>,
    },
    BatchRef {
        index: usize,
        field: &'static str,
        code: &'static str,
    },
    Replay {
        expected_seq: u64,
        reason: Reason,
    },
    Locked,
    BadVersion,
    CorruptHeader,
    Corrupt {
        offset: u64,
        damage: Damage,
    },
    ReadOnly,
    Poisoned,
    Torn,
    Sequence {
        expected: u64,
        actual: u64,
    },
    SeqExhausted,
    Frame(FrameError),
    Io {
        op: &'static str,
    },
    ExportV1 {
        seq: u64,
        code: &'static str,
    },
    LegacyStore,
    HeaderOnly,
    LockMissing,
}

impl CoreError {
    pub fn category(&self) -> Category {
        match self {
            Self::InvalidInput { .. } | Self::BatchRef { .. } | Self::LegacyStore => {
                Category::InvalidInput
            }
            Self::NotFound { .. }
            | Self::KeyMissing { .. }
            | Self::KeyRetired { .. }
            | Self::HeaderOnly => Category::NotFound,
            Self::Locked | Self::LastIdMismatch { .. } => Category::Conflict,
            Self::Rejected { reject, .. } | Self::BatchRejected { reject, .. } => {
                reject_category(*reject)
            }
            Self::ExportV1 { code, .. } if *code == "edgeExists" => Category::Conflict,
            Self::Replay { .. }
            | Self::Sequence { .. }
            | Self::SeqExhausted
            | Self::ExportV1 { .. } => Category::Invariant,
            Self::BadVersion
            | Self::CorruptHeader
            | Self::Corrupt { .. }
            | Self::ReadOnly
            | Self::Poisoned
            | Self::Torn
            | Self::LockMissing
            | Self::Frame(_)
            | Self::Io { .. } => Category::Storage,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidInput { code } => code,
            Self::NotFound { .. }
            | Self::KeyMissing { .. }
            | Self::KeyRetired { .. }
            | Self::HeaderOnly => "notFound",
            Self::LastIdMismatch { .. } => "expectLastId",
            Self::BatchRef { code, .. } => code,
            Self::Rejected { reject, .. } | Self::BatchRejected { reject, .. } => reject.as_str(),
            Self::Replay { reason, .. } => reason.as_str(),
            Self::Locked => "locked",
            Self::BadVersion => "badVersion",
            Self::CorruptHeader => "corruptHeader",
            Self::Corrupt { damage, .. } => damage.as_str(),
            Self::ReadOnly => "readOnly",
            Self::Poisoned => "poisoned",
            Self::Torn => "torn",
            Self::LockMissing => "lockMissing",
            Self::Sequence { .. } => "wrongSeq",
            Self::SeqExhausted => "idsExhausted",
            Self::Frame(error) => error.as_str(),
            Self::Io { .. } => "io",
            Self::ExportV1 { code, .. } => code,
            Self::LegacyStore => "legacyStore",
        }
    }

    pub fn detail(&self) -> Option<&'static str> {
        match self {
            Self::HeaderOnly => Some("headerOnly"),
            _ => None,
        }
    }

    pub fn expected_seq(&self) -> Option<u64> {
        match self {
            Self::Replay { expected_seq, .. } => Some(*expected_seq),
            Self::Sequence { expected, .. } => Some(*expected),
            Self::ExportV1 { seq, .. } => Some(*seq),
            _ => None,
        }
    }

    pub fn reason(&self) -> Option<Reason> {
        match self {
            Self::Replay { reason, .. } => Some(*reason),
            Self::Rejected { reject, .. } | Self::BatchRejected { reject, .. } => {
                Some(Reason::Rejected(*reject))
            }
            Self::Sequence { .. } => Some(Reason::WrongSeq),
            _ => None,
        }
    }

    pub fn batch_index(&self) -> Option<usize> {
        match self {
            Self::BatchRejected { index, .. } | Self::BatchRef { index, .. } => Some(*index),
            Self::KeyMissing { index, .. } | Self::KeyRetired { index, .. } => *index,
            _ => None,
        }
    }

    pub fn last_id_mismatch(&self) -> Option<(u64, u64)> {
        match self {
            Self::LastIdMismatch { expected, actual } => Some((*expected, *actual)),
            _ => None,
        }
    }

    pub fn key_error(&self) -> Option<(&str, Option<u64>)> {
        match self {
            Self::KeyMissing { key, .. } => Some((key.as_str(), None)),
            Self::KeyRetired { key, id, .. } => Some((key.as_str(), Some(*id))),
            _ => None,
        }
    }

    pub fn batch_ref_field(&self) -> Option<&'static str> {
        match self {
            Self::BatchRef { field, .. } => Some(*field),
            _ => None,
        }
    }

    pub fn reject_kind_name(&self) -> Option<&str> {
        match self.reject_detail() {
            Some(RejectDetail::KindName(name)) => Some(name.as_str()),
            Some(RejectDetail::Key(_)) | None => None,
        }
    }

    pub fn reject_key(&self) -> Option<&str> {
        match self.reject_detail() {
            Some(RejectDetail::Key(key)) => Some(key.as_str()),
            Some(RejectDetail::KindName(_)) | None => None,
        }
    }

    fn reject_detail(&self) -> Option<&RejectDetail> {
        match self {
            Self::Rejected { detail, .. } | Self::BatchRejected { detail, .. } => detail.as_ref(),
            _ => None,
        }
    }
}

impl Display for CoreError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidInput { code } => write!(f, "invalidInput {code}"),
            Self::NotFound { kind, id } => write!(f, "notFound {kind} {id}"),
            Self::Rejected { reject, .. } => write!(f, "{reject}"),
            Self::BatchRejected { index, reject, .. } => write!(f, "batch {index} {reject}"),
            Self::LastIdMismatch { expected, actual } => {
                write!(f, "expectLastId {expected} lastId {actual}")
            }
            Self::KeyMissing { key, .. } => write!(f, "notFound key {key}"),
            Self::KeyRetired { key, id, .. } => write!(f, "notFound key {key} {id}"),
            Self::BatchRef { index, field, code } => write!(f, "batch {index} {field} {code}"),
            Self::Replay {
                expected_seq,
                reason,
            } => write!(f, "fault {expected_seq} {reason}"),
            Self::Locked => f.write_str("locked"),
            Self::BadVersion => f.write_str("badVersion"),
            Self::CorruptHeader => f.write_str("corruptHeader"),
            Self::Corrupt { offset, damage } => write!(f, "{damage} at {offset}"),
            Self::ReadOnly => f.write_str("readOnly"),
            Self::Poisoned => f.write_str("poisoned"),
            Self::Torn => f.write_str("torn"),
            Self::Sequence { expected, actual } => {
                write!(f, "sequence {actual} expected {expected}")
            }
            Self::SeqExhausted => f.write_str("sequence exhausted"),
            Self::Frame(error) => write!(f, "{error}"),
            Self::Io { op } => write!(f, "io {op}"),
            Self::ExportV1 { seq, code } => write!(f, "{code} at {seq}"),
            Self::LegacyStore => f.write_str("legacyStore"),
            Self::HeaderOnly => f.write_str("notFound headerOnly"),
            Self::LockMissing => f.write_str("lockMissing"),
        }
    }
}

impl std::error::Error for CoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Rejected { reject, .. } | Self::BatchRejected { reject, .. } => Some(reject),
            Self::Replay { reason, .. } => Some(reason),
            Self::Corrupt { damage, .. } => Some(damage),
            Self::Frame(error) => Some(error),
            Self::InvalidInput { .. }
            | Self::NotFound { .. }
            | Self::LastIdMismatch { .. }
            | Self::KeyMissing { .. }
            | Self::KeyRetired { .. }
            | Self::BatchRef { .. }
            | Self::Locked
            | Self::BadVersion
            | Self::CorruptHeader
            | Self::ReadOnly
            | Self::Poisoned
            | Self::Torn
            | Self::Sequence { .. }
            | Self::SeqExhausted
            | Self::Io { .. }
            | Self::ExportV1 { .. }
            | Self::LegacyStore
            | Self::HeaderOnly
            | Self::LockMissing => None,
        }
    }
}

pub fn reject_detail(op: &Op, reject: Reject) -> Option<RejectDetail> {
    if let Some(name) = kind_name_detail(op, reject) {
        return Some(RejectDetail::KindName(name));
    }
    key_detail(op, reject).map(RejectDetail::Key)
}

fn kind_name_detail(op: &Op, reject: Reject) -> Option<String> {
    if !kind_name_reject(reject) {
        return None;
    }
    op_kind_name(op).map(str::to_string)
}

fn kind_name_reject(reject: Reject) -> bool {
    matches!(
        reject,
        Reject::KindInactive
            | Reject::KindUnknown
            | Reject::KindAlreadyRetired
            | Reject::KindWasRetired
            | Reject::KindExists
            | Reject::NodeKindNotPresent
    )
}

fn op_kind_name(op: &Op) -> Option<&str> {
    match op {
        Op::AddKind { kind }
        | Op::RetireKind { kind }
        | Op::CreateNode { kind, .. }
        | Op::SetNodeKind { kind, .. }
        | Op::UnsetNodeKind { kind, .. }
        | Op::CreateEdge { kind, .. }
        | Op::LabelEdge { kind, .. } => Some(kind.as_str()),
        Op::RetireNode { .. }
        | Op::RetireEdge { .. }
        | Op::AcquireClaim { .. }
        | Op::RetireClaim { .. }
        | Op::TransferClaim { .. } => None,
    }
}

fn key_detail(op: &Op, reject: Reject) -> Option<String> {
    match (op, reject) {
        (Op::CreateNode { key: Some(key), .. }, Reject::KeyExists | Reject::KeyWasRetired) => {
            Some(key.clone())
        }
        _ => None,
    }
}

pub fn reject_category(reject: Reject) -> Category {
    match reject {
        Reject::KindUnknown
        | Reject::NodeUnknown
        | Reject::EdgeUnknown
        | Reject::EndpointUnknown
        | Reject::ClaimNodeUnknown
        | Reject::ClaimUnknown => Category::NotFound,
        Reject::NodeHeld | Reject::ClaimExpired | Reject::KeyExists | Reject::EdgeExists => {
            Category::Conflict
        }
        Reject::TooLarge
        | Reject::IdsExhausted
        | Reject::ClockRewind
        | Reject::EmptyKind
        | Reject::KindWasRetired
        | Reject::KindExists
        | Reject::KindAlreadyRetired
        | Reject::EmptyKey
        | Reject::KeyWasRetired
        | Reject::KindInactive
        | Reject::NodeRetired
        | Reject::NodeKindNotPresent
        | Reject::EdgeRetired
        | Reject::EndpointRetired
        | Reject::ClaimNodeRetired
        | Reject::ExpiryNotFuture
        | Reject::ClaimAlreadyRetired
        | Reject::TransferNodeRetired => Category::Invariant,
    }
}

pub fn map_store(error: StoreError) -> CoreError {
    match error {
        StoreError::Io { op, .. } => CoreError::Io { op },
        StoreError::CorruptHeader => CoreError::CorruptHeader,
        StoreError::BadVersion => CoreError::BadVersion,
        StoreError::Frame(frame) => CoreError::Frame(frame),
        StoreError::Corrupt { offset, damage } => CoreError::Corrupt { offset, damage },
        StoreError::Locked => CoreError::Locked,
        StoreError::Torn => CoreError::Torn,
        StoreError::ReadOnly => CoreError::ReadOnly,
        StoreError::Sequence { expected, actual } => CoreError::Sequence { expected, actual },
        StoreError::SeqExhausted => CoreError::SeqExhausted,
        StoreError::Poisoned => CoreError::Poisoned,
        StoreError::Legacy => CoreError::LegacyStore,
        StoreError::NotFound => CoreError::NotFound {
            kind: "store",
            id: 0,
        },
        StoreError::HeaderOnly => CoreError::HeaderOnly,
        StoreError::LockMissing => CoreError::LockMissing,
    }
}
