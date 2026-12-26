#![forbid(unsafe_code)]

mod engine;
mod error;
mod lock;

pub use engine::{Store, lock_path, log_path};
pub use error::StoreError;
pub use flygraph_spec::{Damage, LogEvent};

pub const LOG_NAME: &str = "log";
pub const LOCK_NAME: &str = "lock";
