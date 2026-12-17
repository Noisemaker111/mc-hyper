//! Generic JSON -> Minecraft 1.21.1 anonymous (nameless root) Network
//! NBT encoder.
//!
//! The root value must be a JSON object. The output starts with the
//! root compound tag byte `0x0A` (with no root name) and ends with the
//! compound terminator `0x00`. Object keys are emitted in sorted order
//! and keys whose value is `null` are skipped, matching Minecraft's
//! `NbtOps` JSON conversion. JSON arrays become homogeneous NBT lists:
//! mixed numeric lists widen to `TAG_Double`/`TAG_Long`, and mixed
//! heterogeneous lists wrap each element in a `{ "": elem }` compound.
//!
//! This module is zero-dependency (no `serde_json` in this crate): it
//! carries a small fail-closed RFC 8259 parser.

use std::collections::BTreeMap;

const MAX_DEPTH: usize = 512;

const TAG_END: u8 = 0x00;
const TAG_BYTE: u8 = 0x01;
const TAG_INT: u8 = 0x03;
const TAG_LONG: u8 = 0x04;
const TAG_DOUBLE: u8 = 0x06;
const TAG_STRING: u8 = 0x08;
const TAG_LIST: u8 = 0x09;
const TAG_COMPOUND: u8 = 0x0A;

#[derive(Debug, Clone)]
enum JsonNumber {
    Int(i32),
    Long(i64),
    Double(f64),
}

impl JsonNumber {
    fn as_f64(&self) -> f64 {
        match self {
            Self::Int(v) => f64::from(*v),
            Self::Long(v) => {
                #[allow(clippy::cast_precision_loss)]
                let v = *v as f64;
                v
            }
            Self::Double(v) => *v,
        }
    }

    fn as_i64(&self) -> i64 {
        match self {
            Self::Int(v) => i64::from(*v),
            Self::Long(v) => *v,
            Self::Double(_) => 0,
        }
    }
}

