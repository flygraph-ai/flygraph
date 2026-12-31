use crate::error::StoreError;
use crate::lock;
use crate::{LEGACY_DB_NAME, LOCK_NAME, LOG_NAME};
use flygraph_spec::{
    Damage, FrameRead, HEADER_LEN, Header, HeaderError, LogEvent, decode_header, encode_frame,
    encode_header, log_header, read_frame,
};
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const LOG_TMP_NAME: &str = "log.tmp";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Repair {
    TruncatedTorn { bytes: u64 },
    RecreatedLock,
    CompletedGenesis,
}

pub struct Store {
    log: File,
    lock: File,
    header: Header,
    frames: Vec<Vec<LogEvent>>,
    len: u64,
    halt: Option<(u64, Damage)>,
    writable: bool,
    poisoned: bool,
    created: bool,
    repairs: Vec<Repair>,
}

enum Scan {
    Clean {
        frames: Vec<Vec<LogEvent>>,
        valid: usize,
    },
    Torn {
        frames: Vec<Vec<LogEvent>>,
        valid: usize,
    },
    Corrupt {
        frames: Vec<Vec<LogEvent>>,
        offset: usize,
        damage: Damage,
    },
}

enum Entry {
    Absent,
    Regular,
}

enum LockWait {
    Block,
    Try,
    Wait(u64),
}

struct Progress {
    repairs: Vec<Repair>,
}

impl Progress {
    fn new() -> Self {
        Self {
            repairs: Vec::new(),
        }
    }

    fn lock_created(&mut self) {
        self.repairs.push(Repair::RecreatedLock);
    }

    fn truncated(&mut self, bytes: u64) {
        self.repairs.push(Repair::TruncatedTorn { bytes });
    }

    fn genesis(&mut self) {
        self.repairs.push(Repair::CompletedGenesis);
    }

    fn fail(&self, error: StoreError) -> crate::StoreOpenError {
        crate::StoreOpenError {
            error,
            repairs: self.repairs.clone(),
        }
    }
}

fn keep_progress<T>(
    progress: &Progress,
    result: Result<T, StoreError>,
) -> Result<T, crate::StoreOpenError> {
    result.map_err(|error| progress.fail(error))
}

impl Store {
    pub fn create(dir: &Path, first: &[LogEvent]) -> Result<Self, StoreError> {
        create_store(dir, first, LockWait::Block).map_err(|fail| fail.error)
    }

    pub fn try_create(dir: &Path, first: &[LogEvent]) -> Result<Self, StoreError> {
        create_store(dir, first, LockWait::Try).map_err(|fail| fail.error)
    }

    pub fn create_wait(dir: &Path, first: &[LogEvent], wait_ms: u64) -> Result<Self, StoreError> {
        create_store(dir, first, LockWait::Wait(wait_ms)).map_err(|fail| fail.error)
    }

    pub fn create_reported(dir: &Path, first: &[LogEvent]) -> Result<Self, crate::StoreOpenError> {
        create_store(dir, first, LockWait::Block)
    }

    pub fn try_create_reported(
        dir: &Path,
        first: &[LogEvent],
    ) -> Result<Self, crate::StoreOpenError> {
        create_store(dir, first, LockWait::Try)
    }

    pub fn create_wait_reported(
        dir: &Path,
        first: &[LogEvent],
        wait_ms: u64,
    ) -> Result<Self, crate::StoreOpenError> {
        create_store(dir, first, LockWait::Wait(wait_ms))
    }

    pub fn open(dir: &Path) -> Result<Self, StoreError> {
        open_write(dir, LockWait::Block).map_err(|fail| fail.error)
    }

    pub fn try_open(dir: &Path) -> Result<Self, StoreError> {
        open_write(dir, LockWait::Try).map_err(|fail| fail.error)
    }

    pub fn open_wait(dir: &Path, wait_ms: u64) -> Result<Self, StoreError> {
        open_write(dir, LockWait::Wait(wait_ms)).map_err(|fail| fail.error)
    }

    pub fn open_reported(dir: &Path) -> Result<Self, crate::StoreOpenError> {
        open_write(dir, LockWait::Block)
    }

