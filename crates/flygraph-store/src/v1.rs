use crate::engine::require_log_path;
use crate::error::StoreError;
use flygraph_spec::{
    FrameRead, HEADER_LEN, Header, LogEvent, MAGIC, encode_header_version, read_frame,
};
use std::fs;
use std::path::Path;

const V1_FORMAT_VERSION: u32 = 1;

pub fn read_v1_events(dir: &Path) -> Result<Vec<LogEvent>, StoreError> {
    let bytes = read_v1_bytes(dir)?;
    let rest = decode_v1_header(&bytes)?;
    scan_v1_frames(rest)
}

fn read_v1_bytes(dir: &Path) -> Result<Vec<u8>, StoreError> {
    let path = require_log_path(dir)?;
    fs::read(&path).map_err(|source| StoreError::io("open log", source))
}

fn decode_v1_header(bytes: &[u8]) -> Result<&[u8], StoreError> {
    if bytes.len() < HEADER_LEN {
        return Err(StoreError::CorruptHeader);
    }
    if bytes[..8] != MAGIC {
        return Err(StoreError::CorruptHeader);
    }
    let version = read_header_u32(&bytes[8..12])?;
    if version != V1_FORMAT_VERSION {
        return Err(StoreError::BadVersion);
    }
    let first_seq = read_header_u64(&bytes[16..24])?;
    if first_seq == 0 {
        return Err(StoreError::CorruptHeader);
    }
    let header = Header { first_seq };
    if bytes[..HEADER_LEN] != encode_header_version(V1_FORMAT_VERSION, header) {
        return Err(StoreError::CorruptHeader);
    }
    if first_seq != 1 {
        return Err(StoreError::CorruptHeader);
    }
    Ok(&bytes[HEADER_LEN..])
}

fn read_header_u32(bytes: &[u8]) -> Result<u32, StoreError> {
    let array = <[u8; 4]>::try_from(bytes).map_err(|_| StoreError::CorruptHeader)?;
    Ok(u32::from_le_bytes(array))
}

fn read_header_u64(bytes: &[u8]) -> Result<u64, StoreError> {
    let array = <[u8; 8]>::try_from(bytes).map_err(|_| StoreError::CorruptHeader)?;
    Ok(u64::from_le_bytes(array))
}

fn scan_v1_frames(bytes: &[u8]) -> Result<Vec<LogEvent>, StoreError> {
    let mut events = Vec::new();
    let mut rest = bytes;
    let mut offset = 0usize;
    loop {
        match read_frame(rest) {
            FrameRead::Eof => return Ok(events),
            FrameRead::Torn => return Err(StoreError::Torn),
            FrameRead::Corrupt(damage) => {
                return Err(StoreError::Corrupt {
                    offset: (HEADER_LEN + offset) as u64,
                    damage,
                });
            }
            FrameRead::Got {
                events: frame,
                rest: next,
            } => {
                offset += rest.len() - next.len();
                push_frame_events(&mut events, frame)?;
                rest = next;
            }
        }
    }
}

fn push_frame_events(events: &mut Vec<LogEvent>, frame: Vec<LogEvent>) -> Result<(), StoreError> {
    for event in frame {
        let expected = next_expected(events)?;
        if event.seq != expected {
            return Err(StoreError::Sequence {
                expected,
                actual: event.seq,
            });
        }
        events.push(event);
    }
    Ok(())
}

fn next_expected(events: &[LogEvent]) -> Result<u64, StoreError> {
    match events.last() {
        Some(event) => event.seq.checked_add(1).ok_or(StoreError::SeqExhausted),
        None => Ok(1),
    }
}