#[derive(Debug, Clone)]
enum JsonValue {
    Null,
    Bool(bool),
    Number(JsonNumber),
    String(String),
    Array(Vec<Self>),
    Object(BTreeMap<String, Self>),
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while let Some(b' ' | b'\t' | b'\n' | b'\r') = self.peek() {
            self.pos += 1;
        }
    }

    fn expect(&mut self, byte: u8) -> Result<(), String> {
        if self.peek() == Some(byte) {
            self.pos += 1;
            Ok(())
        } else {
            Err(format!(
                "expected {:?} at offset {}",
                byte as char, self.pos
            ))
        }
    }

    fn parse_value(&mut self, depth: usize) -> Result<JsonValue, String> {
        if depth > MAX_DEPTH {
            return Err("JSON nesting too deep".to_owned());
        }
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.parse_object(depth),
            Some(b'[') => self.parse_array(depth),
            Some(b'"') => Ok(JsonValue::String(self.parse_string()?)),
            Some(b't') => {
                self.parse_literal("true")?;
                Ok(JsonValue::Bool(true))
            }
            Some(b'f') => {
                self.parse_literal("false")?;
                Ok(JsonValue::Bool(false))
            }
            Some(b'n') => {
                self.parse_literal("null")?;
                Ok(JsonValue::Null)
            }
            Some(b'-' | b'0'..=b'9') => Ok(JsonValue::Number(self.parse_number()?)),
            _ => Err(format!("unexpected character at offset {}", self.pos)),
        }
    }

    fn parse_literal(&mut self, lit: &str) -> Result<(), String> {
        if self.bytes[self.pos..].starts_with(lit.as_bytes()) {
            self.pos += lit.len();
            Ok(())
        } else {
            Err(format!("invalid literal at offset {}", self.pos))
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<JsonValue, String> {
        self.expect(b'{')?;
        let mut map: BTreeMap<String, JsonValue> = BTreeMap::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonValue::Object(map));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return Err(format!("expected object key at offset {}", self.pos));
            }
            let key = self.parse_string()?;
            self.skip_ws();
            self.expect(b':')?;
            let value = self.parse_value(depth + 1)?;
            // Last writer wins for duplicate keys (serde_json Map semantics).
            map.insert(key, value);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b'}') => {
                    self.pos += 1;
                    break;
                }
                _ => return Err(format!("expected ',' or '}}' at offset {}", self.pos)),
            }
        }
        Ok(JsonValue::Object(map))
    }

    fn parse_array(&mut self, depth: usize) -> Result<JsonValue, String> {
        self.expect(b'[')?;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonValue::Array(items));
        }
        loop {
            items.push(self.parse_value(depth + 1)?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b']') => {
                    self.pos += 1;
                    break;
                }
                _ => return Err(format!("expected ',' or ']' at offset {}", self.pos)),
            }
        }
        Ok(JsonValue::Array(items))
    }

    fn parse_hex4(&mut self) -> Result<u32, String> {
        let mut value: u32 = 0;
        for _ in 0..4 {
            let byte = self.peek().ok_or("truncated unicode escape")?;
            self.pos += 1;
            let digit = match byte {
                b'0'..=b'9' => u32::from(byte - b'0'),
                b'a'..=b'f' => u32::from(byte - b'a') + 10,
                b'A'..=b'F' => u32::from(byte - b'A') + 10,
                _ => return Err("invalid hex digit in unicode escape".to_owned()),
            };
            value = (value << 4) | digit;
        }
        Ok(value)
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.expect(b'"')?;
        let mut out: Vec<u8> = Vec::new();
        loop {
            let Some(byte) = self.peek() else {
                return Err("unterminated string".to_owned());
            };
            self.pos += 1;
            match byte {
                b'"' => break,
                b'\\' => {
                    let Some(esc) = self.peek() else {
                        return Err("unterminated escape".to_owned());
                    };
                    self.pos += 1;
                    match esc {
                        b'"' => out.push(b'"'),
                        b'\\' => out.push(b'\\'),
                        b'/' => out.push(b'/'),
                        b'b' => out.push(0x08),
                        b'f' => out.push(0x0C),
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'u' => {
                            let first = self.parse_hex4()?;
                            let codepoint = if (0xD800..0xDC00).contains(&first) {
                                // High surrogate: a low surrogate must follow.
                                if self.peek() == Some(b'\\')
                                    && self.bytes.get(self.pos + 1) == Some(&b'u')
                                {
                                    self.pos += 2;
                                    let second = self.parse_hex4()?;
                                    if !(0xDC00..0xE000).contains(&second) {
                                        return Err("invalid low surrogate in escape".to_owned());
                                    }
                                    0x1_0000 + ((first - 0xD800) << 10) + (second - 0xDC00)
                                } else {
                                    return Err("unpaired high surrogate in escape".to_owned());
                                }
                            } else if (0xDC00..0xE000).contains(&first) {
                                return Err("unpaired low surrogate in escape".to_owned());
                            } else {
                                first
                            };
                            let ch = char::from_u32(codepoint)
                                .ok_or("invalid unicode escape codepoint")?;
                            let mut buf = [0u8; 4];
                            out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                        }
                        _ => return Err("invalid escape in string".to_owned()),
                    }
                }
                0x00..=0x1F => return Err("unescaped control character in string".to_owned()),
                _ => out.push(byte),
            }
        }
        String::from_utf8(out).map_err(|_| "string is not valid UTF-8".to_owned())
    }

    fn parse_number(&mut self) -> Result<JsonNumber, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        // Integer part: 0 | [1-9][0-9]*
        match self.peek() {
            Some(b'0') => {
                self.pos += 1;
                if matches!(self.peek(), Some(b'0'..=b'9')) {
                    return Err("leading zero in number".to_owned());
                }
            }
            Some(b'1'..=b'9') => {
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return Err(format!("invalid number at offset {start}")),
        }
        let mut is_float = false;
        if self.peek() == Some(b'.') {
            is_float = true;
            self.pos += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err("digits required after decimal point".to_owned());
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            is_float = true;
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err("digits required in exponent".to_owned());
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        let token = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| "number is not UTF-8".to_owned())?;
        if is_float {
            let value: f64 = token.parse().map_err(|_| "invalid number".to_owned())?;
            if !value.is_finite() {
                return Err("number out of range".to_owned());
            }
            Ok(JsonNumber::Double(value))
        } else if let Ok(value) = token.parse::<i32>() {
            Ok(JsonNumber::Int(value))
        } else if let Ok(value) = token.parse::<i64>() {
            Ok(JsonNumber::Long(value))
        } else {
            let value: f64 = token.parse().map_err(|_| "invalid number".to_owned())?;
            if !value.is_finite() {
                return Err("number out of range".to_owned());
            }
            Ok(JsonNumber::Double(value))
        }
    }
}

fn tag_id(value: &JsonValue) -> u8 {
    match value {
        JsonValue::Null => TAG_END,
        JsonValue::Bool(_) => TAG_BYTE,
        JsonValue::Number(JsonNumber::Int(_)) => TAG_INT,
        JsonValue::Number(JsonNumber::Long(_)) => TAG_LONG,
        JsonValue::Number(JsonNumber::Double(_)) => TAG_DOUBLE,
        JsonValue::String(_) => TAG_STRING,
        JsonValue::Array(_) => TAG_LIST,
        JsonValue::Object(_) => TAG_COMPOUND,
    }
}

fn write_u16_str(out: &mut Vec<u8>, text: &str) -> Result<(), String> {
    let len = u16::try_from(text.len()).map_err(|_| "string too long for NBT".to_owned())?;
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(text.as_bytes());
    Ok(())
}

fn write_list_len(out: &mut Vec<u8>, len: usize) -> Result<(), String> {
    let len = i32::try_from(len).map_err(|_| "list too long for NBT".to_owned())?;
    out.extend_from_slice(&len.to_be_bytes());
    Ok(())
}

