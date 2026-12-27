use crate::error::StoreError;
use crate::lock;
use crate::{LEGACY_DB_NAME, LOCK_NAME, LOG_NAME};
use flygraph_spec::{
    Damage, FrameRead, HEADER_LEN, Header, HeaderError, LogEvent, decode_header, encode_frame,
    encode_header, log_header, read_frame,
};
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const LOG_TMP_NAME: &str = "log.tmp";

pub struct Store {
    log: File,
    lock: File,
    header: Header,
    frames: Vec<Vec<LogEvent>>,
    len: u64,
    halt: Option<(u64, Damage)>,
    writable: bool,
    poisoned: bool,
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

impl Store {
    pub fn open(dir: &Path) -> Result<Self, StoreError> {
        require_dir(dir)?;
        refuse_legacy(dir)?;
        prepare_dir(dir)?;
        let lock = lock::open_lock_file(&dir.join(LOCK_NAME))?;
        lock::lock_exclusive(&lock)?;
        Self::finish(dir, lock, true)
    }

    pub fn try_open(dir: &Path) -> Result<Self, StoreError> {
        require_dir(dir)?;
        refuse_legacy(dir)?;
        prepare_dir(dir)?;
        let lock = lock::open_lock_file(&dir.join(LOCK_NAME))?;
        lock::try_lock_exclusive(&lock)?;
        Self::finish(dir, lock, true)
    }

    pub fn open_wait(dir: &Path, wait_ms: u64) -> Result<Self, StoreError> {
        require_dir(dir)?;
        refuse_legacy(dir)?;
        prepare_dir(dir)?;
        let lock = lock::open_lock_file(&dir.join(LOCK_NAME))?;
        lock::lock_exclusive_wait(&lock, wait_ms)?;
        Self::finish(dir, lock, true)
    }

    pub fn open_shared(dir: &Path) -> Result<Self, StoreError> {
        require_dir(dir)?;
        refuse_legacy(dir)?;
        let lock = lock::open_lock_existing(&dir.join(LOCK_NAME))?;
        lock::lock_shared(&lock)?;
        Self::finish(dir, lock, false)
    }

    pub fn open_shared_wait(dir: &Path, wait_ms: u64) -> Result<Self, StoreError> {
        require_dir(dir)?;
        refuse_legacy(dir)?;
        let lock = lock::open_lock_existing(&dir.join(LOCK_NAME))?;
        lock::lock_shared_wait(&lock, wait_ms)?;
        Self::finish(dir, lock, false)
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

    fn finish(dir: &Path, lock: File, writable: bool) -> Result<Self, StoreError> {
        let path = dir.join(LOG_NAME);
        if writable {
            finish_write(dir, &path, lock)
        } else {
            load_log(dir, &path, lock, false)
        }
    }
}

fn finish_write(dir: &Path, path: &Path, lock: File) -> Result<Store, StoreError> {
    match fs::symlink_metadata(path) {
        Ok(_) => load_log(dir, path, lock, true),
        Err(source) if source.kind() == ErrorKind::NotFound => init_empty(dir, path, lock),
        Err(source) => Err(StoreError::io("open log", source)),
    }
}

fn load_log(dir: &Path, path: &Path, lock: File, writable: bool) -> Result<Store, StoreError> {
    let mut log = open_existing_log(path, writable)?;
    let bytes = read_all(&mut log)?;
    if bytes.is_empty() {
        return Err(StoreError::CorruptHeader);
    }
    load_existing(dir, log, lock, writable, &bytes)
}

impl Drop for Store {
    fn drop(&mut self) {
        lock::unlock(&self.lock);
    }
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

fn init_empty(dir: &Path, path: &Path, lock: File) -> Result<Store, StoreError> {
    persist_header(dir, path)?;
    let log = open_existing_log(path, true)?;
    Ok(Store {
        log,
        lock,
        header: log_header(),
        frames: Vec::new(),
        len: HEADER_LEN as u64,
        halt: None,
        writable: true,
        poisoned: false,
    })
}

fn persist_header(dir: &Path, path: &Path) -> Result<(), StoreError> {
    let tmp = dir.join(LOG_TMP_NAME);
    let _ = fs::remove_file(&tmp);
    write_header_tmp(&tmp)?;
    fs::rename(&tmp, path).map_err(|source| StoreError::io("rename header", source))?;
    sync_dir(dir)
}

fn write_header_tmp(tmp: &Path) -> Result<(), StoreError> {
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(tmp)
        .map_err(|source| StoreError::io("write header", source))?;
    file.write_all(&encode_header(log_header()))
        .map_err(|source| StoreError::io("write header", source))?;
    file.sync_all()
        .map_err(|source| StoreError::io("sync header", source))
}

fn load_existing(
    dir: &Path,
    log: File,
    lock: File,
    writable: bool,
    bytes: &[u8],
) -> Result<Store, StoreError> {
    let header = decode_store_header(bytes)?;
    match scan_frames(&bytes[HEADER_LEN..]) {
        Scan::Clean { frames, valid } => ready(log, lock, header, frames, valid, None, writable),
        Scan::Torn { frames, valid } => {
            recover_torn(dir, log, lock, header, frames, valid, writable)
        }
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
    })
}

fn recover_torn(
    dir: &Path,
    log: File,
    lock: File,
    header: Header,
    frames: Vec<Vec<LogEvent>>,
    valid: usize,
    writable: bool,
) -> Result<Store, StoreError> {
    if !writable {
        return Err(StoreError::Torn);
    }
    let keep = (HEADER_LEN + valid) as u64;
    log.set_len(keep)
        .map_err(|source| StoreError::io("truncate torn", source))?;
    log.sync_all()
        .map_err(|source| StoreError::io("sync torn", source))?;
    sync_dir(dir)?;
    ready(log, lock, header, frames, valid, None, writable)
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
    log.seek(SeekFrom::Start(offset))
        .map_err(|source| StoreError::io("seek append", source))?;
    log.write_all(frame)
        .map_err(|source| StoreError::io("write frame", source))?;
    log.sync_all()
        .map_err(|source| StoreError::io("sync frame", source))?;
    Ok(())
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