    pub fn try_open_reported(dir: &Path) -> Result<Self, crate::StoreOpenError> {
        open_write(dir, LockWait::Try)
    }

    pub fn open_wait_reported(dir: &Path, wait_ms: u64) -> Result<Self, crate::StoreOpenError> {
        open_write(dir, LockWait::Wait(wait_ms))
    }

    pub fn open_shared(dir: &Path) -> Result<Self, StoreError> {
        open_read(dir, LockWait::Block)
    }

    pub fn open_shared_wait(dir: &Path, wait_ms: u64) -> Result<Self, StoreError> {
        open_read(dir, LockWait::Wait(wait_ms))
    }

    pub fn append(&mut self, events: &[LogEvent]) -> Result<(), StoreError> {
        if let Some((offset, damage)) = self.halt {
            return Err(StoreError::Corrupt { offset, damage });
        }
        if self.poisoned {
            return Err(StoreError::Poisoned);
        }
        if !self.writable {
            return Err(StoreError::ReadOnly);
        }
        let frame = encode_frame(events).map_err(StoreError::Frame)?;
        check_sequence(events, self.last_seq())?;
        if let Err(error) = write_frame(&mut self.log, self.len, &frame) {
            self.poisoned = true;
            self.writable = false;
            return Err(error);
        }
        self.len += frame.len() as u64;
        self.frames.push(events.to_vec());
        Ok(())
    }

    pub fn frames(&self) -> &[Vec<LogEvent>] {
        &self.frames
    }

    pub fn events(&self) -> impl Iterator<Item = &LogEvent> {
        self.frames.iter().flatten()
    }

    pub fn last_seq(&self) -> u64 {
        match self.events().last() {
            Some(event) => event.seq,
            None => 0,
        }
    }

    pub fn header(&self) -> Header {
        self.header
    }

    pub fn halt(&self) -> Option<(u64, Damage)> {
        self.halt
    }

    pub fn poisoned(&self) -> bool {
        self.poisoned
    }

    pub fn len(&self) -> u64 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    pub fn created(&self) -> bool {
        self.created
    }

    pub fn repairs(&self) -> &[Repair] {
        &self.repairs
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        lock::unlock(&self.lock);
    }
}

fn create_store(
    dir: &Path,
    first: &[LogEvent],
    wait: LockWait,
) -> Result<Store, crate::StoreOpenError> {
    inspect_create_path(dir)?;
    refuse_legacy_if_present(dir)?;
    if matches!(dir_kind(dir)?, Entry::Absent) {
        return create_absent(dir, first, wait);
    }
    refuse_legacy(dir)?;
    inspect_named_entry(&dir.join(LOCK_NAME), "open lock")?;
    inspect_named_entry(&dir.join(LOG_NAME), "open log")?;
    match entry_kind(&dir.join(LOG_NAME))? {
        Entry::Absent => create_absent(dir, first, wait),
        Entry::Regular => create_present(dir, first, wait),
    }
}

fn create_absent(
    dir: &Path,
    first: &[LogEvent],
    wait: LockWait,
) -> Result<Store, crate::StoreOpenError> {
    prepare_dir(dir)?;
    refuse_legacy(dir)?;
    let (lock, progress) = take_exclusive_lock(dir, true, wait)?;
    match keep_progress(&progress, entry_kind(&dir.join(LOG_NAME)))? {
        Entry::Absent => keep_progress(&progress, write_new_log(dir, first, lock)),
        Entry::Regular => create_locked(dir, first, lock, progress),
    }
}

fn create_present(
    dir: &Path,
    first: &[LogEvent],
    wait: LockWait,
) -> Result<Store, crate::StoreOpenError> {
    let bytes = read_log_bytes(dir)?;
    refuse_unrepairable_create(&bytes)?;
    inspect_named_entry(&dir.join(LOCK_NAME), "open lock")?;
    let (lock, progress) = take_exclusive_lock(dir, true, wait)?;
    create_locked(dir, first, lock, progress)
}

fn create_locked(
    dir: &Path,
    first: &[LogEvent],
    lock: File,
    progress: Progress,
) -> Result<Store, crate::StoreOpenError> {
    let path = dir.join(LOG_NAME);
    match keep_progress(&progress, entry_kind(&path))? {
        Entry::Absent => keep_progress(&progress, write_new_log(dir, first, lock)),
        Entry::Regular => create_locked_regular(dir, path, first, lock, progress),
    }
}