fn write_compound_payload(
    map: &BTreeMap<String, JsonValue>,
    out: &mut Vec<u8>,
) -> Result<(), String> {
    for (key, value) in map {
        if matches!(value, JsonValue::Null) {
            continue;
        }
        out.push(tag_id(value));
        write_u16_str(out, key)?;
        write_payload(value, out)?;
    }
    out.push(TAG_END);
    Ok(())
}

fn write_list_payload(items: &[JsonValue], out: &mut Vec<u8>) -> Result<(), String> {
    if items.is_empty() {
        out.push(TAG_END);
        write_list_len(out, 0)?;
        return Ok(());
    }
    // Mixed numeric lists widen to a single numeric element type.
    if items
        .iter()
        .all(|item| matches!(item, JsonValue::Number(_)))
    {
        let widened = if items
            .iter()
            .any(|item| matches!(item, JsonValue::Number(JsonNumber::Double(_))))
        {
            TAG_DOUBLE
        } else if items
            .iter()
            .any(|item| matches!(item, JsonValue::Number(JsonNumber::Long(_))))
        {
            TAG_LONG
        } else {
            TAG_INT
        };
        out.push(widened);
        write_list_len(out, items.len())?;
        for item in items {
            let JsonValue::Number(number) = item else {
                unreachable!("numeric list checked above");
            };
            match widened {
                TAG_DOUBLE => out.extend_from_slice(&number.as_f64().to_be_bytes()),
                TAG_LONG => out.extend_from_slice(&number.as_i64().to_be_bytes()),
                _ => {
                    let value = match number {
                        JsonNumber::Int(v) => *v,
                        JsonNumber::Long(v) => i32::try_from(*v).unwrap_or(i32::MAX),
                        JsonNumber::Double(_) => 0,
                    };
                    out.extend_from_slice(&value.to_be_bytes());
                }
            }
        }
        return Ok(());
    }
    // Homogeneous lists keep their element tag.
    let first_tag = tag_id(&items[0]);
    let homogeneous = first_tag != TAG_END
        && items
            .iter()
            .all(|item| !matches!(item, JsonValue::Null) && tag_id(item) == first_tag);
    if homogeneous {
        out.push(first_tag);
        write_list_len(out, items.len())?;
        for item in items {
            write_payload(item, out)?;
        }
        return Ok(());
    }
    // Heterogeneous lists wrap each element in `{ "": elem }` compounds,
    // as Minecraft 1.21.1 `NbtOps` expects. A `null` element becomes an
    // empty compound (its single key is skipped like any null field).
    out.push(TAG_COMPOUND);
    write_list_len(out, items.len())?;
    for item in items {
        if matches!(item, JsonValue::Null) {
            out.push(TAG_END);
        } else {
            out.push(tag_id(item));
            write_u16_str(out, "")?;
            write_payload(item, out)?;
            out.push(TAG_END);
        }
    }
    Ok(())
}

fn write_payload(value: &JsonValue, out: &mut Vec<u8>) -> Result<(), String> {
    match value {
        JsonValue::Null => Ok(()),
        JsonValue::Bool(v) => {
            out.push(u8::from(*v));
            Ok(())
        }
        JsonValue::Number(JsonNumber::Int(v)) => {
            out.extend_from_slice(&v.to_be_bytes());
            Ok(())
        }
        JsonValue::Number(JsonNumber::Long(v)) => {
            out.extend_from_slice(&v.to_be_bytes());
            Ok(())
        }
        JsonValue::Number(JsonNumber::Double(v)) => {
            out.extend_from_slice(&v.to_be_bytes());
            Ok(())
        }
        JsonValue::String(v) => write_u16_str(out, v),
        JsonValue::Array(items) => write_list_payload(items, out),
        JsonValue::Object(map) => write_compound_payload(map, out),
    }
}

/// Encodes JSON text as exact Minecraft 1.21.1 anonymous Network NBT:
/// a nameless root compound (`0x0A ... 0x00`). Fails closed on
/// malformed JSON and on any non-object root value.
pub fn encode_json_bytes_to_network_nbt(json_bytes: &[u8]) -> Result<Vec<u8>, String> {
    std::str::from_utf8(json_bytes).map_err(|_| "JSON input is not valid UTF-8".to_owned())?;
    let mut parser = Parser::new(json_bytes);
    let value = parser.parse_value(0)?;
    parser.skip_ws();
    if parser.pos != parser.bytes.len() {
        return Err(format!(
            "trailing characters after JSON value at offset {}",
            parser.pos
        ));
    }
    let JsonValue::Object(map) = value else {
        return Err("root JSON value must be an object".to_owned());
    };
    let mut out = Vec::new();
    out.push(TAG_COMPOUND);
    write_compound_payload(&map, &mut out)?;
    Ok(out)
}

/// [`encode_json_bytes_to_network_nbt`] for a `&str` JSON text.
pub fn encode_json_to_network_nbt(json: &str) -> Result<Vec<u8>, String> {
    encode_json_bytes_to_network_nbt(json.as_bytes())
}
