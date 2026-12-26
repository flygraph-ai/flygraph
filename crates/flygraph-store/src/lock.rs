use crate::StoreError;
use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;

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

pub(crate) fn unlock(file: &File) {
    let _ = file.unlock();
}