fn create_locked_regular(
    dir: &Path,
    path: PathBuf,
    first: &[LogEvent],
    lock: File,
    progress: Progress,
) -> Result<Store, crate::StoreOpenError> {
    let mut log = keep_progress(&progress, open_existing_log(&path, true))?;
    let bytes = keep_progress(&progress, read_all(&mut log))?;
    match classify_bytes(&bytes) {
        ByteClass::HeaderOnly { torn } => {
            complete_header_only(dir, log, lock, first, &bytes, torn, progress)
        }
        ByteClass::Complete { .. } => load_writable(dir, log, lock, &bytes, progress, false),
        ByteClass::Halted | ByteClass::Bad(_) => Err(progress.fail(classify_error(&bytes))),
    }
}

fn refuse_unrepairable_create(bytes: &[u8]) -> Result<(), StoreError> {
    match classify_bytes(bytes) {
        ByteClass::HeaderOnly { .. } | ByteClass::Complete { .. } => Ok(()),
        ByteClass::Halted => halted_error(bytes),
        ByteClass::Bad(error) => Err(error),
    }
}

fn classify_error(bytes: &[u8]) -> StoreError {
    match classify_bytes(bytes) {
        ByteClass::Halted => match halted_error(bytes) {
            Err(error) => error,
            Ok(()) => StoreError::CorruptHeader,
        },
        ByteClass::Bad(error) => error,
        ByteClass::HeaderOnly { torn: true } => StoreError::Torn,
        ByteClass::HeaderOnly { torn: false } => StoreError::HeaderOnly,
        ByteClass::Complete { .. } => StoreError::CorruptHeader,
    }
}

fn write_new_log(dir: &Path, first: &[LogEvent], lock: File) -> Result<Store, StoreError> {
    persist_new_log(dir, first)?;
    let path = dir.join(LOG_NAME);
    let log = open_existing_log(&path, true)?;
    let frame = encode_frame(first).map_err(StoreError::Frame)?;
    Ok(Store {
        log,
        lock,
        header: log_header(),
        frames: vec![first.to_vec()],
        len: (HEADER_LEN + frame.len()) as u64,
        halt: None,
        writable: true,
        poisoned: false,
        created: true,
        repairs: Vec::new(),
    })
}

fn complete_header_only(
    dir: &Path,
    mut log: File,
    lock: File,
    first: &[LogEvent],
    bytes: &[u8],
    torn: bool,
    mut progress: Progress,
) -> Result<Store, crate::StoreOpenError> {
    let kept = keep_header_bytes(dir, &log, bytes, torn, &mut progress)?;
    let frame = keep_progress(&progress, encode_frame(first).map_err(StoreError::Frame))?;
    keep_progress(&progress, check_sequence(first, 0))?;
    keep_progress(&progress, write_frame_bytes(&mut log, kept as u64, &frame))?;
    progress.genesis();
    keep_progress(&progress, sync_frame(&log))?;
    Ok(Store {
        log,
        lock,
        header: log_header(),
        frames: vec![first.to_vec()],
        len: (kept + frame.len()) as u64,
        halt: None,
        writable: true,
        poisoned: false,
        created: true,
        repairs: progress.repairs,
    })
}

fn keep_header_bytes(
    dir: &Path,
    log: &File,
    bytes: &[u8],
    torn: bool,
    progress: &mut Progress,
) -> Result<usize, crate::StoreOpenError> {
    if !torn {
        return Ok(bytes.len());
    }
    let kept = kept_len(bytes);
    let removed = (bytes.len() - kept) as u64;
    let truncated = truncate_torn(dir, log, kept, removed, progress);
    keep_progress(progress, truncated)?;
    Ok(kept)
}

fn open_write(dir: &Path, wait: LockWait) -> Result<Store, crate::StoreOpenError> {
    inspect_open_path(dir)?;
    refuse_legacy(dir)?;
    require_log(dir)?;
    match entry_kind(&dir.join(LOCK_NAME))? {
        Entry::Absent => open_write_without_lock(dir, wait),
        Entry::Regular => open_write_with_lock(dir, wait),
    }
}

