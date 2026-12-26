use crate::crc::crc32c;
use crate::ids::{FORMAT_VERSION, HEADER_LEN, MAGIC};
use crate::wire::{encode_u32, encode_u64, read_u32, read_u64};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub first_seq: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeaderError {
    CorruptHeader,
    BadVersion,
}

impl HeaderError {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CorruptHeader => "corruptHeader",
            Self::BadVersion => "badVersion",
        }
    }
}

impl std::fmt::Display for HeaderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::error::Error for HeaderError {}

pub fn log_header() -> Header {
    Header { first_seq: 1 }
}

pub fn encode_header(header: Header) -> [u8; HEADER_LEN] {
    encode_header_version(FORMAT_VERSION, header)
}

pub fn encode_header_version(version: u32, header: Header) -> [u8; HEADER_LEN] {
    let mut out = [0u8; HEADER_LEN];
    write_prefix(&mut out, version, header.first_seq);
    let crc = crc32c(&out[..28]);
    out[28..32].copy_from_slice(&encode_u32(crc));
    out
}

fn write_prefix(out: &mut [u8; HEADER_LEN], version: u32, first_seq: u64) {
    out[..8].copy_from_slice(&MAGIC);
    out[8..12].copy_from_slice(&encode_u32(version));
    out[12..16].copy_from_slice(&encode_u32(0));
    out[16..24].copy_from_slice(&encode_u64(first_seq));
    out[24..28].copy_from_slice(&encode_u32(0));
}

pub fn decode_header(bytes: &[u8]) -> Result<(Header, &[u8]), HeaderError> {
    if bytes.len() < HEADER_LEN {
        return Err(HeaderError::CorruptHeader);
    }
    if bytes[..8] != MAGIC {
        return Err(HeaderError::CorruptHeader);
    }
    let version = match read_u32(&bytes[8..]) {
        Some((value, _)) => value,
        None => return Err(HeaderError::CorruptHeader),
    };
    if version != FORMAT_VERSION {
        return Err(HeaderError::BadVersion);
    }
    finish_header(bytes)
}

fn finish_header(bytes: &[u8]) -> Result<(Header, &[u8]), HeaderError> {
    let first_seq = match read_u64(&bytes[16..]) {
        Some((seq, _)) => seq,
        None => return Err(HeaderError::CorruptHeader),
    };
    let header = Header { first_seq };
    if first_seq == 0 || bytes[..HEADER_LEN] != encode_header(header) {
        return Err(HeaderError::CorruptHeader);
    }
    Ok((header, &bytes[HEADER_LEN..]))
}
