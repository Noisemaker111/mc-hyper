//! Bounds-checked wire reader/writer and length-prefixed packet framing.
//!
//! Fixed-width numbers are big-endian (Minecraft wire order); `VarInt` and
//! `VarLong` are little-endian LEB128 groups. Every read checks bounds and
//! returns [`ProtoError`] instead of panicking on truncated or malformed
//! input.

use std::io::{Read, Write as _};

use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;

use crate::{ProtoError, decode_varint, encode_varint};

/// Default per-string byte-length guard (vanilla allows 32767 characters;
/// the byte guard is the same magnitude, configurable per reader).
pub const DEFAULT_MAX_STRING_BYTES: usize = 32_767;

/// Default ceiling for one framed packet (2 MiB, vanilla's bound).
pub const DEFAULT_MAX_PACKET_BYTES: usize = 2 * 1024 * 1024;

/// A Minecraft block position, bit-packed into 64 bits (1.14+ layout):
/// `((x & 0x3FFFFFF) << 38) | ((z & 0x3FFFFFF) << 12) | (y & 0xFFF)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlockPos {
    /// Block x coordinate (-33_554_432..=33_554_431).
    pub x: i32,
    /// Block y coordinate (-2_048..=2_047).
    pub y: i32,
    /// Block z coordinate (-33_554_432..=33_554_431).
    pub z: i32,
}

impl BlockPos {
    /// Creates a position from raw coordinates.
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }

    /// Packs into the exact 64-bit Minecraft wire representation.
    pub const fn pack(self) -> i64 {
        (((self.x & 0x3FF_FFFF) as i64) << 38)
            | (((self.z & 0x3FF_FFFF) as i64) << 12)
            | ((self.y & 0xFFF) as i64)
    }

    /// Unpacks a 64-bit wire value with exact sign extension for negative
    /// x, y, and z.
    pub const fn unpack(value: i64) -> Self {
        let x = ((value >> 38) & 0x3FF_FFFF) as i32;
        let z = ((value >> 12) & 0x3FF_FFFF) as i32;
        let y = (value & 0xFFF) as i32;
        Self {
            x: if x & 0x200_0000 != 0 { x | !0x3FF_FFFF } else { x },
            z: if z & 0x200_0000 != 0 { z | !0x3FF_FFFF } else { z },
            y: if y & 0x800 != 0 { y | !0xFFF } else { y },
        }
    }
}

/// Encodes an `i64` as a Minecraft VarLong.
pub fn encode_varlong(value: i64) -> Vec<u8> {
    let mut rest = value.cast_unsigned();
    let mut out = Vec::with_capacity(10);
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

/// Decodes one VarLong from the front of `bytes`: `(value, bytes used)`.
pub fn decode_varlong(bytes: &[u8]) -> Result<(i64, usize), ProtoError> {
    let mut result: u64 = 0;
    for i in 0..10 {
        let Some(&byte) = bytes.get(i) else {
            return Err(ProtoError::Truncated);
        };
        if i == 9 && byte & 0x7F > 1 {
            return Err(ProtoError::Overflow);
        }
        result |= u64::from(byte & 0x7F) << (7 * i);
        if byte & 0x80 == 0 {
            return Ok((result.cast_signed(), i + 1));
        }
    }
    Err(ProtoError::TooLong)
}

fn len_as_i32(len: usize) -> i32 {
    i32::try_from(len).unwrap_or(i32::MAX)
}

/// Accumulates wire bytes field by field.
#[derive(Debug, Default)]
pub struct WireWriter {
    buf: Vec<u8>,
}

impl WireWriter {
    /// Creates an empty writer.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a writer with spare capacity.
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            buf: Vec::with_capacity(capacity),
        }
    }

    /// Consumes the writer, returning the encoded bytes.
    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }

    /// The bytes written so far.
    pub fn as_slice(&self) -> &[u8] {
        &self.buf
    }

    /// Number of bytes written so far.
    pub fn len(&self) -> usize {
        self.buf.len()
    }

    /// Whether nothing has been written yet.
    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    /// Appends raw bytes verbatim (no length prefix).
    pub fn write_raw(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    /// Writes a boolean as a single 0/1 byte.
    pub fn write_bool(&mut self, value: bool) {
        self.buf.push(u8::from(value));
    }

    /// Writes one unsigned byte.
    pub fn write_u8(&mut self, value: u8) {
        self.buf.push(value);
    }

    /// Writes a big-endian `i16`.
    pub fn write_i16(&mut self, value: i16) {
        self.buf.extend_from_slice(&value.to_be_bytes());
    }

    /// Writes a big-endian `u16`.
    pub fn write_u16(&mut self, value: u16) {
        self.buf.extend_from_slice(&value.to_be_bytes());
    }

    /// Writes a big-endian `i32`.
    pub fn write_i32(&mut self, value: i32) {
        self.buf.extend_from_slice(&value.to_be_bytes());
    }

    /// Writes a big-endian `i64`.
    pub fn write_i64(&mut self, value: i64) {
        self.buf.extend_from_slice(&value.to_be_bytes());
    }

    /// Writes a big-endian `f32`.
    pub fn write_f32(&mut self, value: f32) {
        self.buf.extend_from_slice(&value.to_be_bytes());
    }

    /// Writes a big-endian `f64`.
    pub fn write_f64(&mut self, value: f64) {
        self.buf.extend_from_slice(&value.to_be_bytes());
    }

    /// Writes a VarInt.
    pub fn write_varint(&mut self, value: i32) {
        self.buf.extend_from_slice(&encode_varint(value));
    }

    /// Writes a VarLong.
    pub fn write_varlong(&mut self, value: i64) {
        self.buf.extend_from_slice(&encode_varlong(value));
    }

    /// Writes a string as VarInt byte-length + UTF-8 bytes.
    pub fn write_string(&mut self, value: &str) {
        self.write_varint(len_as_i32(value.len()));
        self.buf.extend_from_slice(value.as_bytes());
    }

    /// Writes a 16-byte UUID verbatim (big-endian byte order).
    pub fn write_uuid(&mut self, value: &[u8; 16]) {
        self.buf.extend_from_slice(value);
    }

    /// Writes a packed block position as a big-endian `i64`.
    pub fn write_block_pos(&mut self, value: BlockPos) {
        self.write_i64(value.pack());
    }

    /// Writes a byte slice as VarInt length + bytes.
    pub fn write_byte_slice(&mut self, value: &[u8]) {
        self.write_varint(len_as_i32(value.len()));
        self.buf.extend_from_slice(value);
    }
}