fn open_write_without_lock(dir: &Path, wait: LockWait) -> Result<Store, crate::StoreOpenError> {
    let bytes = read_log_bytes(dir)?;
    refuse_without_lock(&bytes)?;
    let (lock, progress) = take_exclusive_lock(dir, true, wait)?;
    let path = dir.join(LOG_NAME);
    match keep_progress(&progress, entry_kind(&path))? {
        Entry::Absent => Err(progress.fail(StoreError::NotFound)),
        Entry::Regular => open_locked_complete(dir, path, lock, progress),
    }
}

fn open_locked_complete(
    dir: &Path,
    path: PathBuf,
    lock: File,
    progress: Progress,
) -> Result<Store, crate::StoreOpenError> {
    let mut log = keep_progress(&progress, open_existing_log(&path, true))?;
    let bytes = keep_progress(&progress, read_all(&mut log))?;
    match classify_bytes(&bytes) {
        ByteClass::Complete { .. } => load_writable(dir, log, lock, &bytes, progress, false),
        _ => Err(progress.fail(classify_error(&bytes))),
    }
}

fn open_write_with_lock(dir: &Path, wait: LockWait) -> Result<Store, crate::StoreOpenError> {
    let (lock, progress) = take_exclusive_lock(dir, false, wait)?;
    let path = dir.join(LOG_NAME);
    match keep_progress(&progress, entry_kind(&path))? {
        Entry::Absent => Err(progress.fail(StoreError::NotFound)),
        Entry::Regular => open_write_locked_log(dir, path, lock, progress),
    }
}

fn open_write_locked_log(
    dir: &Path,
    path: PathBuf,
    lock: File,
    progress: Progress,
) -> Result<Store, crate::StoreOpenError> {
    let mut log = keep_progress(&progress, open_existing_log(&path, true))?;
    let bytes = keep_progress(&progress, read_all(&mut log))?;
    load_writable(dir, log, lock, &bytes, progress, false)
}

fn open_read(dir: &Path, wait: LockWait) -> Result<Store, StoreError> {
    inspect_open_path(dir)?;
    refuse_legacy(dir)?;
    require_log(dir)?;
    match entry_kind(&dir.join(LOCK_NAME))? {
        Entry::Absent => Err(StoreError::LockMissing),
        Entry::Regular => {
            let lock = take_shared_lock(dir, wait)?;
            let path = dir.join(LOG_NAME);
            let mut log = open_existing_log(&path, false)?;
            let bytes = read_all(&mut log)?;
            load_readable(log, lock, &bytes)
        }
    }
}

fn load_writable(
    dir: &Path,
    log: File,
    lock: File,
    bytes: &[u8],
    progress: Progress,
    created: bool,
) -> Result<Store, crate::StoreOpenError> {
    match classify_bytes(bytes) {
        ByteClass::Bad(error) => Err(progress.fail(error)),
        ByteClass::HeaderOnly { torn: false } => Err(progress.fail(StoreError::HeaderOnly)),
        ByteClass::HeaderOnly { torn: true } => Err(progress.fail(StoreError::Torn)),
        ByteClass::Halted | ByteClass::Complete { torn: false } => {
            finish_writable(log, lock, bytes, progress, created)
        }
        ByteClass::Complete { torn: true } => recover_complete(dir, log, lock, bytes, progress),
    }
}

fn finish_writable(
    log: File,
    lock: File,
    bytes: &[u8],
    progress: Progress,
    created: bool,
) -> Result<Store, crate::StoreOpenError> {
    let mut store = keep_progress(&progress, load_existing(log, lock, true, bytes))?;
    store.created = created;
    store.repairs = progress.repairs;
    Ok(store)
}

fn recover_complete(
    dir: &Path,
    log: File,
    lock: File,
    bytes: &[u8],
    mut progress: Progress,
) -> Result<Store, crate::StoreOpenError> {
    let kept = kept_len(bytes);
    let removed = (bytes.len() - kept) as u64;
    let truncated = truncate_torn(dir, &log, kept, removed, &mut progress);
    keep_progress(&progress, truncated)?;
    finish_writable(log, lock, &bytes[..kept], progress, false)
}

