//! Pure-Rust Java-edition binary NBT codec (all 13 tag types).
//!
//! Strings use Java modified UTF-8 (MUTF-8) on the wire, matching
//! `DataInput.readUTF`: NUL is `0xC0 0x80` and supplementary characters are
//! written as surrogate pairs. The decoder additionally accepts plain
//! 4-byte UTF-8 so externally produced payloads still parse. Float and
//! double tags round-trip bit-exactly (including NaN payloads) because
//! they are stored and compared via their raw bits.

use std::fmt;

/// Maximum nesting depth accepted by the decoder.
pub const MAX_DEPTH: usize = 512;

/// Why NBT decoding failed. Decoding never panics on adversarial input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NbtError {
    /// Input ended before a complete tag could be read.
    Truncated,
    /// A tag id outside `0..=12` (or an invalid list element type).
    InvalidTag(u8),
    /// The root tag was not a compound.
    RootNotCompound(u8),
    /// A string payload was not valid (modified) UTF-8.
    InvalidUtf8,
    /// Nesting exceeded [`MAX_DEPTH`].
    DepthLimit,
    /// A negative or impossible length/count field.
    InvalidLength(i32),
    /// Extra bytes followed the root compound.
    TrailingBytes(usize),
}

impl fmt::Display for NbtError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => write!(f, "truncated NBT input"),
            Self::InvalidTag(id) => write!(f, "invalid NBT tag id {id}"),
            Self::RootNotCompound(id) => write!(f, "NBT root tag {id} is not a compound"),
            Self::InvalidUtf8 => write!(f, "invalid modified UTF-8 string in NBT"),
            Self::DepthLimit => write!(f, "NBT nesting exceeds maximum depth {MAX_DEPTH}"),
            Self::InvalidLength(len) => write!(f, "invalid NBT length {len}"),
            Self::TrailingBytes(n) => write!(f, "{n} trailing byte(s) after NBT root"),
        }
    }
}

impl std::error::Error for NbtError {}

/// An ordered compound: entries keep their on-disk order so a
/// decode/encode round-trip is byte-stable for well-formed input.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NbtCompound {
    entries: Vec<(String, NbtTag)>,
}

impl NbtCompound {
    /// An empty compound.
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// Builds a compound from ordered entries.
    pub fn from_entries(entries: Vec<(String, NbtTag)>) -> Self {
        Self { entries }
    }

    /// The ordered entries.
    pub fn entries(&self) -> &[(String, NbtTag)] {
        &self.entries
    }

    /// Mutable access to the ordered entries.
    pub fn entries_mut(&mut self) -> &mut Vec<(String, NbtTag)> {
        &mut self.entries
    }

    /// Number of entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the compound has no entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The first value stored under `name`, if any.
    pub fn get(&self, name: &str) -> Option<&NbtTag> {
        self.entries
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value)
    }

    /// Mutable access to the first value stored under `name`.
    pub fn get_mut(&mut self, name: &str) -> Option<&mut NbtTag> {
        self.entries
            .iter_mut()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value)
    }

    /// Inserts `value` under `name`, replacing an existing entry in place
    /// (preserving its position) or appending a new one. Returns the old
    /// value when one was replaced.
    pub fn insert(&mut self, name: &str, value: NbtTag) -> Option<NbtTag> {
        if let Some((_, slot)) = self.entries.iter_mut().find(|(key, _)| key == name) {
            return Some(std::mem::replace(slot, value));
        }
        self.entries.push((name.to_string(), value));
        None
    }
}

/// A list tag. `element_type` is preserved exactly, including for empty
/// lists (where it is the only record of the element type).
#[derive(Debug, Clone, PartialEq)]
pub struct NbtList {
    /// Tag id of every element (`0` only when the list is empty).
    pub element_type: u8,
    /// The elements, in order.
    pub items: Vec<NbtTag>,
}

impl NbtList {
    /// A list with the given element type and items.
    pub fn new(element_type: u8, items: Vec<NbtTag>) -> Self {
        Self {
            element_type,
            items,
        }
    }

    /// An empty list carrying `element_type`.
    pub fn empty(element_type: u8) -> Self {
        Self {
            element_type,
            items: Vec::new(),
        }
    }
}

