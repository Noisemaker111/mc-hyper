//! Wire codecs for Minecraft 1.20.1 (protocol 763, including Forge FML3 /
//! FML2 handshake detection, `forgeData` Status JSON, and named-root
//! `registry_codec` NBT in `LoginPlay`).
//!
//! Note: Minecraft 1.20.1 has no Configuration phase (introduced in 1.20.2 /
//! protocol 764) — `LoginSuccess763S2C` transitions directly to Play
//! `LoginPlay763S2C` (`0x28`).
//!
//! Every decode is strict and fail-closed: truncation, invalid UTF-8,
//! invalid booleans, non-finite floats, negative counts, malformed NBT,
//! overlong VarInts, and trailing bytes return [`ProtoError`] rather than
//! panicking or silently discarding data.

use crate::ProtoError;
use crate::codec::{BlockPos, WireReader, WireWriter};
use crate::packets::Packet;

/// Protocol number for Minecraft 1.20.1.
pub const PROTOCOL_1_20_1: i32 = 763;

/// Forge FML3 handshake marker appended by 1.18–1.20.1 Forge clients to
/// `Handshake.server_address`.
pub const FML3_HANDSHAKE_MARKER: &str = "\0FML3\0";

/// Forge FML2 handshake marker appended by 1.13–1.17 Forge clients to
/// `Handshake.server_address`.
pub const FML2_HANDSHAKE_MARKER: &str = "\0FML2\0";

/// Wire block position type (modern 1.14+ 64-bit packed coordinates).
pub type WireBlockPos = BlockPos;

fn finish(reader: &WireReader<'_>) -> Result<(), ProtoError> {
    reader.ensure_done()
}

fn write_count(w: &mut WireWriter, count: usize) {
    w.write_varint(i32::try_from(count).unwrap_or(i32::MAX));
}

fn read_count(r: &mut WireReader<'_>) -> Result<usize, ProtoError> {
    let count = r.read_varint()?;
    if count < 0 {
        return Err(ProtoError::InvalidData);
    }
    Ok(count.cast_unsigned() as usize)
}

fn read_non_neg_varint(r: &mut WireReader<'_>) -> Result<i32, ProtoError> {
    let value = r.read_varint()?;
    if value < 0 {
        return Err(ProtoError::InvalidData);
    }
    Ok(value)
}

fn read_finite_f32(r: &mut WireReader<'_>) -> Result<f32, ProtoError> {
    let value = r.read_f32()?;
    if !value.is_finite() {
        return Err(ProtoError::InvalidData);
    }
    Ok(value)
}

fn read_finite_f64(r: &mut WireReader<'_>) -> Result<f64, ProtoError> {
    let value = r.read_f64()?;
    if !value.is_finite() {
        return Err(ProtoError::InvalidData);
    }
    Ok(value)
}

fn escape_json_string(value: &str, out: &mut String) {
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\x08' => out.push_str("\\b"),
            '\x0C' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
}