fn load_readable(log: File, lock: File, bytes: &[u8]) -> Result<Store, StoreError> {
    match classify_bytes(bytes) {
        ByteClass::Bad(error) => Err(error),
        ByteClass::HeaderOnly { torn: false } => Err(StoreError::HeaderOnly),
        ByteClass::HeaderOnly { torn: true } | ByteClass::Complete { torn: true } => {
            Err(StoreError::Torn)
        }
        ByteClass::Halted | ByteClass::Complete { torn: false } => {
            load_existing(log, lock, false, bytes)
        }
    }
}

fn load_existing(log: File, lock: File, writable: bool, bytes: &[u8]) -> Result<Store, StoreError> {
    let header = decode_store_header(bytes)?;
    match scan_frames(&bytes[HEADER_LEN..]) {
        Scan::Clean { frames, valid } => ready(log, lock, header, frames, valid, None, writable),
        Scan::Torn { frames, valid } => ready(log, lock, header, frames, valid, None, writable),
        Scan::Corrupt {
            frames,
            offset,
            damage,
        } => ready(
            log,
            lock,
            header,
            frames,
            offset,
            Some(((HEADER_LEN + offset) as u64, damage)),
            false,
        ),
    }
}

enum ByteClass {
    Bad(StoreError),
    HeaderOnly { torn: bool },
    Complete { torn: bool },
    Halted,
}

fn classify_bytes(bytes: &[u8]) -> ByteClass {
    if bytes.is_empty() {
        return ByteClass::Bad(StoreError::CorruptHeader);
    }
    if let Err(error) = decode_store_header(bytes) {
        return ByteClass::Bad(error);
    }
    match scan_frames(&bytes[HEADER_LEN..]) {
        Scan::Clean { frames, valid } => frame_class(frames.is_empty(), valid, bytes.len(), false),
        Scan::Torn { frames, valid } => frame_class(frames.is_empty(), valid, bytes.len(), true),
        Scan::Corrupt { .. } => ByteClass::Halted,
    }
}

fn frame_class(empty: bool, valid: usize, total: usize, torn_scan: bool) -> ByteClass {
    let kept = HEADER_LEN + valid;
    let torn = torn_scan || kept != total;
    if empty {
        ByteClass::HeaderOnly { torn }
    } else {
        ByteClass::Complete { torn }
    }
}

fn refuse_without_lock(bytes: &[u8]) -> Result<(), StoreError> {
    match classify_bytes(bytes) {
        ByteClass::Complete { .. } => Ok(()),
        ByteClass::HeaderOnly { torn: false } => Err(StoreError::HeaderOnly),
        ByteClass::HeaderOnly { torn: true } => Err(StoreError::Torn),
        ByteClass::Halted => halted_error(bytes),
        ByteClass::Bad(error) => Err(error),
    }
}

fn halted_error(bytes: &[u8]) -> Result<(), StoreError> {
    match scan_frames(&bytes[HEADER_LEN..]) {
        Scan::Corrupt { offset, damage, .. } => Err(StoreError::Corrupt {
            offset: (HEADER_LEN + offset) as u64,
            damage,
        }),
        Scan::Clean { .. } | Scan::Torn { .. } => Err(StoreError::CorruptHeader),
    }
}

fn kept_len(bytes: &[u8]) -> usize {
    match scan_frames(&bytes[HEADER_LEN..]) {
        Scan::Clean { valid, .. }
        | Scan::Torn { valid, .. }
        | Scan::Corrupt { offset: valid, .. } => HEADER_LEN + valid,
    }
}

fn persist_new_log(dir: &Path, first: &[LogEvent]) -> Result<(), StoreError> {
    let tmp = dir.join(LOG_TMP_NAME);
    remove_tmp(&tmp)?;
    write_new_tmp(&tmp, first)?;
    fs::rename(&tmp, dir.join(LOG_NAME))
        .map_err(|source| StoreError::io("rename header", source))?;
    sync_dir(dir)
}