/// One NBT payload. Tag ids follow the Java-edition specification.
/// Equality compares float/double payloads by bit pattern, so a NaN
/// equals itself when its payload bits match.
#[derive(Debug, Clone)]
pub enum NbtTag {
    /// Tag 0: terminator / empty-list element type.
    End,
    /// Tag 1.
    Byte(i8),
    /// Tag 2.
    Short(i16),
    /// Tag 3.
    Int(i32),
    /// Tag 4.
    Long(i64),
    /// Tag 5. Compared and copied bit-exactly.
    Float(f32),
    /// Tag 6. Compared and copied bit-exactly.
    Double(f64),
    /// Tag 7.
    ByteArray(Vec<i8>),
    /// Tag 8. Java modified UTF-8 on the wire.
    String(String),
    /// Tag 9.
    List(NbtList),
    /// Tag 10.
    Compound(NbtCompound),
    /// Tag 11.
    IntArray(Vec<i32>),
    /// Tag 12.
    LongArray(Vec<i64>),
}

impl PartialEq for NbtTag {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Float(a), Self::Float(b)) => a.to_bits() == b.to_bits(),
            (Self::Double(a), Self::Double(b)) => a.to_bits() == b.to_bits(),
            (Self::Byte(a), Self::Byte(b)) => a == b,
            (Self::Short(a), Self::Short(b)) => a == b,
            (Self::Int(a), Self::Int(b)) => a == b,
            (Self::Long(a), Self::Long(b)) => a == b,
            (Self::End, Self::End) => true,
            (Self::ByteArray(a), Self::ByteArray(b)) => a == b,
            (Self::String(a), Self::String(b)) => a == b,
            (Self::List(a), Self::List(b)) => a == b,
            (Self::Compound(a), Self::Compound(b)) => a == b,
            (Self::IntArray(a), Self::IntArray(b)) => a == b,
            (Self::LongArray(a), Self::LongArray(b)) => a == b,
            _ => false,
        }
    }
}

impl NbtTag {
    /// The specification tag id of this payload.
    pub fn id(&self) -> u8 {
        match self {
            Self::End => 0,
            Self::Byte(_) => 1,
            Self::Short(_) => 2,
            Self::Int(_) => 3,
            Self::Long(_) => 4,
            Self::Float(_) => 5,
            Self::Double(_) => 6,
            Self::ByteArray(_) => 7,
            Self::String(_) => 8,
            Self::List(_) => 9,
            Self::Compound(_) => 10,
            Self::IntArray(_) => 11,
            Self::LongArray(_) => 12,
        }
    }

    /// The specification name of this payload's tag.
    pub fn tag_name(&self) -> &'static str {
        match self {
            Self::End => "End",
            Self::Byte(_) => "Byte",
            Self::Short(_) => "Short",
            Self::Int(_) => "Int",
            Self::Long(_) => "Long",
            Self::Float(_) => "Float",
            Self::Double(_) => "Double",
            Self::ByteArray(_) => "ByteArray",
            Self::String(_) => "String",
            Self::List(_) => "List",
            Self::Compound(_) => "Compound",
            Self::IntArray(_) => "IntArray",
            Self::LongArray(_) => "LongArray",
        }
    }

    /// A short human-readable rendering for diffs. Arrays are summarised
    /// so a divergence report stays compact.
    pub fn describe(&self) -> String {
        match self {
            Self::End => "End".to_string(),
            Self::Byte(v) => format!("Byte({v})"),
            Self::Short(v) => format!("Short({v})"),
            Self::Int(v) => format!("Int({v})"),
            Self::Long(v) => format!("Long({v})"),
            Self::Float(v) => format!("Float({v}, bits=0x{:08x})", v.to_bits()),
            Self::Double(v) => format!("Double({v}, bits=0x{:016x})", v.to_bits()),
            Self::ByteArray(v) => format!("ByteArray(len={})", v.len()),
            Self::String(v) => format!("String({v:?})"),
            Self::List(list) => {
                format!("List(type={}, len={})", list.element_type, list.items.len())
            }
            Self::Compound(c) => format!("Compound(len={})", c.len()),
            Self::IntArray(v) => format!("IntArray(len={})", v.len()),
            Self::LongArray(v) => format!("LongArray(len={})", v.len()),
        }
    }
}

/// A decoded named root compound.
#[derive(Debug, Clone, PartialEq)]
pub struct NbtRoot {
    /// The root tag name (usually empty for chunk payloads).
    pub name: String,
    /// The root compound payload.
    pub value: NbtCompound,
}