/// Returns the byte length of one named root compound NBT tag at the front
/// of `bytes` (`0x0A`, `u16` root name length, root name, compound body,
/// `0x00`), validating the full NBT structure.
fn named_nbt_len(bytes: &[u8]) -> Result<usize, ProtoError> {
    const MAX_DEPTH: usize = 512;
    struct Walker<'a> {
        bytes: &'a [u8],
        pos: usize,
    }
    impl Walker<'_> {
        fn u8(&mut self) -> Result<u8, ProtoError> {
            let byte = *self.bytes.get(self.pos).ok_or(ProtoError::Truncated)?;
            self.pos += 1;
            Ok(byte)
        }
        fn take(&mut self, n: usize) -> Result<(), ProtoError> {
            if self.bytes.len() - self.pos < n {
                return Err(ProtoError::Truncated);
            }
            self.pos += n;
            Ok(())
        }
        fn u16(&mut self) -> Result<usize, ProtoError> {
            if self.bytes.len() - self.pos < 2 {
                return Err(ProtoError::Truncated);
            }
            let value = u16::from_be_bytes([self.bytes[self.pos], self.bytes[self.pos + 1]]);
            self.pos += 2;
            Ok(usize::from(value))
        }
        fn i32(&mut self) -> Result<i32, ProtoError> {
            if self.bytes.len() - self.pos < 4 {
                return Err(ProtoError::Truncated);
            }
            let b = [
                self.bytes[self.pos],
                self.bytes[self.pos + 1],
                self.bytes[self.pos + 2],
                self.bytes[self.pos + 3],
            ];
            self.pos += 4;
            Ok(i32::from_be_bytes(b))
        }
        fn len_prefixed(&mut self, elem_size: usize) -> Result<usize, ProtoError> {
            let len = self.i32()?;
            if len < 0 {
                return Err(ProtoError::InvalidData);
            }
            let len = len.cast_unsigned() as usize;
            len.checked_mul(elem_size).ok_or(ProtoError::TooLarge)
        }
        fn payload(&mut self, tag: u8, depth: usize) -> Result<(), ProtoError> {
            if depth > MAX_DEPTH {
                return Err(ProtoError::InvalidData);
            }
            match tag {
                0 => Err(ProtoError::InvalidData),
                1 => self.take(1),
                2 => self.take(2),
                3 | 5 => self.take(4),
                4 | 6 => self.take(8),
                7 => {
                    let total = self.len_prefixed(1)?;
                    self.take(total)
                }
                8 => {
                    let len = self.u16()?;
                    self.take(len)
                }
                9 => {
                    let elem = self.u8()?;
                    let len = self.i32()?;
                    if len < 0 {
                        return Err(ProtoError::InvalidData);
                    }
                    if len > 0 && elem == 0 {
                        return Err(ProtoError::InvalidData);
                    }
                    for _ in 0..len {
                        self.payload(elem, depth + 1)?;
                    }
                    Ok(())
                }
                10 => self.compound(depth),
                11 => {
                    let total = self.len_prefixed(4)?;
                    self.take(total)
                }
                12 => {
                    let total = self.len_prefixed(8)?;
                    self.take(total)
                }
                _ => Err(ProtoError::InvalidData),
            }
        }
        fn compound(&mut self, depth: usize) -> Result<(), ProtoError> {
            loop {
                let tag = self.u8()?;
                if tag == 0 {
                    return Ok(());
                }
                let name_len = self.u16()?;
                self.take(name_len)?;
                self.payload(tag, depth + 1)?;
            }
        }
    }
    let mut walker = Walker { bytes, pos: 0 };
    if walker.u8()? != 10 {
        return Err(ProtoError::InvalidData);
    }
    let root_name_len = walker.u16()?;
    walker.take(root_name_len)?;
    walker.compound(0)?;
    Ok(walker.pos)
}

/// Validates that `bytes` is exactly one named root compound NBT tag
/// (`0x0A <u16 name_len> <name> ... 0x00`) with no trailing bytes.
pub fn validate_named_nbt(bytes: &[u8]) -> Result<(), ProtoError> {
    if named_nbt_len(bytes)? != bytes.len() {
        return Err(ProtoError::TrailingBytes);
    }
    Ok(())
}

fn write_modified_utf8(out: &mut Vec<u8>, ch: char) {
    let cp = ch as u32;
    if cp == 0 {
        out.extend_from_slice(&[0xC0, 0x80]);
    } else if cp < 0x80 {
        out.push(cp as u8);
    } else if cp < 0x800 {
        out.push(0xC0 | (cp >> 6) as u8);
        out.push(0x80 | (cp & 0x3F) as u8);
    } else if cp < 0x1_0000 {
        out.push(0xE0 | (cp >> 12) as u8);
        out.push(0x80 | ((cp >> 6) & 0x3F) as u8);
        out.push(0x80 | (cp & 0x3F) as u8);
    } else {
        let v = cp - 0x1_0000;
        for unit in [0xD800 + (v >> 10), 0xDC00 + (v & 0x3FF)] {
            out.push(0xE0 | (unit >> 12) as u8);
            out.push(0x80 | ((unit >> 6) & 0x3F) as u8);
            out.push(0x80 | (unit & 0x3F) as u8);
        }
    }
}

