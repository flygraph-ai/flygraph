use crate::crc::crc32c;
use crate::ids::MAX_FRAME_LEN;
use crate::wire::{
    encode_i64, encode_u32, encode_u64, read_i64, read_u32, read_u64, split_at, u32_len,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogEvent {
    pub seq: u64,
    pub timestamp: i64,
    pub payload: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Damage {
    BadLengthChecksum,
    BadLength,
    BadChecksum,
    BadBody,
}

impl Damage {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BadLengthChecksum => "badLengthChecksum",
            Self::BadLength => "badLength",
            Self::BadChecksum => "badChecksum",
            Self::BadBody => "badBody",
        }
    }
}

impl std::fmt::Display for Damage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::error::Error for Damage {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameError {
    Empty,
    TooLarge,
    PayloadTooLarge,
}

impl FrameError {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::TooLarge => "tooLarge",
            Self::PayloadTooLarge => "payloadTooLarge",
        }
    }
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::error::Error for FrameError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FrameRead<'a> {
    Eof,
    Torn,
    Corrupt(Damage),
    Got {
        events: Vec<LogEvent>,
        rest: &'a [u8],
    },
}

pub fn encode_event(event: &LogEvent) -> Result<Vec<u8>, FrameError> {
    let plen = u32_len(event.payload.len()).ok_or(FrameError::PayloadTooLarge)?;
    let mut out = Vec::with_capacity(20 + event.payload.len());
    out.extend_from_slice(&encode_u64(event.seq));
    out.extend_from_slice(&encode_i64(event.timestamp));
    out.extend_from_slice(&encode_u32(plen));
    out.extend_from_slice(&event.payload);
    Ok(out)
}

pub fn frame_body(events: &[LogEvent]) -> Result<Vec<u8>, FrameError> {
    if events.is_empty() {
        return Err(FrameError::Empty);
    }
    let count = u32_len(events.len()).ok_or(FrameError::TooLarge)?;
    let mut body = Vec::new();
    body.extend_from_slice(&encode_u32(count));
    for event in events {
        body.extend(encode_event(event)?);
    }
    if body.len() > MAX_FRAME_LEN {
        Err(FrameError::TooLarge)
    } else {
        Ok(body)
    }
}

pub fn encode_frame(events: &[LogEvent]) -> Result<Vec<u8>, FrameError> {
    let body = frame_body(events)?;
    let len = u32_len(body.len()).ok_or(FrameError::TooLarge)?;
    let len_bytes = encode_u32(len);
    let mut out = Vec::with_capacity(8 + body.len() + 4);
    out.extend_from_slice(&len_bytes);
    out.extend_from_slice(&encode_u32(crc32c(&len_bytes)));
    out.extend_from_slice(&body);
    out.extend_from_slice(&encode_u32(crc32c(&body)));
    Ok(out)
}

pub fn read_frame(bytes: &[u8]) -> FrameRead<'_> {
    if bytes.is_empty() {
        return FrameRead::Eof;
    }
    let Some((len, after_len)) = read_u32(bytes) else {
        return FrameRead::Torn;
    };
    let Some((len_crc, after_crc)) = read_u32(after_len) else {
        return FrameRead::Torn;
    };
    if len_crc != crc32c(&encode_u32(len)) {
        return FrameRead::Corrupt(Damage::BadLengthChecksum);
    }
    read_checked_frame(len, after_crc)
}

fn read_checked_frame(len: u32, rest: &[u8]) -> FrameRead<'_> {
    let len_n = len as usize;
    if !(4..=MAX_FRAME_LEN).contains(&len_n) {
        return FrameRead::Corrupt(Damage::BadLength);
    }
    let Some((body, after_body)) = split_at(rest, len_n) else {
        return FrameRead::Torn;
    };
    let Some((body_crc, leftover)) = read_u32(after_body) else {
        return FrameRead::Torn;
    };
    if body_crc != crc32c(body) {
        return FrameRead::Corrupt(Damage::BadChecksum);
    }
    match decode_frame_body(body) {
        Some(events) => FrameRead::Got {
            events,
            rest: leftover,
        },
        None => FrameRead::Corrupt(Damage::BadBody),
    }
}

fn decode_frame_body(body: &[u8]) -> Option<Vec<LogEvent>> {
    let (count, rest) = read_u32(body)?;
    if count == 0 {
        return None;
    }
    let (events, leftover) = decode_events(count, rest)?;
    if leftover.is_empty() {
        Some(events)
    } else {
        None
    }
}

fn decode_events(count: u32, mut bytes: &[u8]) -> Option<(Vec<LogEvent>, &[u8])> {
    let mut events = Vec::new();
    let mut left = count;
    while left > 0 {
        let (event, rest) = decode_event(bytes)?;
        events.push(event);
        bytes = rest;
        left -= 1;
    }
    Some((events, bytes))
}

fn decode_event(bytes: &[u8]) -> Option<(LogEvent, &[u8])> {
    let (seq, after_seq) = read_u64(bytes)?;
    let (timestamp, after_ts) = read_i64(after_seq)?;
    let (plen, after_len) = read_u32(after_ts)?;
    let (payload, rest) = split_at(after_len, plen as usize)?;
    Some((
        LogEvent {
            seq,
            timestamp,
            payload: payload.to_vec(),
        },
        rest,
    ))
}