impl NbtRoot {
    /// The root value under `name`, if any.
    pub fn get(&self, name: &str) -> Option<&NbtTag> {
        self.value.get(name)
    }
}

/// The exact first structural divergence between two tags.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NbtDiff {
    /// Slash path such as `/Level/sections[3]/block_states/data[17]`.
    pub path: String,
    /// Rendering of the expected tag at `path`.
    pub expected: String,
    /// Rendering of the actual tag at `path`.
    pub actual: String,
}

impl fmt::Display for NbtDiff {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "NBT diff at {}: expected {}, actual {}",
            self.path, self.expected, self.actual
        )
    }
}

/// Counts every tag in a payload subtree (the payload itself plus all
/// nested values; array payloads count as one tag each).
pub fn count_tags(tag: &NbtTag) -> usize {
    let children = match tag {
        NbtTag::Compound(compound) => compound
            .entries()
            .iter()
            .map(|(_, value)| count_tags(value))
            .sum(),
        NbtTag::List(list) => list.items.iter().map(count_tags).sum(),
        _ => 0,
    };
    1 + children
}

/// Counts every tag in a root compound (including the root itself).
pub fn count_root_tags(root: &NbtRoot) -> usize {
    1 + root
        .value
        .entries()
        .iter()
        .map(|(_, value)| count_tags(value))
        .sum::<usize>()
}