pub(crate) fn modified_utf8_bytes(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for ch in text.chars() {
        write_modified_utf8(&mut out, ch);
    }
    out
}

enum NbtField<'a> {
    Byte(&'a str, u8),
    Bool(&'a str, bool),
    Str(&'a str, &'a str),
    I32(&'a str, i32),
    F32(&'a str, f32),
    F64(&'a str, f64),
    EmptyCompound(&'a str),
    Compound(&'a str, &'a [NbtField<'a>]),
    StringList(&'a str, &'a [&'a str]),
    CompoundList(&'a str, &'a [&'a [NbtField<'a>]]),
}

fn write_nbt_fields(out: &mut Vec<u8>, fields: &[NbtField<'_>]) {
    fn tag_header(out: &mut Vec<u8>, tag: u8, key: &str) {
        out.push(tag);
        let bytes = modified_utf8_bytes(key);
        out.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
        out.extend_from_slice(&bytes);
    }
    fn write_str(out: &mut Vec<u8>, value: &str) {
        let bytes = modified_utf8_bytes(value);
        out.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
        out.extend_from_slice(&bytes);
    }
    for field in fields {
        match field {
            NbtField::Byte(key, value) => {
                tag_header(out, 1, key);
                out.push(*value);
            }
            NbtField::Bool(key, value) => {
                tag_header(out, 1, key);
                out.push(u8::from(*value));
            }
            NbtField::Str(key, value) => {
                tag_header(out, 8, key);
                write_str(out, value);
            }
            NbtField::I32(key, value) => {
                tag_header(out, 3, key);
                out.extend_from_slice(&value.to_be_bytes());
            }
            NbtField::F32(key, value) => {
                tag_header(out, 5, key);
                out.extend_from_slice(&value.to_be_bytes());
            }
            NbtField::F64(key, value) => {
                tag_header(out, 6, key);
                out.extend_from_slice(&value.to_be_bytes());
            }
            NbtField::EmptyCompound(key) => {
                tag_header(out, 10, key);
                out.push(0);
            }
            NbtField::Compound(key, inner) => {
                tag_header(out, 10, key);
                write_nbt_fields(out, inner);
                out.push(0);
            }
            NbtField::StringList(key, items) => {
                tag_header(out, 9, key);
                out.push(8);
                out.extend_from_slice(&(items.len() as i32).to_be_bytes());
                for item in *items {
                    write_str(out, item);
                }
            }
            NbtField::CompoundList(key, items) => {
                tag_header(out, 9, key);
                out.push(10);
                out.extend_from_slice(&(items.len() as i32).to_be_bytes());
                for item in *items {
                    write_nbt_fields(out, item);
                    out.push(0);
                }
            }
        }
    }
}

fn named_root_compound(fields: &[NbtField<'_>]) -> Vec<u8> {
    let mut out = vec![0x0A, 0x00, 0x00];
    write_nbt_fields(&mut out, fields);
    out.push(0x00);
    out
}

/// Builds a valid minimal Minecraft 1.20.1 `registry_codec` payload in named
/// root NBT (`0x0A 0x00 0x00 ... 0x00`), containing the four registries a
/// 1.20.1 Vanilla/Forge/Fabric client expects in `LoginPlay`:
/// `minecraft:dimension_type`, `minecraft:worldgen/biome`,
/// `minecraft:chat_type`, and `minecraft:damage_type`.
pub fn minimal_1_20_1_registry_codec_nbt() -> Vec<u8> {
    const OVERWORLD_ELEMENT: &[NbtField<'_>] = &[
        NbtField::Bool("piglin_safe", false),
        NbtField::Bool("has_raids", true),
        NbtField::I32("monster_spawn_light_level", 7),
        NbtField::I32("monster_spawn_block_light_limit", 0),
        NbtField::Bool("natural", true),
        NbtField::F32("ambient_light", 0.0),
        NbtField::Str("infiniburn", "#minecraft:infiniburn_overworld"),
        NbtField::Bool("respawn_anchor_works", false),
        NbtField::Bool("has_skylight", true),
        NbtField::Bool("bed_works", true),
        NbtField::Str("effects", "minecraft:overworld"),
        NbtField::I32("min_y", -64),
        NbtField::I32("height", 384),
        NbtField::I32("logical_height", 384),
        NbtField::F64("coordinate_scale", 1.0),
        NbtField::Bool("ultrawarm", false),
        NbtField::Bool("has_ceiling", false),
    ];
    const OVERWORLD_ENTRY: &[NbtField<'_>] = &[
        NbtField::Str("name", "minecraft:overworld"),
        NbtField::I32("id", 0),
        NbtField::Compound("element", OVERWORLD_ELEMENT),
    ];

    const BIOME_EFFECTS: &[NbtField<'_>] = &[
        NbtField::I32("sky_color", 7_907_327),
        NbtField::I32("water_fog_color", 329_011),
        NbtField::I32("fog_color", 12_638_463),
        NbtField::I32("water_color", 4_159_204),
    ];
    const PLAINS_ELEMENT: &[NbtField<'_>] = &[
        NbtField::Byte("has_precipitation", 1),
        NbtField::F32("temperature", 0.8),
        NbtField::F32("downfall", 0.4),
        NbtField::Compound("effects", BIOME_EFFECTS),
    ];
    const PLAINS_ENTRY: &[NbtField<'_>] = &[
        NbtField::Str("name", "minecraft:plains"),
        NbtField::I32("id", 0),
        NbtField::Compound("element", PLAINS_ELEMENT),
    ];

    const CHAT_DECORATION: &[NbtField<'_>] = &[
        NbtField::Str("translation_key", "chat.type.text"),
        NbtField::StringList("parameters", &["sender", "content"]),
        NbtField::EmptyCompound("style"),
    ];
    const NARRATION_DECORATION: &[NbtField<'_>] = &[
        NbtField::Str("translation_key", "chat.type.text.narrate"),
        NbtField::StringList("parameters", &["sender", "content"]),
        NbtField::EmptyCompound("style"),
    ];
    const CHAT_ELEMENT: &[NbtField<'_>] = &[
        NbtField::Compound("chat", CHAT_DECORATION),
        NbtField::Compound("narration", NARRATION_DECORATION),
    ];
    const CHAT_ENTRY: &[NbtField<'_>] = &[
        NbtField::Str("name", "minecraft:chat"),
        NbtField::I32("id", 0),
        NbtField::Compound("element", CHAT_ELEMENT),
    ];

    const DAMAGE_ELEMENT: &[NbtField<'_>] = &[
        NbtField::Str("message_id", "generic"),
        NbtField::Str("scaling", "when_caused_by_living_non_player"),
        NbtField::F32("exhaustion", 0.0),
    ];
    const DAMAGE_ENTRY: &[NbtField<'_>] = &[
        NbtField::Str("name", "minecraft:generic"),
        NbtField::I32("id", 0),
        NbtField::Compound("element", DAMAGE_ELEMENT),
    ];

    named_root_compound(&[
        NbtField::Compound(
            "minecraft:dimension_type",
            &[
                NbtField::Str("type", "minecraft:dimension_type"),
                NbtField::CompoundList("value", &[OVERWORLD_ENTRY]),
            ],
        ),
        NbtField::Compound(
            "minecraft:worldgen/biome",
            &[
                NbtField::Str("type", "minecraft:worldgen/biome"),
                NbtField::CompoundList("value", &[PLAINS_ENTRY]),
            ],
        ),
        NbtField::Compound(
            "minecraft:chat_type",
            &[
                NbtField::Str("type", "minecraft:chat_type"),
                NbtField::CompoundList("value", &[CHAT_ENTRY]),
            ],
        ),
        NbtField::Compound(
            "minecraft:damage_type",
            &[
                NbtField::Str("type", "minecraft:damage_type"),
                NbtField::CompoundList("value", &[DAMAGE_ENTRY]),
            ],
        ),
    ])
}

/// Serverbound Handshake (Handshaking C2S `0x00`) for Minecraft 1.20.1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handshake763 {
    /// Wire protocol version (`763` for 1.20.1).
    pub protocol_version: i32,
    /// Server hostname or address, optionally carrying `\0FML3\0` or `\0FML2\0`.
    pub server_address: String,
    /// Target TCP port.
    pub server_port: u16,
    /// Next connection state (`1` = Status, `2` = Login).
    pub next_state: i32,
}

impl Handshake763 {
    /// Returns `true` when the client included the Forge FML3 handshake
    /// marker (`\0FML3\0`) in `server_address`.
    pub fn is_forge_fml3(&self) -> bool {
        self.server_address.contains(FML3_HANDSHAKE_MARKER)
    }

    /// Returns `server_address` with any `\0FML3\0` or `\0FML2\0` marker
    /// (and suffix after it) stripped.
    pub fn clean_host(&self) -> &str {
        let end = [FML3_HANDSHAKE_MARKER, FML2_HANDSHAKE_MARKER]
            .into_iter()
            .filter_map(|marker| self.server_address.find(marker))
            .min()
            .unwrap_or(self.server_address.len());
        &self.server_address[..end]
    }
}

impl Packet for Handshake763 {
    const ID: i32 = 0x00;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_varint(self.protocol_version);
        w.write_string(&self.server_address);
        w.write_u16(self.server_port);
        w.write_varint(self.next_state);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            protocol_version: r.read_varint()?,
            server_address: r.read_string()?,
            server_port: r.read_u16()?,
            next_state: r.read_varint()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// One entry in a Forge 1.20.1 `forgeData.mods` status payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Forge763ModEntry {
    /// Forge mod identifier (`modId`).
    pub mod_id: String,
    /// Mod compatibility marker (`modmarker`, e.g. `"1.20.1-47.2.0"` or `"OHNOES"`).
    pub mod_marker: String,
}

/// Builds a strict Minecraft 1.20.1 Status Response JSON payload
/// (`version.protocol = 763`, `forgeData.fmlNetworkVersion = 3`).
pub fn build_1_20_1_status_json(
    motd: &str,
    max_players: i32,
    online_players: i32,
    mods: &[Forge763ModEntry],
) -> String {
    let mut motd_esc = String::with_capacity(motd.len());
    escape_json_string(motd, &mut motd_esc);

    let mut mod_list = String::new();
    for (idx, entry) in mods.iter().enumerate() {
        if idx > 0 {
            mod_list.push(',');
        }
        let mut mod_id_esc = String::with_capacity(entry.mod_id.len());
        escape_json_string(&entry.mod_id, &mut mod_id_esc);
        let mut marker_esc = String::with_capacity(entry.mod_marker.len());
        escape_json_string(&entry.mod_marker, &mut marker_esc);
        mod_list.push_str(&format!(
            "{{\"modId\":\"{mod_id_esc}\",\"modmarker\":\"{marker_esc}\"}}"
        ));
    }

    format!(
        "{{\"version\":{{\"name\":\"1.20.1\",\"protocol\":{PROTOCOL_1_20_1}}},\"players\":{{\"max\":{max_players},\"online\":{online_players},\"sample\":[]}},\"description\":{{\"text\":\"{motd_esc}\"}},\"forgeData\":{{\"fmlNetworkVersion\":3,\"mods\":[{mod_list}],\"channels\":[]}}}}"
    )
}

/// Serverbound Login Start (Login C2S `0x00`) for Minecraft 1.20.1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginStart763C2S {
    /// Player username.
    pub username: String,
    /// Optional player UUID (`bool` flag + 16 big-endian bytes when present).
    pub player_uuid: Option<[u8; 16]>,
}

impl Packet for LoginStart763C2S {
    const ID: i32 = 0x00;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_string(&self.username);
        match self.player_uuid {
            Some(uuid) => {
                w.write_bool(true);
                w.write_uuid(&uuid);
            }
            None => {
                w.write_bool(false);
            }
        }
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let username = r.read_string()?;
        let has_uuid = r.read_bool()?;
        let player_uuid = if has_uuid {
            Some(r.read_uuid()?)
        } else {
            None
        };
        finish(&r)?;
        Ok(Self {
            username,
            player_uuid,
        })
    }
}

/// Clientbound Set Compression (Login S2C `0x03`) for Minecraft 1.20.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetCompression763S2C {
    /// Compression threshold in bytes (`< 0` disables compression).
    pub threshold: i32,
}

impl Packet for SetCompression763S2C {
    const ID: i32 = 0x03;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_varint(self.threshold);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            threshold: r.read_varint()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Clientbound Login Success (Login S2C `0x02`) for Minecraft 1.20.1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginSuccess763S2C {
    /// Accepted player UUID (16 big-endian bytes).
    pub uuid: [u8; 16],
    /// Accepted player username.
    pub username: String,
    /// Number of signed profile properties (`0` for offline/standard join).
    pub properties_count: i32,
}

impl Packet for LoginSuccess763S2C {
    const ID: i32 = 0x02;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_uuid(&self.uuid);
        w.write_string(&self.username);
        w.write_varint(self.properties_count);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let uuid = r.read_uuid()?;
        let username = r.read_string()?;
        let properties_count = read_non_neg_varint(&mut r)?;
        finish(&r)?;
        Ok(Self {
            uuid,
            username,
            properties_count,
        })
    }
}

/// Clientbound Login (Play S2C `0x28`) for Minecraft 1.20.1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginPlay763S2C {
    /// Player entity ID.
    pub entity_id: i32,
    /// Whether the world is hardcore.
    pub is_hardcore: bool,
    /// Current game mode (`0`..=`3`).
    pub gamemode: u8,
    /// Previous game mode (`-1` if none).
    pub previous_gamemode: i8,
    /// Registered dimension identifiers.
    pub dimension_names: Vec<String>,
    /// Named root NBT compound (`0x0A 0x00 0x00 ... 0x00`) encoding the
    /// 1.20.1 registry codec.
    pub registry_codec_nbt: Vec<u8>,
    /// Current dimension type identifier.
    pub dimension_type: String,
    /// Current dimension identifier.
    pub dimension_name: String,
    /// First 8 bytes of SHA-256 of the world seed.
    pub hashed_seed: i64,
    /// Server max-players value (`VarInt`).
    pub max_players: i32,
    /// Server view distance in chunks (`VarInt`).
    pub view_distance: i32,
    /// Server simulation distance in chunks (`VarInt`).
    pub simulation_distance: i32,
    /// Whether reduced debug screen info is enabled.
    pub reduced_debug_info: bool,
    /// Whether the respawn screen is shown on death.
    pub enable_respawn_screen: bool,
    /// Whether the world is a debug world.
    pub is_debug: bool,
    /// Whether the world is a superflat world.
    pub is_flat: bool,
    /// Whether a last death location is attached.
    pub has_death_location: bool,
    /// Portal cooldown in ticks (`VarInt`).
    pub portal_cooldown: i32,
}

impl Packet for LoginPlay763S2C {
    const ID: i32 = 0x28;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_i32(self.entity_id);
        w.write_bool(self.is_hardcore);
        w.write_u8(self.gamemode);
        w.write_u8(self.previous_gamemode.cast_unsigned());
        write_count(&mut w, self.dimension_names.len());
        for dim in &self.dimension_names {
            w.write_string(dim);
        }
        w.write_raw(&self.registry_codec_nbt);
        w.write_string(&self.dimension_type);
        w.write_string(&self.dimension_name);
        w.write_i64(self.hashed_seed);
        w.write_varint(self.max_players);
        w.write_varint(self.view_distance);
        w.write_varint(self.simulation_distance);
        w.write_bool(self.reduced_debug_info);
        w.write_bool(self.enable_respawn_screen);
        w.write_bool(self.is_debug);
        w.write_bool(self.is_flat);
        if self.has_death_location {
            w.write_bool(true);
            w.write_string("minecraft:overworld");
            w.write_block_pos(WireBlockPos::new(0, 64, 0));
        } else {
            w.write_bool(false);
        }
        w.write_varint(self.portal_cooldown);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let entity_id = r.read_i32()?;
        let is_hardcore = r.read_bool()?;
        let gamemode = r.read_u8()?;
        let previous_gamemode = r.read_u8()?.cast_signed();
        let dim_count = read_count(&mut r)?;
        if dim_count > r.remaining() {
            return Err(ProtoError::Truncated);
        }
        let mut dimension_names = Vec::with_capacity(dim_count);
        for _ in 0..dim_count {
            dimension_names.push(r.read_string()?);
        }

        let nbt_start = r.position();
        let nbt_len = named_nbt_len(&bytes[nbt_start..])?;
        let registry_codec_nbt = bytes[nbt_start..nbt_start + nbt_len].to_vec();

        let mut tail = WireReader::new(&bytes[nbt_start + nbt_len..]);
        let dimension_type = tail.read_string()?;
        let dimension_name = tail.read_string()?;
        let hashed_seed = tail.read_i64()?;
        let max_players = tail.read_varint()?;
        let view_distance = tail.read_varint()?;
        let simulation_distance = tail.read_varint()?;
        let reduced_debug_info = tail.read_bool()?;
        let enable_respawn_screen = tail.read_bool()?;
        let is_debug = tail.read_bool()?;
        let is_flat = tail.read_bool()?;
        let has_death_location = tail.read_bool()?;
        if has_death_location {
            let _death_dim = tail.read_string()?;
            let _death_pos = tail.read_block_pos()?;
        }
        let portal_cooldown = tail.read_varint()?;
        finish(&tail)?;

        Ok(Self {
            entity_id,
            is_hardcore,
            gamemode,
            previous_gamemode,
            dimension_names,
            registry_codec_nbt,
            dimension_type,
            dimension_name,
            hashed_seed,
            max_players,
            view_distance,
            simulation_distance,
            reduced_debug_info,
            enable_respawn_screen,
            is_debug,
            is_flat,
            has_death_location,
            portal_cooldown,
        })
    }
}

/// Clientbound Set Default Spawn Position (Play S2C `0x50`) for Minecraft 1.20.1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SetDefaultSpawnPosition763S2C {
    /// World spawn coordinates in modern 1.14+ packed 64-bit layout.
    pub location: WireBlockPos,
    /// Facing yaw angle in degrees.
    pub angle: f32,
}

impl Packet for SetDefaultSpawnPosition763S2C {
    const ID: i32 = 0x50;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_block_pos(self.location);
        w.write_f32(self.angle);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let location = r.read_block_pos()?;
        let angle = read_finite_f32(&mut r)?;
        finish(&r)?;
        Ok(Self { location, angle })
    }
}

/// Clientbound Synchronize Player Position (Play S2C `0x3C`) for Minecraft 1.20.1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SynchronizePlayerPosition763S2C {
    /// Absolute or relative X coordinate.
    pub x: f64,
    /// Absolute or relative Y coordinate.
    pub y: f64,
    /// Absolute or relative Z coordinate.
    pub z: f64,
    /// Absolute or relative yaw in degrees.
    pub yaw: f32,
    /// Absolute or relative pitch in degrees.
    pub pitch: f32,
    /// Relative-coordinate bitmask (`X=0x01, Y=0x02, Z=0x04, Y_ROT=0x08, X_ROT=0x10`).
    pub flags: u8,
    /// Teleport confirmation ID (`VarInt`).
    pub teleport_id: i32,
}

impl Packet for SynchronizePlayerPosition763S2C {
    const ID: i32 = 0x3C;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_f64(self.x);
        w.write_f64(self.y);
        w.write_f64(self.z);
        w.write_f32(self.yaw);
        w.write_f32(self.pitch);
        w.write_u8(self.flags);
        w.write_varint(self.teleport_id);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            x: read_finite_f64(&mut r)?,
            y: read_finite_f64(&mut r)?,
            z: read_finite_f64(&mut r)?,
            yaw: read_finite_f32(&mut r)?,
            pitch: read_finite_f32(&mut r)?,
            flags: r.read_u8()?,
            teleport_id: r.read_varint()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Clientbound Keep Alive (Play S2C `0x23`) for Minecraft 1.20.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeepAlive763S2C {
    /// Opaque keep-alive identifier (`i64`).
    pub id: i64,
}

impl Packet for KeepAlive763S2C {
    const ID: i32 = 0x23;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_i64(self.id);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self { id: r.read_i64()? };
        finish(&r)?;
        Ok(packet)
    }
}

/// Serverbound Keep Alive (Play C2S `0x12`) for Minecraft 1.20.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeepAlive763C2S {
    /// Echoed keep-alive identifier (`i64`).
    pub id: i64,
}