/// Cursor over an encoded packet payload. Every read bounds-checks and
/// returns [`ProtoError`]; nothing panics on malformed input.
#[derive(Debug, Clone)]
pub struct WireReader<'a> {
    bytes: &'a [u8],
    pos: usize,
    max_string_bytes: usize,
}

impl<'a> WireReader<'a> {
    /// Creates a reader with the default string-length guard.
    pub fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            pos: 0,
            max_string_bytes: DEFAULT_MAX_STRING_BYTES,
        }
    }

    /// Creates a reader with a custom string-length guard (bytes).
    pub fn with_max_string_bytes(bytes: &'a [u8], max_string_bytes: usize) -> Self {
        Self {
            bytes,
            pos: 0,
            max_string_bytes,
        }
    }

    /// Bytes not yet consumed.
    pub fn remaining(&self) -> usize {
        self.bytes.len() - self.pos
    }

    /// Whether every byte has been consumed.
    pub fn is_empty(&self) -> bool {
        self.pos == self.bytes.len()
    }

    /// Bytes consumed so far.
    pub fn position(&self) -> usize {
        self.pos
    }

    /// Fails unless the whole input was consumed (strict packet decode).
    pub fn ensure_done(&self) -> Result<(), ProtoError> {
        if self.is_empty() {
            Ok(())
        } else {
            Err(ProtoError::TrailingBytes)
        }
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], ProtoError> {
        if self.remaining() < n {
            return Err(ProtoError::Truncated);
        }
        let out = &self.bytes[self.pos..self.pos + n];
        self.pos += n;
        Ok(out)
    }

    /// Reads a raw byte slice of exactly `n` bytes.
    pub fn read_bytes(&mut self, n: usize) -> Result<&'a [u8], ProtoError> {
        self.take(n)
    }

    /// Reads a boolean byte; values other than 0/1 are rejected.
    pub fn read_bool(&mut self) -> Result<bool, ProtoError> {
        match self.read_u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(ProtoError::InvalidData),
        }
    }

    /// Reads one unsigned byte.
    pub fn read_u8(&mut self) -> Result<u8, ProtoError> {
        Ok(self.take(1)?[0])
    }

    /// Reads a big-endian `i16`.
    pub fn read_i16(&mut self) -> Result<i16, ProtoError> {
        let b = self.take(2)?;
        Ok(i16::from_be_bytes([b[0], b[1]]))
    }

    /// Reads a big-endian `u16`.
    pub fn read_u16(&mut self) -> Result<u16, ProtoError> {
        let b = self.take(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }

    /// Reads a big-endian `i32`.
    pub fn read_i32(&mut self) -> Result<i32, ProtoError> {
        let b = self.take(4)?;
        Ok(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// Reads a big-endian `i64`.
    pub fn read_i64(&mut self) -> Result<i64, ProtoError> {
        let b = self.take(8)?;
        Ok(i64::from_be_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    /// Reads a big-endian `f32`.
    pub fn read_f32(&mut self) -> Result<f32, ProtoError> {
        let b = self.take(4)?;
        Ok(f32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// Reads a big-endian `f64`.
    pub fn read_f64(&mut self) -> Result<f64, ProtoError> {
        let b = self.take(8)?;
        Ok(f64::from_be_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    /// Reads a VarInt.
    pub fn read_varint(&mut self) -> Result<i32, ProtoError> {
        let (value, used) = decode_varint(&self.bytes[self.pos..])?;
        self.pos += used;
        Ok(value)
    }

    /// Reads a VarLong.
    pub fn read_varlong(&mut self) -> Result<i64, ProtoError> {
        let (value, used) = decode_varlong(&self.bytes[self.pos..])?;
        self.pos += used;
        Ok(value)
    }

    /// Reads a string using this reader's configured byte-length guard.
    pub fn read_string(&mut self) -> Result<String, ProtoError> {
        self.read_string_with_max(self.max_string_bytes)
    }

    /// Reads a string, rejecting byte lengths over `max_len`, negative
    /// lengths, truncation, and invalid UTF-8.
    pub fn read_string_with_max(&mut self, max_len: usize) -> Result<String, ProtoError> {
        let len = self.read_varint()?;
        if len < 0 {
            return Err(ProtoError::InvalidData);
        }
        let len = len.cast_unsigned() as usize;
        if len > max_len {
            return Err(ProtoError::TooLarge);
        }
        let raw = self.take(len)?;
        std::str::from_utf8(raw)
            .map(str::to_owned)
            .map_err(|_| ProtoError::InvalidUtf8)
    }

    /// Reads a 16-byte UUID.
    pub fn read_uuid(&mut self) -> Result<[u8; 16], ProtoError> {
        let b = self.take(16)?;
        Ok(b.try_into().expect("take(16) yields 16 bytes"))
    }

    /// Reads a packed block position.
    pub fn read_block_pos(&mut self) -> Result<BlockPos, ProtoError> {
        Ok(BlockPos::unpack(self.read_i64()?))
    }

    /// Reads a byte slice (VarInt length + bytes); the length must fit in
    /// the remaining input.
    pub fn read_byte_slice(&mut self) -> Result<Vec<u8>, ProtoError> {
        let len = self.read_varint()?;
        if len < 0 {
            return Err(ProtoError::InvalidData);
        }
        Ok(self.take(len.cast_unsigned() as usize)?.to_vec())
    }
}

/// One decoded frame: a packet id plus its raw payload (id stripped).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawFrame {
    /// The packet id inside the frame.
    pub packet_id: i32,
    /// Payload bytes after the packet id.
    pub payload: Vec<u8>,
}

/// Encodes one length-prefixed frame:
/// `VarInt(len(id + payload)) || VarInt(packet_id) || payload`.
pub fn encode_frame(packet_id: i32, payload: &[u8]) -> Vec<u8> {
    let mut body = encode_varint(packet_id);
    body.extend_from_slice(payload);
    let mut out = encode_varint(len_as_i32(body.len()));
    out.extend_from_slice(&body);
    out
}

fn read_exact_or_truncated<R: std::io::Read>(
    reader: &mut R,
    buf: &mut [u8],
) -> Result<(), ProtoError> {
    reader.read_exact(buf).map_err(|e| {
        if e.kind() == std::io::ErrorKind::UnexpectedEof {
            ProtoError::Truncated
        } else {
            ProtoError::Io
        }
    })
}

/// Reads one length-prefixed frame from `reader`.
///
/// The length VarInt is read byte-exactly (never over-reading into the next
/// frame), then the payload is pulled through a 4096-byte stack buffer in
/// chunks — never tiny socket reads. Frame lengths over
/// `max_packet_bytes`, negative lengths, and truncation are errors, never
/// panics. A clean EOF before any byte is [`ProtoError::Truncated`].
pub fn read_frame_from<R: Read>(
    reader: &mut R,
    max_packet_bytes: usize,
) -> Result<RawFrame, ProtoError> {
    let mut len_bytes = [0u8; 5];
    let mut len_used = 0usize;
    let frame_len: i32 = loop {
        let mut byte = [0u8; 1];
        read_exact_or_truncated(reader, &mut byte)?;
        len_bytes[len_used] = byte[0];
        len_used += 1;
        if byte[0] & 0x80 == 0 {
            break decode_varint(&len_bytes[..len_used])?.0;
        }
        if len_used == 5 {
            return Err(ProtoError::TooLong);
        }
    };
    if frame_len < 0 {
        return Err(ProtoError::InvalidData);
    }
    let frame_len = frame_len.cast_unsigned() as usize;
    if frame_len > max_packet_bytes {
        return Err(ProtoError::TooLarge);
    }
    let mut body = Vec::with_capacity(frame_len);
    let mut chunk = [0u8; 4096];
    let mut left = frame_len;
    while left > 0 {
        let want = left.min(chunk.len());
        read_exact_or_truncated(reader, &mut chunk[..want])?;
        body.extend_from_slice(&chunk[..want]);
        left -= want;
    }
    let (packet_id, id_used) = decode_varint(&body)?;
    Ok(RawFrame {
        packet_id,
        payload: body[id_used..].to_vec(),
    })
}

fn varint_len(value: i32) -> usize {
    encode_varint(value).len()
}

/// Encodes one threshold-compressed frame (Minecraft compression framing).
///
/// `inner = VarInt(packet_id) || payload`. Below `threshold` the frame is
/// stored verbatim with a zero `data_length`; at or above it, `inner` is
/// zlib-compressed. `threshold < 0` disables compression entirely and
/// falls back to plain [`encode_frame`].
pub fn encode_compressed_frame(
    packet_id: i32,
    payload: &[u8],
    threshold: i32,
) -> Result<Vec<u8>, ProtoError> {
    if threshold < 0 {
        return Ok(encode_frame(packet_id, payload));
    }
    let mut inner = encode_varint(packet_id);
    inner.extend_from_slice(payload);
    let threshold_usize = threshold.cast_unsigned() as usize;
    if inner.len() < threshold_usize {
        // VarInt(1 + inner.len()) || VarInt(0) || inner ; the 1 is the
        // VarInt length of the zero data_length field itself.
        let mut out = encode_varint(len_as_i32(inner.len() + 1));
        out.extend_from_slice(&encode_varint(0));
        out.extend_from_slice(&inner);
        return Ok(out);
    }
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&inner).map_err(|_| ProtoError::Io)?;
    let compressed = encoder.finish().map_err(|_| ProtoError::Io)?;
    let body_len = varint_len(len_as_i32(inner.len())) + compressed.len();
    let mut out = encode_varint(len_as_i32(body_len));
    out.extend_from_slice(&encode_varint(len_as_i32(inner.len())));
    out.extend_from_slice(&compressed);
    Ok(out)
}

/// Reads one threshold-compressed frame; exact inverse of
/// [`encode_compressed_frame`]. `threshold < 0` reads a plain frame via
/// [`read_frame_from`]. Fails closed on negative or over-limit
/// `data_length`, corrupt zlib, or a decompressed size that does not
/// match the declared `data_length`.
pub fn read_compressed_frame_from<R: Read>(
    reader: &mut R,
    threshold: i32,
    max_packet_bytes: usize,
) -> Result<RawFrame, ProtoError> {
    if threshold < 0 {
        return read_frame_from(reader, max_packet_bytes);
    }
    let mut len_bytes = [0u8; 5];
    let mut len_used = 0usize;
    let frame_len: i32 = loop {
        let mut byte = [0u8; 1];
        read_exact_or_truncated(reader, &mut byte)?;
        len_bytes[len_used] = byte[0];
        len_used += 1;
        if byte[0] & 0x80 == 0 {
            break decode_varint(&len_bytes[..len_used])?.0;
        }
        if len_used == 5 {
            return Err(ProtoError::TooLong);
        }
    };
    if frame_len < 0 {
        return Err(ProtoError::InvalidData);
    }
    let frame_len = frame_len.cast_unsigned() as usize;
    if frame_len > max_packet_bytes {
        return Err(ProtoError::TooLarge);
    }
    let mut body = Vec::with_capacity(frame_len);
    let mut chunk = [0u8; 4096];
    let mut left = frame_len;
    while left > 0 {
        let want = left.min(chunk.len());
        read_exact_or_truncated(reader, &mut chunk[..want])?;
        body.extend_from_slice(&chunk[..want]);
        left -= want;
    }
    let (data_length, used) = decode_varint(&body)?;
    if data_length < 0 {
        return Err(ProtoError::InvalidData);
    }
    let data_length = data_length.cast_unsigned() as usize;
    if data_length > max_packet_bytes {
        return Err(ProtoError::TooLarge);
    }
    let rest = &body[used..];
    let inner = if data_length == 0 {
        rest.to_vec()
    } else {
        let cap = (data_length as u64).saturating_add(1);
        let mut decoder = ZlibDecoder::new(rest).take(cap);
        let mut out = Vec::with_capacity(data_length.min(8192));
        decoder
            .read_to_end(&mut out)
            .map_err(|_| ProtoError::InvalidData)?;
        if out.len() != data_length {
            return Err(ProtoError::InvalidData);
        }
        out
    };
    let (packet_id, id_used) = decode_varint(&inner)?;
    Ok(RawFrame {
        packet_id,
        payload: inner[id_used..].to_vec(),
    })
}