fn remove_tmp(tmp: &Path) -> Result<(), StoreError> {
    match fs::remove_file(tmp) {
        Ok(()) => Ok(()),
        Err(source) if source.kind() == ErrorKind::NotFound => Ok(()),
        Err(source) => Err(StoreError::io("remove tmp", source)),
    }
}

fn write_new_tmp(tmp: &Path, first: &[LogEvent]) -> Result<(), StoreError> {
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(tmp)
        .map_err(|source| StoreError::io("write header", source))?;
    let mut bytes = encode_header(log_header()).to_vec();
    bytes.extend(encode_frame(first).map_err(StoreError::Frame)?);
    file.write_all(&bytes)
        .map_err(|source| StoreError::io("write header", source))?;
    file.sync_all()
        .map_err(|source| StoreError::io("sync header", source))
}

fn truncate_torn(
    dir: &Path,
    log: &File,
    keep: usize,
    removed: u64,
    progress: &mut Progress,
) -> Result<(), StoreError> {
    log.set_len(keep as u64)
        .map_err(|source| StoreError::io("truncate torn", source))?;
    progress.truncated(removed);
    log.sync_all()
        .map_err(|source| StoreError::io("sync torn", source))?;
    sync_dir(dir)
}

fn take_exclusive_lock(
    dir: &Path,
    create: bool,
    wait: LockWait,
) -> Result<(File, Progress), crate::StoreOpenError> {
    let path = dir.join(LOCK_NAME);
    let (file, created) = open_lock_for_write(&path, create)?;
    let mut progress = Progress::new();
    if created {
        progress.lock_created();
    }
    keep_progress(&progress, apply_exclusive(&file, wait))?;
    Ok((file, progress))
}

fn apply_exclusive(file: &File, wait: LockWait) -> Result<(), StoreError> {
    match wait {
        LockWait::Block => lock::lock_exclusive(file),
        LockWait::Try => lock::try_lock_exclusive(file),
        LockWait::Wait(wait_ms) => lock::lock_exclusive_wait(file, wait_ms),
    }
}

fn open_lock_for_write(path: &Path, create: bool) -> Result<(File, bool), StoreError> {
    if !create {
        return Ok((lock::open_lock_existing(path)?, false));
    }
    match lock::create_lock_file(path) {
        Ok(file) => Ok((file, true)),
        Err(error) if lock_exists(&error) => Ok((lock::open_lock_existing(path)?, false)),
        Err(error) => Err(error),
    }
}

fn lock_exists(error: &StoreError) -> bool {
    match error {
        StoreError::Io { source, .. } => source.kind() == ErrorKind::AlreadyExists,
        _ => false,
    }
}

fn take_shared_lock(dir: &Path, wait: LockWait) -> Result<File, StoreError> {
    let file = lock::open_lock_existing(&dir.join(LOCK_NAME))?;
    match wait {
        LockWait::Block => lock::lock_shared(&file)?,
        LockWait::Try => lock::lock_shared(&file)?,
        LockWait::Wait(wait_ms) => lock::lock_shared_wait(&file, wait_ms)?,
    }
    Ok(file)
}

fn inspect_create_path(dir: &Path) -> Result<(), StoreError> {
    require_dir(dir)?;
    match dir_kind(dir)? {
        Entry::Absent => check_missing_ancestors(dir),
        Entry::Regular => Ok(()),
    }
}

fn inspect_open_path(dir: &Path) -> Result<(), StoreError> {
    require_dir(dir)?;
    match dir_kind(dir)? {
        Entry::Absent => {
            check_missing_ancestors(dir)?;
            Err(StoreError::NotFound)
        }
        Entry::Regular => Ok(()),
    }
}

fn dir_kind(dir: &Path) -> Result<Entry, StoreError> {
    match fs::symlink_metadata(dir) {
        Ok(meta) => {
            if dir_meta_is_dir(dir, &meta)? {
                Ok(Entry::Regular)
            } else {
                Err(StoreError::io(
                    "open dir",
                    std::io::Error::from(ErrorKind::NotADirectory),
                ))
            }
        }
        Err(source) if source.kind() == ErrorKind::NotFound => Ok(Entry::Absent),
        Err(source) => Err(StoreError::io("open dir", source)),
    }
}

