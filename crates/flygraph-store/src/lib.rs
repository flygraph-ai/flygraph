#![forbid(unsafe_code)]

mod engine;
mod error;
mod lock;
mod v1;

pub use engine::{Store, lock_path, log_path};
pub use error::StoreError;
pub use flygraph_spec::{Damage, LogEvent};
pub use v1::{V1Export, V1TimedOp, export_v1};

pub const LOG_NAME: &str = "log";
pub const LOCK_NAME: &str = "lock";
