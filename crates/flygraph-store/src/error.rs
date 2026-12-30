use flygraph_spec::{Damage, FrameError};
use std::fmt::{Display, Formatter};
use std::io;

#[derive(Debug)]
pub enum StoreError {
    Io { op: &'static str, source: io::Error },
    CorruptHeader,
    BadVersion,
    Frame(FrameError),
    Corrupt { offset: u64, damage: Damage },
    Locked,
    Torn,
    ReadOnly,
    Sequence { expected: u64, actual: u64 },
    SeqExhausted,
    Poisoned,
    Legacy,
    NotFound,
    HeaderOnly,
    LockMissing,
}

pub struct StoreOpenError {
    pub error: StoreError,
    pub repairs: Vec<crate::Repair>,
}

impl StoreError {
    pub(crate) fn io(op: &'static str, source: io::Error) -> Self {
        Self::Io { op, source }
    }
}

impl From<StoreError> for StoreOpenError {
    fn from(error: StoreError) -> Self {
        Self {
            error,
            repairs: Vec::new(),
        }
    }
}

impl Display for StoreError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io { op, .. } => write!(f, "io {op}"),
            Self::CorruptHeader => f.write_str("corruptHeader"),
            Self::BadVersion => f.write_str("badVersion"),
            Self::Frame(error) => write!(f, "{error}"),
            Self::Corrupt { offset, damage } => write!(f, "{damage} at {offset}"),
            Self::Locked => f.write_str("locked"),
            Self::Torn => f.write_str("torn"),
            Self::ReadOnly => f.write_str("read only"),
            Self::Sequence { expected, actual } => {
                write!(f, "sequence {actual} expected {expected}")
            }
            Self::SeqExhausted => f.write_str("sequence exhausted"),
            Self::Poisoned => f.write_str("poisoned"),
            Self::Legacy => f.write_str("legacyStore"),
            Self::NotFound => f.write_str("notFound"),
            Self::HeaderOnly => f.write_str("headerOnly"),
            Self::LockMissing => f.write_str("lockMissing"),
        }
    }
}

impl std::error::Error for StoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Frame(error) => Some(error),
            Self::Corrupt { damage, .. } => Some(damage),
            Self::CorruptHeader
            | Self::BadVersion
            | Self::Locked
            | Self::Torn
            | Self::ReadOnly
            | Self::Sequence { .. }
            | Self::SeqExhausted
            | Self::Poisoned
            | Self::Legacy
            | Self::NotFound
            | Self::HeaderOnly
            | Self::LockMissing => None,
        }
    }
}
