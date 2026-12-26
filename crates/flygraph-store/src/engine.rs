use crate::error::StoreError;
use crate::lock;
use crate::{LOCK_NAME, LOG_NAME};
use flygraph_spec::{
    FrameRead, HEADER_LEN, Header, HeaderError, LogEvent, decode_header, encode_frame,
    encode_header, log_header, read_frame,
};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub struct Store {
    log: File,
    lock: File,
    header: Header,
    frames: Vec<Vec<LogEvent>>,
    len: u64,
    writable: bool,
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
        offset: usize,
        damage: flygraph_spec::Damage,
    },
}

impl Store {
    pub fn open(dir: &Path) -> Result<Self, StoreError> {
        fs::create_dir_all(dir).map_err(|source| StoreError::io("create dir", source))?;
        let lock = lock::open_lock_file(&dir.join(LOCK_NAME))?;
        lock::lock_exclusive(&lock)?;
        Self::finish(dir, lock, true)
    }

    pub fn try_open(dir: &Path) -> Result<Self, StoreError> {
        fs::create_dir_all(dir).map_err(|source| StoreError::io("create dir", source))?;
        let lock = lock::open_lock_file(&dir.join(LOCK_NAME))?;
        lock::try_lock_exclusive(&lock)?;
        Self::finish(dir, lock, true)
    }

    pub fn open_shared(dir: &Path) -> Result<Self, StoreError> {
        let lock = lock::open_lock_existing(&dir.join(LOCK_NAME))?;
        lock::lock_shared(&lock)?;
        Self::finish(dir, lock, false)
    }

    pub fn append(&mut self, events: &[LogEvent]) -> Result<(), StoreError> {
        if !self.writable {
            return Err(StoreError::ReadOnly);
        }
        let frame = encode_frame(events).map_err(StoreError::Frame)?;
        check_sequence(events, self.last_seq())?;
        write_frame(&mut self.log, self.len, &frame)?;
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

    pub fn len(&self) -> u64 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    fn finish(dir: &Path, lock: File, writable: bool) -> Result<Self, StoreError> {
        let path = dir.join(LOG_NAME);
        let mut log = open_log(&path, writable)?;
        let bytes = read_all(&mut log)?;
        if bytes.is_empty() {
            return init_empty(dir, log, lock, writable);
        }
        load_existing(dir, log, lock, writable, &bytes)
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        lock::unlock(&self.lock);
    }
}

fn open_log(path: &Path, writable: bool) -> Result<File, StoreError> {
    if writable {
        OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(|source| StoreError::io("open log", source))
    } else {
        OpenOptions::new()
            .read(true)
            .open(path)
            .map_err(|source| StoreError::io("open log", source))
    }
}

fn read_all(file: &mut File) -> Result<Vec<u8>, StoreError> {
    file.seek(SeekFrom::Start(0))
        .map_err(|source| StoreError::io("seek log", source))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|source| StoreError::io("read log", source))?;
    Ok(bytes)
}

fn init_empty(dir: &Path, mut log: File, lock: File, writable: bool) -> Result<Store, StoreError> {
    if !writable {
        return Err(StoreError::Header(HeaderError::CorruptHeader));
    }
    let header = log_header();
    let bytes = encode_header(header);
    log.write_all(&bytes)
        .map_err(|source| StoreError::io("write header", source))?;
    log.sync_all()
        .map_err(|source| StoreError::io("sync header", source))?;
    sync_dir(dir)?;
    Ok(Store {
        log,
        lock,
        header,
        frames: Vec::new(),
        len: HEADER_LEN as u64,
        writable,
    })
}

fn load_existing(
    dir: &Path,
    log: File,
    lock: File,
    writable: bool,
    bytes: &[u8],
) -> Result<Store, StoreError> {
    let (header, rest) = decode_header(bytes).map_err(StoreError::Header)?;
    if header != log_header() {
        return Err(StoreError::Header(HeaderError::CorruptHeader));
    }
    match scan_frames(rest) {
        Scan::Clean { frames, valid } => ready(log, lock, header, frames, valid, writable),
        Scan::Torn { frames, valid } => {
            recover_torn(dir, log, lock, header, frames, valid, writable)
        }
        Scan::Corrupt { offset, damage } => Err(StoreError::Corrupt {
            offset: (HEADER_LEN + offset) as u64,
            damage,
        }),
    }
}

fn ready(
    log: File,
    lock: File,
    header: Header,
    frames: Vec<Vec<LogEvent>>,
    valid: usize,
    writable: bool,
) -> Result<Store, StoreError> {
    Ok(Store {
        log,
        lock,
        header,
        frames,
        len: (HEADER_LEN + valid) as u64,
        writable,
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
    ready(log, lock, header, frames, valid, writable)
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
                return Scan::Corrupt { offset, damage };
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

fn sync_dir(dir: &Path) -> Result<(), StoreError> {
    match File::open(dir) {
        Ok(file) => file
            .sync_all()
            .map_err(|source| StoreError::io("sync dir", source)),
        Err(_) => Ok(()),
    }
}

pub fn log_path(dir: &Path) -> PathBuf {
    dir.join(LOG_NAME)
}

pub fn lock_path(dir: &Path) -> PathBuf {
    dir.join(LOCK_NAME)
}