impl Packet for KeepAlive763C2S {
    const ID: i32 = 0x12;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_i64(self.id);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self { id: r.read_i64()? };
        finish(&r)?;
        Ok(packet)
    }
}

/// Clientbound System Chat Message (Play S2C `0x64`) for Minecraft 1.20.1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemChat763S2C {
    /// JSON text component payload (1.20.1 sends JSON strings, before 1.20.3 NBT).
    pub json_content: String,
    /// Whether shown in the overlay (action bar) instead of chat.
    pub overlay: bool,
}

impl Packet for SystemChat763S2C {
    const ID: i32 = 0x64;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_string(&self.json_content);
        w.write_bool(self.overlay);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            json_content: r.read_string()?,
            overlay: r.read_bool()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Serverbound Chat Command (Play C2S `0x04`) for Minecraft 1.20.1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatCommand763C2S {
    /// Command text without the leading slash, e.g. `say hello`.
    pub command: String,
    /// Client command timestamp (epoch milliseconds).
    pub timestamp: i64,
    /// Cryptographic salt for signed command arguments.
    pub salt: i64,
}

impl Packet for ChatCommand763C2S {
    const ID: i32 = 0x04;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_string(&self.command);
        w.write_i64(self.timestamp);
        w.write_i64(self.salt);
        w.write_varint(0); // argument_signatures count
        w.write_varint(0); // message_count (ack offset)
        w.write_raw(&[0u8; 3]); // acknowledged FixedBitSet(20)
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let command = r.read_string()?;
        let timestamp = r.read_i64()?;
        let salt = r.read_i64()?;
        let sig_count = read_count(&mut r)?;
        if sig_count.saturating_mul(257) > r.remaining() {
            return Err(ProtoError::Truncated);
        }
        for _ in 0..sig_count {
            let _arg_name = r.read_string()?;
            let _signature = r.read_bytes(256)?;
        }
        let _ack_offset = read_count(&mut r)?;
        let _acknowledged = r.read_bytes(3)?;
        finish(&r)?;
        Ok(Self {
            command,
            timestamp,
            salt,
        })
    }
}
