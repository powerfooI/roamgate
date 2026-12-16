//! POSIX `cksum`: what a remote write compares the file's text with
//! before it replaces it, on any POSIX host (GNU or BSD).

/// `cksum`'s first two words for `bytes`: the CRC and the length.
pub fn cksum(bytes: &[u8]) -> String {
    let mut crc: u32 = 0;
    let mut feed = |byte: u8| {
        crc ^= u32::from(byte) << 24;
        for _ in 0..8 {
            crc = if crc & 0x8000_0000 != 0 {
                (crc << 1) ^ 0x04C1_1DB7
            } else {
                crc << 1
            };
        }
    };
    for byte in bytes {
        feed(*byte);
    }
    let mut length = bytes.len();
    while length != 0 {
        feed((length & 0xff) as u8);
        length >>= 8;
    }
    format!("{} {}", !crc, bytes.len())
}

#[cfg(test)]
mod tests {
    use super::cksum;

    #[test]
    fn matches_the_posix_tool() {
        // `printf '' | cksum`, `printf 'hello\n' | cksum`.
        assert_eq!(cksum(b""), "4294967295 0");
        assert_eq!(cksum(b"hello\n"), "3015617425 6");
    }
}
