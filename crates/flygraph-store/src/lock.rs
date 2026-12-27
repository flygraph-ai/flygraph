use crate::StoreError;
use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

pub(crate) fn open_lock_file(path: &Path) -> Result<File, StoreError> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|source| StoreError::io("open lock", source))
}

pub(crate) fn open_lock_existing(path: &Path) -> Result<File, StoreError> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(|source| StoreError::io("open lock", source))
}

pub(crate) fn lock_exclusive(file: &File) -> Result<(), StoreError> {
    file.lock().map_err(|source| StoreError::io("lock", source))
}

pub(crate) fn try_lock_exclusive(file: &File) -> Result<(), StoreError> {
    match file.try_lock() {
        Ok(()) => Ok(()),
        Err(TryLockError::WouldBlock) => Err(StoreError::Locked),
        Err(TryLockError::Error(source)) => Err(StoreError::io("try lock", source)),
    }
}

pub(crate) fn lock_shared(file: &File) -> Result<(), StoreError> {
    file.lock_shared()
        .map_err(|source| StoreError::io("lock shared", source))
}

pub(crate) fn lock_exclusive_wait(file: &File, wait_ms: u64) -> Result<(), StoreError> {
    wait_lock(file, wait_ms, false)
}

pub(crate) fn lock_shared_wait(file: &File, wait_ms: u64) -> Result<(), StoreError> {
    wait_lock(file, wait_ms, true)
}

fn wait_lock(file: &File, wait_ms: u64, shared: bool) -> Result<(), StoreError> {
    let deadline = Instant::now().checked_add(Duration::from_millis(wait_ms));
    let mut delay = 1u64;
    loop {
        match try_once(file, shared) {
            Ok(()) => return Ok(()),
            Err(StoreError::Locked) => {
                if deadline_passed(deadline) {
                    return Err(StoreError::Locked);
                }
                thread::sleep(capped_sleep(delay, deadline));
                delay = delay.saturating_mul(2).min(50);
            }
            Err(error) => return Err(error),
        }
    }
}

fn deadline_passed(deadline: Option<Instant>) -> bool {
    match deadline {
        Some(limit) => Instant::now() >= limit,
        None => false,
    }
}

fn capped_sleep(delay: u64, deadline: Option<Instant>) -> Duration {
    let wanted = Duration::from_millis(delay);
    match deadline {
        Some(limit) => wanted.min(limit.saturating_duration_since(Instant::now())),
        None => wanted,
    }
}

fn try_once(file: &File, shared: bool) -> Result<(), StoreError> {
    if shared {
        match file.try_lock_shared() {
            Ok(()) => Ok(()),
            Err(TryLockError::WouldBlock) => Err(StoreError::Locked),
            Err(TryLockError::Error(source)) => Err(StoreError::io("try lock shared", source)),
        }
    } else {
        try_lock_exclusive(file)
    }
}

pub(crate) fn unlock(file: &File) {
    let _ = file.unlock();
}
