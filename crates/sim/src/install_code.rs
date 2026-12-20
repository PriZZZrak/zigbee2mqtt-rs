//! Install codes: the key a device joins with, from the code printed on it.

use aes::Aes128;
use aes::cipher::{BlockEncrypt, KeyInit};
use zigbee_primitives::Key;

/// The key of an install code with its CRC (18 bytes for a 128-bit code); `None` when the CRC
/// is wrong.
pub(crate) fn key(code: &[u8]) -> Option<Key> {
    let (body, crc) = code.split_last_chunk::<2>()?;
    (crc_x25(body) == u16::from_le_bytes(*crc)).then(|| Key(mmo_hash(code)))
}

/// CRC-16/X-25.
fn crc_x25(data: &[u8]) -> u16 {
    let step = |crc: u16| {
        if crc & 1 != 0 {
            (crc >> 1) ^ 0x8408
        } else {
            crc >> 1
        }
    };
    let byte = |crc: u16, b: &u8| (0..8).fold(crc ^ u16::from(*b), |crc, _| step(crc));
    !data.iter().fold(0xFFFF, byte)
}

/// The Matyas-Meyer-Oseas hash with AES-128 (Zigbee specification, B.6), for messages below
/// 2^16 bits.
fn mmo_hash(message: &[u8]) -> [u8; 16] {
    let mut padded = message.to_vec();
    padded.push(0x80);
    while padded.len() % 16 != 14 {
        padded.push(0);
    }
    let bits = u16::try_from(message.len() * 8).unwrap_or(u16::MAX);
    padded.extend_from_slice(&bits.to_be_bytes());
    let (blocks, _) = padded.as_chunks::<16>();
    blocks.iter().fold([0; 16], |hash, block| {
        let mut out = (*block).into();
        Aes128::new(&hash.into()).encrypt_block(&mut out);
        std::array::from_fn(|i| out[i] ^ block[i])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The example of the Zigbee Base Device Behavior specification (10.1.1).
    #[test]
    fn the_specifications_example() {
        let code = [
            0x83, 0xFE, 0xD3, 0x40, 0x7A, 0x93, 0x97, 0x23, 0xA5, 0xC6, 0x39, 0xB2, 0x69, 0x16,
            0xD5, 0x05, 0xC3, 0xB5,
        ];
        let expected = [
            0x66, 0xB6, 0x90, 0x09, 0x81, 0xE1, 0xEE, 0x3C, 0xA4, 0x20, 0x6B, 0x6B, 0x86, 0x1C,
            0x02, 0xBB,
        ];
        assert_eq!(key(&code), Some(Key(expected)));
        let mut wrong = code;
        wrong[0] ^= 1;
        assert_eq!(key(&wrong), None);
    }
}
