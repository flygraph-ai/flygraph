#![forbid(unsafe_code)]

mod engine;
mod error;
mod lock;
mod v1;

pub use engine::{Repair, Store, lock_path, log_path};
pub use error::{StoreError, StoreOpenError};
pub use flygraph_spec::{Damage, LogEvent};
pub use v1::read_v1_events;

pub const LOG_NAME: &str = "log";
pub const LOCK_NAME: &str = "lock";
pub const LEGACY_DB_NAME: &str = "flygraph.db";
