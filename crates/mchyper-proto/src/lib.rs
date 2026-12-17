//! Wire primitives for MC Hyper's pure-Rust side: the Minecraft `VarInt`
//! codec (unsigned LEB128 over the two's-complement bit pattern) and the
//! small header every batched packet carries. Encode/decode are exact
//! inverses for every `i32`, including the extremes.

pub mod codec;
pub mod era_anchors;
pub mod gameplay_1_21_1;
pub mod interaction_1_21_1;
pub mod json_nbt;
pub mod legacy_1_12_2;
pub mod loopback;
pub mod modded_sync;
pub mod neoforge_1_21_1;
pub mod packets;
pub mod plugin_channel;
pub mod recipe_1_21_1;
pub mod vanilla_1_21_1;
pub mod version_adapter;
pub mod wire_1_20_1;

use mchyper_core::TickId;

/// Header stamped on every batched packet: which tick produced it and
/// which logical channel it belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PacketHeader {
    /// Tick that produced this packet.
    pub tick: TickId,
    /// Logical channel id.
    pub channel: u16,
}

impl PacketHeader {
    /// Creates a header.
    pub const fn new(tick: TickId, channel: u16) -> Self {
        Self { tick, channel }
    }
}

/// Why a `VarInt` decode failed. Decoding fails closed: partial or
/// over-long input is an error, never a best-effort value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtoError {
    /// Input ended before a terminating byte.
    Truncated,
    /// More than five bytes: not a 32-bit VarInt.
    TooLong,
    /// Five bytes that do not fit in 32 bits.
    Overflow,
    /// Bytes that are not valid UTF-8 where a string was expected.
    InvalidUtf8,
    /// A declared length exceeds the configured maximum.
    TooLarge,
    /// A structurally invalid value (negative length, bad boolean, ...).
    InvalidData,
    /// Bytes remain after a packet's last field was decoded.
    TrailingBytes,
    /// A packet arrived in a connection state that does not allow it.
    InvalidState,
    /// The underlying reader/writer failed (other than clean EOF).
    Io,
}

/// Encodes an `i32` as a Minecraft VarInt: 7 payload bits per byte,
/// little-endian groups, continuation bit set on all but the last byte.
pub fn encode_varint(value: i32) -> Vec<u8> {
    let mut rest = value.cast_unsigned();
    let mut out = Vec::with_capacity(5);
    loop {
        let byte = (rest & 0x7F) as u8;
        rest >>= 7;
        if rest == 0 {
            out.push(byte);
            return out;
        }
        out.push(byte | 0x80);
    }
}

/// Encodes into a fixed five-byte buffer, returning the bytes written.
pub fn encode_varint_into(value: i32, out: &mut [u8; 5]) -> usize {
    let encoded = encode_varint(value);
    out[..encoded.len()].copy_from_slice(&encoded);
    encoded.len()
}

/// Decodes one VarInt from the front of `bytes`, returning the value and
/// how many bytes it occupied.
pub fn decode_varint(bytes: &[u8]) -> Result<(i32, usize), ProtoError> {
    let mut result: u32 = 0;
    for i in 0..5 {
        let Some(&byte) = bytes.get(i) else {
            return Err(ProtoError::Truncated);
        };
        if i == 4 && byte & 0x7F > 0x0F {
            return Err(ProtoError::Overflow);
        }
        result |= u32::from(byte & 0x7F) << (7 * i);
        if byte & 0x80 == 0 {
            return Ok((result.cast_signed(), i + 1));
        }
    }
    Err(ProtoError::TooLong)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip(value: i32) {
        let encoded = encode_varint(value);
        assert!(encoded.len() <= 5);
        let (decoded, used) = decode_varint(&encoded).expect("decode");
        assert_eq!(decoded, value);
        assert_eq!(used, encoded.len());
        let mut buf = [0u8; 5];
        let n = encode_varint_into(value, &mut buf);
        assert_eq!(&buf[..n], encoded.as_slice());
    }

    #[test]
    fn varint_roundtrips_edge_cases() {
        for value in [
            0,
            1,
            -1,
            127,
            128,
            255,
            300,
            -2,
            -300,
            65_535,
            1 << 20,
            i32::MIN,
            i32::MAX,
        ] {
            roundtrip(value);
        }
    }

    #[test]
    fn varint_known_encodings() {
        assert_eq!(encode_varint(0), [0x00]);
        assert_eq!(encode_varint(127), [0x7F]);
        assert_eq!(encode_varint(128), [0x80, 0x01]);
        assert_eq!(encode_varint(-1), [0xFF, 0xFF, 0xFF, 0xFF, 0x0F]);
        assert_eq!(encode_varint(i32::MIN), [0x80, 0x80, 0x80, 0x80, 0x08]);
    }

    #[test]
    fn varint_decode_rejects_truncated_and_overlong() {
        assert_eq!(decode_varint(&[]), Err(ProtoError::Truncated));
        assert_eq!(decode_varint(&[0x80]), Err(ProtoError::Truncated));
        assert_eq!(
            decode_varint(&[0x80, 0x80, 0x80, 0x80, 0x80, 0x01]),
            Err(ProtoError::TooLong)
        );
        assert_eq!(
            decode_varint(&[0xFF, 0xFF, 0xFF, 0xFF, 0x7F]),
            Err(ProtoError::Overflow)
        );
    }

    #[test]
    fn varint_decode_reports_consumed_bytes() {
        let mut stream = encode_varint(300);
        stream.extend_from_slice(&encode_varint(-5));
        let (first, used) = decode_varint(&stream).expect("first");
        assert_eq!(first, 300);
        let (second, used2) = decode_varint(&stream[used..]).expect("second");
        assert_eq!(second, -5);
        assert_eq!(used2, stream.len() - used);
    }

    #[test]
    fn packet_header_carries_tick_and_channel() {
        let header = PacketHeader::new(TickId::new(99), 7);
        assert_eq!(header.tick.get(), 99);
        assert_eq!(header.channel, 7);
    }
}
