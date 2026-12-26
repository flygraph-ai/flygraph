const CRC32C_POLY: u32 = 0x82F6_3B78;

pub fn crc32c(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF;
    for byte in bytes {
        crc ^= u32::from(*byte);
        crc = crc32c_bits(crc);
    }
    crc ^ 0xFFFF_FFFF
}

fn crc32c_bits(mut crc: u32) -> u32 {
    let mut left = 8;
    while left > 0 {
        crc = crc32c_bit(crc);
        left -= 1;
    }
    crc
}

fn crc32c_bit(crc: u32) -> u32 {
    if crc & 1 == 1 {
        (crc >> 1) ^ CRC32C_POLY
    } else {
        crc >> 1
    }
}