fn dir_meta_is_dir(dir: &Path, meta: &Metadata) -> Result<bool, StoreError> {
    if meta.file_type().is_symlink() {
        match fs::metadata(dir) {
            Ok(followed) => Ok(followed.is_dir()),
            Err(_) => Ok(false),
        }
    } else {
        Ok(meta.is_dir())
    }
}

fn check_missing_ancestors(dir: &Path) -> Result<(), StoreError> {
    let mut current = dir.to_path_buf();
    loop {
        match current.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => {
                current = parent.to_path_buf();
                match dir_kind(&current)? {
                    Entry::Regular => return Ok(()),
                    Entry::Absent => {}
                }
            }
            _ => return Ok(()),
        }
    }
}

fn inspect_named_entry(path: &Path, op: &'static str) -> Result<Entry, StoreError> {
    match entry_kind_op(path, op)? {
        Entry::Absent => Ok(Entry::Absent),
        Entry::Regular => Ok(Entry::Regular),
    }
}

fn entry_kind(path: &Path) -> Result<Entry, StoreError> {
    entry_kind_op(path, "open log")
}

fn entry_kind_op(path: &Path, op: &'static str) -> Result<Entry, StoreError> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if file_meta_is_regular(path, &meta)? {
                Ok(Entry::Regular)
            } else {
                Err(StoreError::io(
                    op,
                    std::io::Error::from(ErrorKind::InvalidInput),
                ))
            }
        }
        Err(source) if source.kind() == ErrorKind::NotFound => Ok(Entry::Absent),
        Err(source) => Err(StoreError::io(op, source)),
    }
}

fn file_meta_is_regular(path: &Path, meta: &Metadata) -> Result<bool, StoreError> {
    if meta.file_type().is_symlink() {
        match fs::metadata(path) {
            Ok(followed) => Ok(followed.is_file()),
            Err(_) => Ok(false),
        }
    } else {
        Ok(meta.is_file())
    }
}

fn require_log(dir: &Path) -> Result<(), StoreError> {
    match entry_kind_op(&dir.join(LOG_NAME), "open log")? {
        Entry::Regular => Ok(()),
        Entry::Absent => Err(StoreError::NotFound),
    }
}

pub(crate) fn require_log_path(dir: &Path) -> Result<PathBuf, StoreError> {
    inspect_open_path(dir)?;
    refuse_legacy(dir)?;
    require_log(dir)?;
    Ok(dir.join(LOG_NAME))
}

fn read_log_bytes(dir: &Path) -> Result<Vec<u8>, StoreError> {
    fs::read(dir.join(LOG_NAME)).map_err(|source| StoreError::io("open log", source))
}

fn open_existing_log(path: &Path, writable: bool) -> Result<File, StoreError> {
    let mut options = OpenOptions::new();
    options.read(true);
    if writable {
        options.write(true);
    }
    options
        .open(path)
        .map_err(|source| StoreError::io("open log", source))
}

fn read_all(file: &mut File) -> Result<Vec<u8>, StoreError> {
    file.seek(SeekFrom::Start(0))
        .map_err(|source| StoreError::io("seek log", source))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|source| StoreError::io("read log", source))?;
    Ok(bytes)
}

fn decode_store_header(bytes: &[u8]) -> Result<Header, StoreError> {
    let (header, _) = decode_header(bytes).map_err(map_header)?;
    if header.first_seq != 1 {
        return Err(StoreError::CorruptHeader);
    }
    Ok(header)
}

fn map_header(error: HeaderError) -> StoreError {
    match error {
        HeaderError::CorruptHeader => StoreError::CorruptHeader,
        HeaderError::BadVersion => StoreError::BadVersion,
    }
}

fn ready(
    log: File,
    lock: File,
    header: Header,
    frames: Vec<Vec<LogEvent>>,
    valid: usize,
    halt: Option<(u64, Damage)>,
    writable: bool,
) -> Result<Store, StoreError> {
    Ok(Store {
        log,
        lock,
        header,
        frames,
        len: (HEADER_LEN + valid) as u64,
        halt,
        writable,
        poisoned: false,
        created: false,
        repairs: Vec::new(),
    })
}