// ---------------------------------------------------------------- decoding

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn remaining(&self) -> usize {
        self.bytes.len() - self.pos
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], NbtError> {
        if self.remaining() < n {
            return Err(NbtError::Truncated);
        }
        let start = self.pos;
        self.pos += n;
        Ok(&self.bytes[start..self.pos])
    }

    fn u8(&mut self) -> Result<u8, NbtError> {
        Ok(self.take(1)?[0])
    }

    fn i8(&mut self) -> Result<i8, NbtError> {
        Ok(self.u8()? as i8)
    }

    fn u16(&mut self) -> Result<u16, NbtError> {
        let b = self.take(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }

    fn i16(&mut self) -> Result<i16, NbtError> {
        Ok(self.u16()? as i16)
    }

    fn i32(&mut self) -> Result<i32, NbtError> {
        let b = self.take(4)?;
        Ok(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn i64(&mut self) -> Result<i64, NbtError> {
        let b = self.take(8)?;
        Ok(i64::from_be_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    fn f32(&mut self) -> Result<f32, NbtError> {
        Ok(f32::from_bits(self.i32()? as u32))
    }

    fn f64(&mut self) -> Result<f64, NbtError> {
        Ok(f64::from_bits(self.i64()? as u64))
    }

    fn string(&mut self) -> Result<String, NbtError> {
        let len = usize::from(self.u16()?);
        let raw = self.take(len)?;
        decode_mutf8(raw)
    }

    fn length(&mut self) -> Result<usize, NbtError> {
        let len = self.i32()?;
        if len < 0 {
            return Err(NbtError::InvalidLength(len));
        }
        Ok(len as usize)
    }

    fn payload(&mut self, tag_id: u8, depth: usize) -> Result<NbtTag, NbtError> {
        if depth > MAX_DEPTH {
            return Err(NbtError::DepthLimit);
        }
        match tag_id {
            0 => Ok(NbtTag::End),
            1 => Ok(NbtTag::Byte(self.i8()?)),
            2 => Ok(NbtTag::Short(self.i16()?)),
            3 => Ok(NbtTag::Int(self.i32()?)),
            4 => Ok(NbtTag::Long(self.i64()?)),
            5 => Ok(NbtTag::Float(self.f32()?)),
            6 => Ok(NbtTag::Double(self.f64()?)),
            7 => {
                let len = self.length()?;
                if len > self.remaining() {
                    return Err(NbtError::Truncated);
                }
                let raw = self.take(len)?;
                Ok(NbtTag::ByteArray(raw.iter().map(|b| *b as i8).collect()))
            }
            8 => Ok(NbtTag::String(self.string()?)),
            9 => {
                let element_type = self.u8()?;
                if element_type > 12 {
                    return Err(NbtError::InvalidTag(element_type));
                }
                let len = self.length()?;
                if len == 0 {
                    return Ok(NbtTag::List(NbtList::empty(element_type)));
                }
                if element_type == 0 {
                    return Err(NbtError::InvalidLength(i32::try_from(len).unwrap_or(i32::MAX)));
                }
                // Every element payload occupies at least one byte; this
                // also bounds the reservation below.
                if len > self.remaining() {
                    return Err(NbtError::Truncated);
                }
                let mut items = Vec::with_capacity(len);
                for _ in 0..len {
                    items.push(self.payload(element_type, depth + 1)?);
                }
                Ok(NbtTag::List(NbtList::new(element_type, items)))
            }
            10 => Ok(NbtTag::Compound(self.compound(depth)?)),
            11 => {
                let len = self.length()?;
                if len > self.remaining() / 4 {
                    return Err(NbtError::Truncated);
                }
                let mut values = Vec::with_capacity(len);
                for _ in 0..len {
                    values.push(self.i32()?);
                }
                Ok(NbtTag::IntArray(values))
            }
            12 => {
                let len = self.length()?;
                if len > self.remaining() / 8 {
                    return Err(NbtError::Truncated);
                }
                let mut values = Vec::with_capacity(len);
                for _ in 0..len {
                    values.push(self.i64()?);
                }
                Ok(NbtTag::LongArray(values))
            }
            other => Err(NbtError::InvalidTag(other)),
        }
    }

    fn compound(&mut self, depth: usize) -> Result<NbtCompound, NbtError> {
        let mut entries = Vec::new();
        loop {
            let tag_id = self.u8()?;
            if tag_id == 0 {
                break;
            }
            if tag_id > 12 {
                return Err(NbtError::InvalidTag(tag_id));
            }
            let name = self.string()?;
            let value = self.payload(tag_id, depth + 1)?;
            entries.push((name, value));
            if entries.len() > self.bytes.len() {
                return Err(NbtError::Truncated);
            }
        }
        Ok(NbtCompound::from_entries(entries))
    }
}

/// Decodes a modified-UTF-8 string payload. Accepts the Java MUTF-8 form
/// (NUL as `0xC0 0x80`, supplementary characters as surrogate pairs) as
/// well as plain 4-byte UTF-8.
pub fn decode_mutf8(raw: &[u8]) -> Result<String, NbtError> {
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        let first = raw[i];
        if first < 0x80 {
            out.push(char::from(first));
            i += 1;
        } else if (0xC0..0xE0).contains(&first) {
            let second = *raw.get(i + 1).ok_or(NbtError::Truncated)?;
            if second & 0xC0 != 0x80 {
                return Err(NbtError::InvalidUtf8);
            }
            let cp = (u32::from(first & 0x1F) << 6) | u32::from(second & 0x3F);
            out.push(char::from_u32(cp).ok_or(NbtError::InvalidUtf8)?);
            i += 2;
        } else if (0xE0..0xF0).contains(&first) {
            let cp = decode_three_byte(raw, i)?;
            i += 3;
            if (0xD800..0xDC00).contains(&cp) {
                // High surrogate: a low-surrogate triple must follow.
                let lo = decode_three_byte(raw, i)?;
                if !(0xDC00..0xE000).contains(&lo) {
                    return Err(NbtError::InvalidUtf8);
                }
                i += 3;
                let combined = 0x1_0000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                out.push(char::from_u32(combined).ok_or(NbtError::InvalidUtf8)?);
            } else if (0xDC00..0xE000).contains(&cp) {
                return Err(NbtError::InvalidUtf8);
            } else {
                out.push(char::from_u32(cp).ok_or(NbtError::InvalidUtf8)?);
            }
        } else if (0xF0..0xF8).contains(&first) {
            let mut cp = u32::from(first & 0x07);
            for offset in 1..4 {
                let cont = *raw.get(i + offset).ok_or(NbtError::Truncated)?;
                if cont & 0xC0 != 0x80 {
                    return Err(NbtError::InvalidUtf8);
                }
                cp = (cp << 6) | u32::from(cont & 0x3F);
            }
            out.push(char::from_u32(cp).ok_or(NbtError::InvalidUtf8)?);
            i += 4;
        } else {
            return Err(NbtError::InvalidUtf8);
        }
    }
    Ok(out)
}

fn decode_three_byte(raw: &[u8], i: usize) -> Result<u32, NbtError> {
    let b0 = *raw.get(i).ok_or(NbtError::Truncated)?;
    let b1 = *raw.get(i + 1).ok_or(NbtError::Truncated)?;
    let b2 = *raw.get(i + 2).ok_or(NbtError::Truncated)?;
    if b1 & 0xC0 != 0x80 || b2 & 0xC0 != 0x80 {
        return Err(NbtError::InvalidUtf8);
    }
    Ok((u32::from(b0 & 0x0F) << 12) | (u32::from(b1 & 0x3F) << 6) | u32::from(b2 & 0x3F))
}

/// Encodes a string as Java modified UTF-8.
pub fn encode_mutf8(text: &str, out: &mut Vec<u8>) {
    for ch in text.chars() {
        let cp = ch as u32;
        if cp == 0 {
            out.extend_from_slice(&[0xC0, 0x80]);
        } else if cp < 0x80 {
            out.push(cp as u8);
        } else if cp < 0x800 {
            out.push(0xC0 | (cp >> 6) as u8);
            out.push(0x80 | (cp & 0x3F) as u8);
        } else if cp < 0x1_0000 {
            push_three_byte(out, cp);
        } else {
            let v = cp - 0x1_0000;
            push_three_byte(out, 0xD800 + (v >> 10));
            push_three_byte(out, 0xDC00 + (v & 0x3FF));
        }
    }
}

fn push_three_byte(out: &mut Vec<u8>, cp: u32) {
    out.push(0xE0 | (cp >> 12) as u8);
    out.push(0x80 | ((cp >> 6) & 0x3F) as u8);
    out.push(0x80 | (cp & 0x3F) as u8);
}

/// Decodes a full named-root NBT document. Trailing bytes are an error.
pub fn decode_nbt(bytes: &[u8]) -> Result<NbtRoot, NbtError> {
    let mut reader = Reader { bytes, pos: 0 };
    let tag_id = reader.u8()?;
    if tag_id != 10 {
        return Err(NbtError::RootNotCompound(tag_id));
    }
    let name = reader.string()?;
    let value = reader.compound(1)?;
    if reader.remaining() != 0 {
        return Err(NbtError::TrailingBytes(reader.remaining()));
    }
    Ok(NbtRoot { name, value })
}

// ---------------------------------------------------------------- encoding

fn write_string(text: &str, out: &mut Vec<u8>) {
    let mut encoded = Vec::with_capacity(text.len());
    encode_mutf8(text, &mut encoded);
    let len = u16::try_from(encoded.len()).unwrap_or(u16::MAX);
    let truncated = &encoded[..usize::from(len).min(encoded.len())];
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(truncated);
}

fn write_length(len: usize, out: &mut Vec<u8>) {
    let len = i32::try_from(len).unwrap_or(i32::MAX);
    out.extend_from_slice(&len.to_be_bytes());
}

fn write_payload(tag: &NbtTag, out: &mut Vec<u8>) {
    match tag {
        NbtTag::End => {}
        NbtTag::Byte(v) => out.push(*v as u8),
        NbtTag::Short(v) => out.extend_from_slice(&v.to_be_bytes()),
        NbtTag::Int(v) => out.extend_from_slice(&v.to_be_bytes()),
        NbtTag::Long(v) => out.extend_from_slice(&v.to_be_bytes()),
        NbtTag::Float(v) => out.extend_from_slice(&v.to_bits().to_be_bytes()),
        NbtTag::Double(v) => out.extend_from_slice(&v.to_bits().to_be_bytes()),
        NbtTag::ByteArray(values) => {
            write_length(values.len(), out);
            out.extend(values.iter().map(|v| *v as u8));
        }
        NbtTag::String(text) => write_string(text, out),
        NbtTag::List(list) => {
            out.push(list.element_type);
            write_length(list.items.len(), out);
            for item in &list.items {
                write_payload(item, out);
            }
        }
        NbtTag::Compound(compound) => write_compound(compound, out),
        NbtTag::IntArray(values) => {
            write_length(values.len(), out);
            for value in values {
                out.extend_from_slice(&value.to_be_bytes());
            }
        }
        NbtTag::LongArray(values) => {
            write_length(values.len(), out);
            for value in values {
                out.extend_from_slice(&value.to_be_bytes());
            }
        }
    }
}

fn write_compound(compound: &NbtCompound, out: &mut Vec<u8>) {
    for (name, value) in compound.entries() {
        out.push(value.id());
        write_string(name, out);
        write_payload(value, out);
    }
    out.push(0);
}

/// Encodes a named root compound. Floats and doubles keep their exact
/// bit patterns, so NaN payloads survive a round-trip.
pub fn encode_nbt(root: &NbtRoot) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(10);
    write_string(&root.name, &mut out);
    write_compound(&root.value, &mut out);
    out
}

// ------------------------------------------------------------------- diff

fn diff_at(path: &str, expected: &NbtTag, actual: &NbtTag) -> Option<NbtDiff> {
    Some(NbtDiff {
        path: path.to_string(),
        expected: expected.describe(),
        actual: actual.describe(),
    })
}

/// Returns the exact first structural divergence between two compounds,
/// matching entries by name. See [`diff_nbt`].
pub fn diff_compound_nbt(
    expected: &NbtCompound,
    actual: &NbtCompound,
    path: &str,
) -> Option<NbtDiff> {
    let mut used = vec![false; actual.len()];
    for (name, exp_value) in expected.entries() {
        let child_path = format!("{path}/{name}");
        let found = actual
            .entries()
            .iter()
            .enumerate()
            .find(|(idx, (key, _))| !used[*idx] && key == name)
            .map(|(idx, _)| idx);
        let Some(idx) = found else {
            return Some(NbtDiff {
                path: child_path,
                expected: exp_value.describe(),
                actual: "<missing>".to_string(),
            });
        };
        used[idx] = true;
        if let Some(diff) = diff_nbt(exp_value, &actual.entries()[idx].1, &child_path) {
            return Some(diff);
        }
    }
    for (idx, (name, act_value)) in actual.entries().iter().enumerate() {
        if !used[idx] {
            return Some(NbtDiff {
                path: format!("{path}/{name}"),
                expected: "<missing>".to_string(),
                actual: act_value.describe(),
            });
        }
    }
    None
}

/// Returns the exact first structural divergence between two tags, or
/// `None` when they are structurally equal. Float/double tags compare by
/// bit pattern so NaN equals NaN with the same payload. Compound entries
/// are matched by name; list and array elements by index.
pub fn diff_nbt(expected: &NbtTag, actual: &NbtTag, path: &str) -> Option<NbtDiff> {
    match (expected, actual) {
        (NbtTag::Compound(exp), NbtTag::Compound(act)) => {
            diff_compound_nbt(exp, act, path)
        }
        (NbtTag::List(exp), NbtTag::List(act)) => {
            if exp.element_type != act.element_type {
                return diff_at(path, expected, actual);
            }
            for (index, (exp_item, act_item)) in
                exp.items.iter().zip(act.items.iter()).enumerate()
            {
                if let Some(diff) =
                    diff_nbt(exp_item, act_item, &format!("{path}[{index}]"))
                {
                    return Some(diff);
                }
            }
            if exp.items.len() != act.items.len() {
                return diff_at(path, expected, actual);
            }
            None
        }
        (NbtTag::ByteArray(exp), NbtTag::ByteArray(act)) => {
            diff_array(path, expected, actual, exp, act)
        }
        (NbtTag::IntArray(exp), NbtTag::IntArray(act)) => {
            diff_array(path, expected, actual, exp, act)
        }
        (NbtTag::LongArray(exp), NbtTag::LongArray(act)) => {
            diff_array(path, expected, actual, exp, act)
        }
        (NbtTag::Float(exp), NbtTag::Float(act)) => {
            if exp.to_bits() == act.to_bits() {
                None
            } else {
                diff_at(path, expected, actual)
            }
        }
        (NbtTag::Double(exp), NbtTag::Double(act)) => {
            if exp.to_bits() == act.to_bits() {
                None
            } else {
                diff_at(path, expected, actual)
            }
        }
        _ => {
            if expected == actual {
                None
            } else {
                diff_at(path, expected, actual)
            }
        }
    }
}

fn diff_array<T: PartialEq + fmt::Display>(
    path: &str,
    expected: &NbtTag,
    actual: &NbtTag,
    exp: &[T],
    act: &[T],
) -> Option<NbtDiff> {
    for (index, (e, a)) in exp.iter().zip(act.iter()).enumerate() {
        if e != a {
            return Some(NbtDiff {
                path: format!("{path}[{index}]"),
                expected: e.to_string(),
                actual: a.to_string(),
            });
        }
    }
    if exp.len() != act.len() {
        return diff_at(path, expected, actual);
    }
    None
}
