pub(crate) fn encode_u32(n: u32) -> [u8; 4] {
    n.to_le_bytes()
}

pub(crate) fn encode_u64(n: u64) -> [u8; 8] {
    n.to_le_bytes()
}

pub(crate) fn encode_i64(n: i64) -> [u8; 8] {
    n.to_le_bytes()
}

pub(crate) fn split_at(bytes: &[u8], n: usize) -> Option<(&[u8], &[u8])> {
    bytes.split_at_checked(n)
}

pub(crate) fn read_u32(bytes: &[u8]) -> Option<(u32, &[u8])> {
    let (head, rest) = split_at(bytes, 4)?;
    let array = <[u8; 4]>::try_from(head).ok()?;
    Some((u32::from_le_bytes(array), rest))
}

pub(crate) fn read_u64(bytes: &[u8]) -> Option<(u64, &[u8])> {
    let (head, rest) = split_at(bytes, 8)?;
    let array = <[u8; 8]>::try_from(head).ok()?;
    Some((u64::from_le_bytes(array), rest))
}

pub(crate) fn read_i64(bytes: &[u8]) -> Option<(i64, &[u8])> {
    let (head, rest) = split_at(bytes, 8)?;
    let array = <[u8; 8]>::try_from(head).ok()?;
    Some((i64::from_le_bytes(array), rest))
}

pub(crate) fn u32_len(len: usize) -> Option<u32> {
    u32::try_from(len).ok()
}