fn scan_frames(bytes: &[u8]) -> Scan {
    let mut frames = Vec::new();
    let mut rest = bytes;
    let mut offset = 0usize;
    loop {
        match read_frame(rest) {
            FrameRead::Eof => {
                return Scan::Clean {
                    frames,
                    valid: offset,
                };
            }
            FrameRead::Torn => {
                return Scan::Torn {
                    frames,
                    valid: offset,
                };
            }
            FrameRead::Corrupt(damage) => {
                return Scan::Corrupt {
                    frames,
                    offset,
                    damage,
                };
            }
            FrameRead::Got { events, rest: next } => {
                offset += rest.len() - next.len();
                frames.push(events);
                rest = next;
            }
        }
    }
}

fn check_sequence(events: &[LogEvent], last: u64) -> Result<(), StoreError> {
    let mut expected = next_seq(last)?;
    for event in events {
        if event.seq != expected {
            return Err(StoreError::Sequence {
                expected,
                actual: event.seq,
            });
        }
        expected = next_seq(expected)?;
    }
    Ok(())
}

fn next_seq(seq: u64) -> Result<u64, StoreError> {
    seq.checked_add(1).ok_or(StoreError::SeqExhausted)
}

fn write_frame(log: &mut File, offset: u64, frame: &[u8]) -> Result<(), StoreError> {
    write_frame_bytes(log, offset, frame)?;
    sync_frame(log)
}

fn write_frame_bytes(log: &mut File, offset: u64, frame: &[u8]) -> Result<(), StoreError> {
    log.seek(SeekFrom::Start(offset))
        .map_err(|source| StoreError::io("seek append", source))?;
    log.write_all(frame)
        .map_err(|source| StoreError::io("write frame", source))
}

fn sync_frame(log: &File) -> Result<(), StoreError> {
    log.sync_all()
        .map_err(|source| StoreError::io("sync frame", source))
}

#[cfg(unix)]
fn sync_dir(dir: &Path) -> Result<(), StoreError> {
    let file = File::open(dir).map_err(|source| StoreError::io("open dir", source))?;
    file.sync_all()
        .map_err(|source| StoreError::io("sync dir", source))
}

#[cfg(not(unix))]
fn sync_dir(_dir: &Path) -> Result<(), StoreError> {
    Ok(())
}

fn refuse_legacy(dir: &Path) -> Result<(), StoreError> {
    if dir.join(LEGACY_DB_NAME).is_file() {
        Err(StoreError::Legacy)
    } else {
        Ok(())
    }
}

fn refuse_legacy_if_present(dir: &Path) -> Result<(), StoreError> {
    match dir_kind(dir)? {
        Entry::Absent => Ok(()),
        Entry::Regular => refuse_legacy(dir),
    }
}

fn require_dir(dir: &Path) -> Result<(), StoreError> {
    if dir.as_os_str().is_empty() {
        Err(StoreError::io(
            "open dir",
            std::io::Error::from(ErrorKind::InvalidInput),
        ))
    } else {
        Ok(())
    }
}

fn prepare_dir(dir: &Path) -> Result<(), StoreError> {
    let created = missing_dirs(dir);
    fs::create_dir_all(dir).map_err(|source| StoreError::io("create dir", source))?;
    sync_created(&created)
}

fn missing_dirs(dir: &Path) -> Vec<PathBuf> {
    let mut missing = Vec::new();
    let mut current = dir.to_path_buf();
    loop {
        if current.as_os_str().is_empty() || current.exists() {
            break;
        }
        missing.push(current.clone());
        match current.parent() {
            Some(parent) => current = parent.to_path_buf(),
            None => break,
        }
    }
    missing
}

fn sync_created(created: &[PathBuf]) -> Result<(), StoreError> {
    let mut index = created.len();
    while index > 0 {
        index -= 1;
        sync_parent(&created[index])?;
    }
    Ok(())
}

fn sync_parent(path: &Path) -> Result<(), StoreError> {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => sync_dir(parent),
        _ => sync_dir(Path::new(".")),
    }
}

pub fn log_path(dir: &Path) -> PathBuf {
    dir.join(LOG_NAME)
}

pub fn lock_path(dir: &Path) -> PathBuf {
    dir.join(LOCK_NAME)
}
