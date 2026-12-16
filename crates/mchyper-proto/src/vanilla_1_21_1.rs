//! Exact Vanilla Minecraft 1.21.1 (protocol 767) Configuration and Play
//! gameplay packets required by unmodified real clients.
//!
//! Encodings follow the 1.21.1 wire formats: fixed-width numbers are
//! big-endian, counts and enum-like ids are VarInts, strings are
//! VarInt-length-prefixed UTF-8, and network NBT is anonymous (a root
//! compound tag `0x0A ... 0x00` with no root name and no length prefix).
//! Every decode is strict: truncation, invalid data, and trailing bytes
//! are errors, never panics or best-effort values.

use crate::ProtoError;
use crate::codec::{BlockPos, WireReader, WireWriter};
use crate::packets::Packet;

/// Protocol number for Vanilla Minecraft 1.21.1.
pub const PROTOCOL_1_21_1: i32 = 767;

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

/// Cursor that reads via sub-slices so anonymous network NBT (whose
/// length is determined by parsing, not by a prefix) can be consumed
/// inline in the middle of a packet.
struct SliceCursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> SliceCursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn reader(&self) -> WireReader<'a> {
        WireReader::new(&self.bytes[self.pos..])
    }

    fn commit(&mut self, reader: &WireReader<'_>) {
        self.pos += reader.position();
    }

    fn read_string(&mut self) -> Result<String, ProtoError> {
        let mut r = self.reader();
        let value = r.read_string()?;
        self.commit(&r);
        Ok(value)
    }

    fn read_bool(&mut self) -> Result<bool, ProtoError> {
        let mut r = self.reader();
        let value = r.read_bool()?;
        self.commit(&r);
        Ok(value)
    }

    fn read_varint(&mut self) -> Result<i32, ProtoError> {
        let mut r = self.reader();
        let value = r.read_varint()?;
        self.commit(&r);
        Ok(value)
    }

    fn read_nbt_root(&mut self) -> Result<Vec<u8>, ProtoError> {
        let len = anonymous_nbt_len(&self.bytes[self.pos..])?;
        let value = self.bytes[self.pos..self.pos + len].to_vec();
        self.pos += len;
        Ok(value)
    }

    fn ensure_done(&self) -> Result<(), ProtoError> {
        if self.pos == self.bytes.len() {
            Ok(())
        } else {
            Err(ProtoError::TrailingBytes)
        }
    }
}

/// Returns the byte length of one anonymous root compound tag at the
/// front of `bytes`, validating the full NBT structure. Fails closed on
/// truncation, unknown tag types, negative array lengths, and nesting
/// beyond a fixed depth cap. The returned slice, when encoded, starts
/// with `0x0A` and ends with the root terminator `0x00`.
pub(crate) fn anonymous_nbt_len(bytes: &[u8]) -> Result<usize, ProtoError> {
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
            let total = len.checked_mul(elem_size).ok_or(ProtoError::TooLarge)?;
            Ok(total)
        }
        fn payload(&mut self, tag: u8, depth: usize) -> Result<(), ProtoError> {
            if depth > MAX_DEPTH {
                return Err(ProtoError::InvalidData);
            }
            match tag {
                0 => Err(ProtoError::InvalidData),
                1 => self.take(1),
                2 | 7 => {
                    if tag == 2 {
                        self.take(2)
                    } else {
                        let total = self.len_prefixed(1)?;
                        self.take(total)
                    }
                }
                3 | 5 => self.take(4),
                4 | 6 => self.take(8),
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
    walker.compound(0)?;
    Ok(walker.pos)
}

/// Encodes one char as Java modified UTF-8 (the NBT string encoding):
/// NUL becomes `C0 80` and astral characters become a surrogate pair.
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

fn modified_utf8_bytes(text: &str) -> Vec<u8> {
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
}

/// Validates that `bytes` is exactly one anonymous root compound
/// (`0x0A ... 0x00`) with no trailing bytes.
pub fn validate_anonymous_nbt(bytes: &[u8]) -> Result<(), ProtoError> {
    if anonymous_nbt_len(bytes)? != bytes.len() {
        return Err(ProtoError::TrailingBytes);
    }
    Ok(())
}

fn write_nbt_fields(out: &mut Vec<u8>, fields: &[NbtField<'_>]) {
    fn name(out: &mut Vec<u8>, tag: u8, key: &str) {
        out.push(tag);
        out.extend_from_slice(&(key.len() as u16).to_be_bytes());
        out.extend_from_slice(key.as_bytes());
    }
    fn write_str(out: &mut Vec<u8>, value: &str) {
        let bytes = modified_utf8_bytes(value);
        out.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
        out.extend_from_slice(&bytes);
    }
    for field in fields {
        match field {
            NbtField::Byte(key, value) => {
                name(out, 1, key);
                out.push(*value);
            }
            NbtField::Bool(key, value) => {
                name(out, 1, key);
                out.push(u8::from(*value));
            }
            NbtField::Str(key, value) => {
                name(out, 8, key);
                write_str(out, value);
            }
            NbtField::I32(key, value) => {
                name(out, 3, key);
                out.extend_from_slice(&value.to_be_bytes());
            }
            NbtField::F32(key, value) => {
                name(out, 5, key);
                out.extend_from_slice(&value.to_be_bytes());
            }
            NbtField::F64(key, value) => {
                name(out, 6, key);
                out.extend_from_slice(&value.to_be_bytes());
            }
            NbtField::EmptyCompound(key) => {
                name(out, 10, key);
                out.push(0);
            }
            NbtField::Compound(key, inner) => {
                name(out, 10, key);
                write_nbt_fields(out, inner);
                out.push(0);
            }
            NbtField::StringList(key, values) => {
                name(out, 9, key);
                out.push(8);
                out.extend_from_slice(
                    &i32::try_from((*values).len())
                        .unwrap_or(i32::MAX)
                        .to_be_bytes(),
                );
                for value in *values {
                    write_str(out, value);
                }
            }
        }
    }
}

/// Builds a valid anonymous root compound (`0x0A ... 0x00`).
fn anon_compound(fields: &[NbtField<'_>]) -> Vec<u8> {
    let mut out = vec![10u8];
    write_nbt_fields(&mut out, fields);
    out.push(0);
    out
}

/// One known-pack entry (Configuration): namespace, id, and version.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KnownPack {
    /// Pack namespace, e.g. `minecraft`.
    pub namespace: String,
    /// Pack id, e.g. `core`.
    pub id: String,
    /// Pack version, e.g. `1.21.1`-style version string.
    pub version: String,
}

fn write_known_pack(w: &mut WireWriter, pack: &KnownPack) {
    w.write_string(&pack.namespace);
    w.write_string(&pack.id);
    w.write_string(&pack.version);
}

fn read_known_pack(r: &mut WireReader<'_>) -> Result<KnownPack, ProtoError> {
    Ok(KnownPack {
        namespace: r.read_string()?,
        id: r.read_string()?,
        version: r.read_string()?,
    })
}

impl KnownPack {
    /// Encodes this entry as three consecutive strings.
    pub fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        write_known_pack(&mut w, self);
        w.into_bytes()
    }

    /// Decodes one entry, rejecting truncation and trailing bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let pack = read_known_pack(&mut r)?;
        finish(&r)?;
        Ok(pack)
    }
}

/// Clientbound Select Known Packs (Configuration S2C `0x0E`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SelectKnownPacksS2C {
    /// Known packs the server features.
    pub packs: Vec<KnownPack>,
}

impl Packet for SelectKnownPacksS2C {
    const ID: i32 = 0x0E;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        write_count(&mut w, self.packs.len());
        for pack in &self.packs {
            write_known_pack(&mut w, pack);
        }
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let count = read_count(&mut r)?;
        let mut packs = Vec::new();
        for _ in 0..count {
            packs.push(read_known_pack(&mut r)?);
        }
        finish(&r)?;
        Ok(Self { packs })
    }
}

/// Serverbound Select Known Packs (Configuration C2S `0x07`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SelectKnownPacksC2S {
    /// Known packs the client selected.
    pub packs: Vec<KnownPack>,
}

impl Packet for SelectKnownPacksC2S {
    const ID: i32 = 0x07;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        write_count(&mut w, self.packs.len());
        for pack in &self.packs {
            write_known_pack(&mut w, pack);
        }
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let count = read_count(&mut r)?;
        let mut packs = Vec::new();
        for _ in 0..count {
            packs.push(read_known_pack(&mut r)?);
        }
        finish(&r)?;
        Ok(Self { packs })
    }
}

/// One registry-data entry: an id plus optional anonymous network NBT.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RegistryEntry {
    /// Entry identifier, e.g. `minecraft:overworld`.
    pub id: String,
    /// Anonymous network NBT (`0x0A ... 0x00`) when present.
    pub nbt_data: Option<Vec<u8>>,
}

fn read_registry_entry(c: &mut SliceCursor<'_>) -> Result<RegistryEntry, ProtoError> {
    let id = c.read_string()?;
    let has_data = c.read_bool()?;
    let nbt_data = if has_data {
        Some(c.read_nbt_root()?)
    } else {
        None
    };
    Ok(RegistryEntry { id, nbt_data })
}

impl RegistryEntry {
    /// Encodes id, presence flag, and inline anonymous NBT when present.
    pub fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_string(&self.id);
        w.write_bool(self.nbt_data.is_some());
        if let Some(nbt) = &self.nbt_data {
            w.write_raw(nbt);
        }
        w.into_bytes()
    }

    /// Decodes one entry, rejecting truncation and trailing bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut c = SliceCursor::new(bytes);
        let entry = read_registry_entry(&mut c)?;
        c.ensure_done()?;
        Ok(entry)
    }
}

/// Clientbound Registry Data (Configuration S2C `0x07`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RegistryDataS2C {
    /// Registry identifier, e.g. `minecraft:dimension_type`.
    pub registry_id: String,
    /// Entries carried by this packet.
    pub entries: Vec<RegistryEntry>,
}

impl Packet for RegistryDataS2C {
    const ID: i32 = 0x07;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_string(&self.registry_id);
        write_count(&mut w, self.entries.len());
        for entry in &self.entries {
            w.write_string(&entry.id);
            w.write_bool(entry.nbt_data.is_some());
            if let Some(nbt) = &entry.nbt_data {
                w.write_raw(nbt);
            }
        }
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut c = SliceCursor::new(bytes);
        let registry_id = c.read_string()?;
        let count = c.read_varint()?;
        if count < 0 {
            return Err(ProtoError::InvalidData);
        }
        let mut entries = Vec::new();
        for _ in 0..count.cast_unsigned() {
            entries.push(read_registry_entry(&mut c)?);
        }
        c.ensure_done()?;
        Ok(Self {
            registry_id,
            entries,
        })
    }
}

fn entry(id: &str, nbt_data: Vec<u8>) -> RegistryEntry {
    RegistryEntry {
        id: id.to_owned(),
        nbt_data: Some(nbt_data),
    }
}

/// The minimal registries an unmodified Vanilla 1.21.1 client requires
/// during Configuration: dimension type, biome, damage type, wolf
/// variant, and painting variant, each entry carrying valid anonymous
/// network NBT.
pub fn minimal_vanilla_1_21_1_registries() -> Vec<RegistryDataS2C> {
    vec![
        RegistryDataS2C {
            registry_id: "minecraft:dimension_type".to_owned(),
            entries: vec![entry(
                "minecraft:overworld",
                anon_compound(&[
                    NbtField::Bool("piglin_safe", false),
                    NbtField::Bool("natural", true),
                    NbtField::F32("ambient_light", 0.0),
                    NbtField::Str("infiniburn", "#minecraft:infiniburn_overworld"),
                    NbtField::Bool("respawn_anchor_works", false),
                    NbtField::Bool("has_fast_cell_light", false),
                    NbtField::I32("min_y", -64),
                    NbtField::I32("height", 384),
                    NbtField::I32("logical_height", 384),
                    NbtField::F64("coordinate_scale", 1.0),
                    NbtField::Bool("bed_works", true),
                    NbtField::Str("effects", "minecraft:overworld"),
                    NbtField::Bool("constant_ambient_light", false),
                    NbtField::Bool("has_ceiling", false),
                    NbtField::Bool("ultrawarm", false),
                ]),
            )],
        },
        RegistryDataS2C {
            registry_id: "minecraft:worldgen/biome".to_owned(),
            entries: vec![entry(
                "minecraft:plains",
                anon_compound(&[
                    NbtField::Str("precipitation", "rain"),
                    NbtField::F32("temperature", 0.8),
                    NbtField::F32("downfall", 0.4),
                    NbtField::EmptyCompound("effects"),
                ]),
            )],
        },
        RegistryDataS2C {
            registry_id: "minecraft:damage_type".to_owned(),
            entries: vec![entry(
                "minecraft:generic",
                anon_compound(&[
                    NbtField::Str("message_id", "generic"),
                    NbtField::Str("scaling", "when_caused_by_living_non_player"),
                    NbtField::F32("exhaustion", 0.1),
                ]),
            )],
        },
        RegistryDataS2C {
            registry_id: "minecraft:wolf_variant".to_owned(),
            entries: vec![entry(
                "minecraft:wolf",
                anon_compound(&[
                    NbtField::Str("fur_texture", "minecraft:entity/wolf/wolf"),
                    NbtField::Str("wild_texture", "minecraft:entity/wolf/wolf_wild"),
                    NbtField::Str("angry_texture", "minecraft:entity/wolf/wolf_angry"),
                    NbtField::Str("saddled_texture", "minecraft:entity/wolf/wolf_saddled"),
                ]),
            )],
        },
        RegistryDataS2C {
            registry_id: "minecraft:painting_variant".to_owned(),
            entries: vec![entry(
                "minecraft:kebab",
                anon_compound(&[
                    NbtField::Str("asset_name", "minecraft:kebab"),
                    NbtField::I32("width", 1),
                    NbtField::I32("height", 1),
                ]),
            )],
        },
    ]
}

/// All 11 registries an unmodified Vanilla 1.21.1 client requires
/// during Configuration, each entry carrying valid anonymous network
/// NBT. `minimal_vanilla_1_21_1_registries` is kept unchanged.
pub fn full_vanilla_1_21_1_registries() -> Vec<RegistryDataS2C> {
    fn damage(id: &'static str) -> RegistryEntry {
        entry(
            id,
            anon_compound(&[
                NbtField::Str(
                    "message_id",
                    id.strip_prefix("minecraft:").expect("vanilla damage id"),
                ),
                NbtField::Str("scaling", "when_caused_by_living_non_player"),
                NbtField::F32("exhaustion", 0.1),
            ]),
        )
    }
    let registries = vec![
        RegistryDataS2C {
            registry_id: "minecraft:dimension_type".to_owned(),
            entries: vec![entry(
                "minecraft:overworld",
                anon_compound(&[
                    NbtField::Bool("has_skylight", true),
                    NbtField::Bool("has_ceiling", false),
                    NbtField::Bool("ultrawarm", false),
                    NbtField::Bool("natural", true),
                    NbtField::F64("coordinate_scale", 1.0),
                    NbtField::Bool("bed_works", true),
                    NbtField::Bool("respawn_anchor_works", false),
                    NbtField::I32("min_y", -64),
                    NbtField::I32("height", 384),
                    NbtField::I32("logical_height", 384),
                    NbtField::Str("infiniburn", "#minecraft:infiniburn_overworld"),
                    NbtField::Str("effects", "minecraft:overworld"),
                    NbtField::F32("ambient_light", 0.0),
                    NbtField::Bool("piglin_safe", false),
                    NbtField::Bool("has_raids", true),
                    NbtField::I32("monster_spawn_light_level", 7),
                    NbtField::I32("monster_spawn_block_light_limit", 0),
                ]),
            )],
        },
        RegistryDataS2C {
            registry_id: "minecraft:worldgen/biome".to_owned(),
            entries: vec![entry(
                "minecraft:plains",
                anon_compound(&[
                    NbtField::Byte("has_precipitation", 1),
                    NbtField::F32("temperature", 0.8),
                    NbtField::F32("downfall", 0.4),
                    NbtField::Compound(
                        "effects",
                        &[
                            NbtField::I32("sky_color", 7_907_327),
                            NbtField::I32("water_fog_color", 329_011),
                            NbtField::I32("fog_color", 12_638_463),
                            NbtField::I32("water_color", 4_159_204),
                        ],
                    ),
                ]),
            )],
        },
        RegistryDataS2C {
            registry_id: "minecraft:damage_type".to_owned(),
            entries: [
                "minecraft:generic",
                "minecraft:in_fire",
                "minecraft:on_fire",
                "minecraft:lava",
                "minecraft:fall",
                "minecraft:drown",
                "minecraft:starve",
                "minecraft:cactus",
                "minecraft:out_of_world",
                "minecraft:player_attack",
                "minecraft:mob_attack",
                "minecraft:arrow",
                "minecraft:explosion",
                "minecraft:magic",
                "minecraft:wither",
                "minecraft:dragon_breath",
                "minecraft:generic_kill",
            ]
            .iter()
            .map(|&id| damage(id))
            .collect(),
        },
        RegistryDataS2C {
            registry_id: "minecraft:wolf_variant".to_owned(),
            entries: vec![entry(
                "minecraft:pale",
                anon_compound(&[
                    NbtField::Str("wild_texture", "minecraft:entity/wolf/wolf_wild"),
                    NbtField::Str("tame_texture", "minecraft:entity/wolf/wolf"),
                    NbtField::Str("angry_texture", "minecraft:entity/wolf/wolf_angry"),
                    NbtField::StringList(
                        "biomes",
                        &[
                            "minecraft:plains",
                            "minecraft:taiga",
                            "minecraft:old_growth_pine_taiga",
                        ],
                    ),
                ]),
            )],
        },
        RegistryDataS2C {
            registry_id: "minecraft:painting_variant".to_owned(),
            entries: vec![entry(
                "minecraft:kebab",
                anon_compound(&[
                    NbtField::Str("asset_id", "minecraft:kebab"),
                    NbtField::I32("width", 1),
                    NbtField::I32("height", 1),
                ]),
            )],
        },
        RegistryDataS2C {
            registry_id: "minecraft:chat_type".to_owned(),
            entries: vec![entry(
                "minecraft:chat",
                anon_compound(&[
                    NbtField::Compound(
                        "chat",
                        &[NbtField::Str("translation_key", "chat.type.text")],
                    ),
                    NbtField::Compound(
                        "narration",
                        &[NbtField::Str("translation_key", "chat.type.narration")],
                    ),
                ]),
            )],
        },
        RegistryDataS2C {
            registry_id: "minecraft:trim_pattern".to_owned(),
            entries: vec![entry(
                "minecraft:coast",
                anon_compound(&[
                    NbtField::Str("asset_id", "minecraft:coast"),
                    NbtField::Str("template_item", "minecraft:iron_axe"),
                    NbtField::Compound("description", &[NbtField::Str("text", "")]),
                    NbtField::Bool("decal", false),
                ]),
            )],
        },
        RegistryDataS2C {
            registry_id: "minecraft:trim_material".to_owned(),
            entries: vec![entry(
                "minecraft:iron",
                anon_compound(&[
                    NbtField::Str("asset_name", "minecraft:iron"),
                    NbtField::Str("ingredient", "minecraft:iron_ingot"),
                    NbtField::F32("item_model_index", 1.0),
                    NbtField::Compound("description", &[NbtField::Str("text", "")]),
                ]),
            )],
        },
        RegistryDataS2C {
            registry_id: "minecraft:banner_pattern".to_owned(),
            entries: vec![entry(
                "minecraft:base",
                anon_compound(&[
                    NbtField::Str("asset_id", "minecraft:base"),
                    NbtField::Str("translation_key", "block.minecraft.banner.base"),
                ]),
            )],
        },
        RegistryDataS2C {
            registry_id: "minecraft:enchantment".to_owned(),
            entries: vec![entry(
                "minecraft:unbreaking",
                anon_compound(&[NbtField::Compound(
                    "description",
                    &[NbtField::Str(
                        "translate",
                        "enchantment.minecraft.unbreaking",
                    )],
                )]),
            )],
        },
        RegistryDataS2C {
            registry_id: "minecraft:jukebox_song".to_owned(),
            entries: vec![entry(
                "minecraft:13",
                anon_compound(&[
                    NbtField::Str("sound_event", "minecraft:jukebox.click"),
                    NbtField::Compound(
                        "description",
                        &[NbtField::Str("translate", "jukebox_song.minecraft.13")],
                    ),
                    NbtField::F32("length_in_seconds", 178.0),
                    NbtField::I32("comparator_output", 6),
                ]),
            )],
        },
    ];
    // Fail closed if any hand-built entry above is malformed.
    debug_assert!(registries.iter().all(|registry| {
        registry.entries.iter().all(|e| {
            e.nbt_data
                .as_ref()
                .is_some_and(|nbt| validate_anonymous_nbt(nbt).is_ok())
        })
    }));
    registries
}

/// All 11 official Vanilla 1.21.1 built-in registries with no NBT
/// data (`has_data = false`), for clients that selected the
/// `minecraft:core` `1.21.1` known pack: the client loads entry data
/// from its own `client.jar` instead of the wire.
pub fn full_vanilla_1_21_1_registries_known_pack() -> Vec<RegistryDataS2C> {
    fn bare(ids: &[&str]) -> Vec<RegistryEntry> {
        ids.iter()
            .map(|id| RegistryEntry {
                id: format!("minecraft:{id}"),
                nbt_data: None,
            })
            .collect()
    }
    fn registry(registry_id: &str, ids: &[&str]) -> RegistryDataS2C {
        RegistryDataS2C {
            registry_id: registry_id.to_owned(),
            entries: bare(ids),
        }
    }
    let mut biomes = vec!["plains"];
    biomes.extend([
        "badlands",
        "bamboo_jungle",
        "basalt_deltas",
        "beach",
        "birch_forest",
        "cherry_grove",
        "cold_ocean",
        "crimson_forest",
        "dark_forest",
        "deep_cold_ocean",
        "deep_dark",
        "deep_frozen_ocean",
        "deep_lukewarm_ocean",
        "deep_ocean",
        "desert",
        "dripstone_caves",
        "end_barrens",
        "end_highlands",
        "end_midlands",
        "eroded_badlands",
        "flower_forest",
        "forest",
        "frozen_ocean",
        "frozen_peaks",
        "frozen_river",
        "grove",
        "ice_spikes",
        "jagged_peaks",
        "jungle",
        "lukewarm_ocean",
        "lush_caves",
        "mangrove_swamp",
        "meadow",
        "mushroom_fields",
        "nether_wastes",
        "ocean",
        "old_growth_birch_forest",
        "old_growth_pine_taiga",
        "old_growth_spruce_taiga",
        "river",
        "savanna",
        "savanna_plateau",
        "small_end_islands",
        "snowy_beach",
        "snowy_plains",
        "snowy_slopes",
        "snowy_taiga",
        "soul_sand_valley",
        "sparse_jungle",
        "stony_peaks",
        "stony_shore",
        "sunflower_plains",
        "swamp",
        "taiga",
        "the_end",
        "the_void",
        "warm_ocean",
        "warped_forest",
        "windswept_forest",
        "windswept_gravelly_hills",
        "windswept_hills",
        "windswept_savanna",
        "wooded_badlands",
    ]);
    vec![
        registry(
            "minecraft:dimension_type",
            &["overworld", "overworld_caves", "the_end", "the_nether"],
        ),
        registry("minecraft:worldgen/biome", &biomes),
        registry(
            "minecraft:damage_type",
            &[
                "arrow",
                "bad_respawn_point",
                "cactus",
                "campfire",
                "cramming",
                "dragon_breath",
                "drown",
                "dry_out",
                "explosion",
                "fall",
                "falling_anvil",
                "falling_block",
                "falling_stalactite",
                "fireball",
                "fireworks",
                "fly_into_wall",
                "freeze",
                "generic",
                "generic_kill",
                "hot_floor",
                "in_fire",
                "in_wall",
                "indirect_magic",
                "lava",
                "lightning_bolt",
                "magic",
                "mob_attack",
                "mob_attack_no_aggro",
                "mob_projectile",
                "on_fire",
                "out_of_world",
                "outside_border",
                "player_attack",
                "player_explosion",
                "sonic_boom",
                "spit",
                "stalagmite",
                "starve",
                "sting",
                "sweet_berry_bush",
                "thorns",
                "thrown",
                "trident",
                "unattributed_fireball",
                "wind_charge",
                "wither",
                "wither_skull",
            ],
        ),
        registry(
            "minecraft:wolf_variant",
            &[
                "ashen", "black", "chestnut", "pale", "rusty", "snowy", "spotted", "striped",
                "woods",
            ],
        ),
        registry(
            "minecraft:painting_variant",
            &[
                "alban",
                "aztec",
                "aztec2",
                "backyard",
                "baroque",
                "bomb",
                "bouquet",
                "burning_skull",
                "bust",
                "cavebird",
                "changing",
                "cotan",
                "courbet",
                "creebet",
                "donkey_kong",
                "earth",
                "endboss",
                "fern",
                "fighters",
                "finding",
                "fire",
                "graham",
                "humble",
                "kebab",
                "lowmist",
                "match",
                "meditative",
                "orb",
                "owlemons",
                "passage",
                "pigscene",
                "plant",
                "pointer",
                "pond",
                "pool",
                "prairie_ride",
                "sea",
                "skeleton",
                "skull_and_roses",
                "stage",
                "sunflowers",
                "sunset",
                "tides",
                "unpacked",
                "void",
                "wanderer",
                "wasteland",
                "water",
                "wind",
                "wither",
            ],
        ),
        registry(
            "minecraft:chat_type",
            &[
                "chat",
                "emote_command",
                "msg_command_incoming",
                "msg_command_outgoing",
                "say_command",
                "team_msg_command_incoming",
                "team_msg_command_outgoing",
            ],
        ),
        registry(
            "minecraft:trim_pattern",
            &[
                "bolt",
                "coast",
                "dune",
                "eye",
                "flow",
                "host",
                "raiser",
                "rib",
                "sentry",
                "shaper",
                "silence",
                "snout",
                "spire",
                "tide",
                "vex",
                "ward",
                "wayfinder",
                "wild",
            ],
        ),
        registry(
            "minecraft:trim_material",
            &[
                "amethyst",
                "copper",
                "diamond",
                "emerald",
                "gold",
                "iron",
                "lapis",
                "netherite",
                "quartz",
                "redstone",
            ],
        ),
        registry(
            "minecraft:banner_pattern",
            &[
                "base",
                "border",
                "bricks",
                "circle",
                "creeper",
                "cross",
                "curly_border",
                "diagonal_left",
                "diagonal_right",
                "diagonal_up_left",
                "diagonal_up_right",
                "flow",
                "flower",
                "globe",
                "gradient",
                "gradient_up",
                "guster",
                "half_horizontal",
                "half_horizontal_bottom",
                "half_vertical",
                "half_vertical_right",
                "mojang",
                "piglin",
                "rhombus",
                "skull",
                "small_stripes",
                "square_bottom_left",
                "square_bottom_right",
                "square_top_left",
                "square_top_right",
                "straight_cross",
                "stripe_bottom",
                "stripe_center",
                "stripe_downleft",
                "stripe_downright",
                "stripe_left",
                "stripe_middle",
                "stripe_right",
                "stripe_top",
                "triangle_bottom",
                "triangle_top",
                "triangles_bottom",
                "triangles_top",
            ],
        ),
        registry(
            "minecraft:enchantment",
            &[
                "aqua_affinity",
                "bane_of_arthropods",
                "binding_curse",
                "blast_protection",
                "breach",
                "channeling",
                "density",
                "depth_strider",
                "efficiency",
                "feather_falling",
                "fire_aspect",
                "fire_protection",
                "flame",
                "fortune",
                "frost_walker",
                "impaling",
                "infinity",
                "knockback",
                "looting",
                "loyalty",
                "luck_of_the_sea",
                "lure",
                "mending",
                "multishot",
                "piercing",
                "power",
                "projectile_protection",
                "protection",
                "punch",
                "quick_charge",
                "respiration",
                "riptide",
                "sharpness",
                "silk_touch",
                "smite",
                "soul_speed",
                "sweeping_edge",
                "swift_sneak",
                "thorns",
                "unbreaking",
                "vanishing_curse",
                "wind_burst",
            ],
        ),
        registry(
            "minecraft:jukebox_song",
            &[
                "11",
                "13",
                "5",
                "blocks",
                "cat",
                "chirp",
                "creator",
                "creator_music_box",
                "far",
                "mall",
                "mellohi",
                "otherside",
                "pigstep",
                "precipice",
                "relic",
                "stal",
                "strad",
                "wait",
                "ward",
            ],
        ),
    ]
}

/// One tag: a name and its numeric registry entry ids.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TagEntry {
    /// Tag name, e.g. `minecraft:blocks`.
    pub name: String,
    /// Registry entry ids in this tag.
    pub ids: Vec<i32>,
}

fn write_tag_entry(w: &mut WireWriter, tag: &TagEntry) {
    w.write_string(&tag.name);
    write_count(w, tag.ids.len());
    for id in &tag.ids {
        w.write_varint(*id);
    }
}

fn read_tag_entry(r: &mut WireReader<'_>) -> Result<TagEntry, ProtoError> {
    let name = r.read_string()?;
    let count = read_count(r)?;
    let mut ids = Vec::new();
    for _ in 0..count {
        ids.push(r.read_varint()?);
    }
    Ok(TagEntry { name, ids })
}

impl TagEntry {
    /// Encodes name, id count, and VarInt ids.
    pub fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        write_tag_entry(&mut w, self);
        w.into_bytes()
    }

    /// Decodes one tag, rejecting truncation and trailing bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let tag = read_tag_entry(&mut r)?;
        finish(&r)?;
        Ok(tag)
    }
}

/// Clientbound Update Tags (Configuration S2C `0x0D`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UpdateTagsS2C {
    /// Per-registry tag lists.
    pub registries: Vec<(String, Vec<TagEntry>)>,
}

impl Packet for UpdateTagsS2C {
    const ID: i32 = 0x0D;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        write_count(&mut w, self.registries.len());
        for (registry_id, tags) in &self.registries {
            w.write_string(registry_id);
            write_count(&mut w, tags.len());
            for tag in tags {
                write_tag_entry(&mut w, tag);
            }
        }
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let registry_count = read_count(&mut r)?;
        let mut registries = Vec::new();
        for _ in 0..registry_count {
            let registry_id = r.read_string()?;
            let tag_count = read_count(&mut r)?;
            let mut tags = Vec::new();
            for _ in 0..tag_count {
                tags.push(read_tag_entry(&mut r)?);
            }
            registries.push((registry_id, tags));
        }
        finish(&r)?;
        Ok(Self { registries })
    }
}

/// Clientbound Login (Play S2C `0x2B`): full exact 1.21.1 layout.
/// `has_death_location` is the presence flag from the specified layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VanillaPlayLoginS2C {
    /// Assigned player entity id.
    pub entity_id: i32,
    /// Whether the world is hardcore.
    pub is_hardcore: bool,
    /// Dimension identifiers the player may be in.
    pub dimension_names: Vec<String>,
    /// Max players on the server.
    pub max_players: i32,
    /// View distance in chunks.
    pub view_distance: i32,
    /// Simulation distance in chunks.
    pub simulation_distance: i32,
    /// Whether debug info is reduced.
    pub reduced_debug_info: bool,
    /// Whether the respawn screen is enabled.
    pub enable_respawn_screen: bool,
    /// Whether crafting is limited.
    pub do_limited_crafting: bool,
    /// Dimension type registry id.
    pub dimension_type_id: i32,
    /// Current dimension identifier.
    pub dimension_name: String,
    /// Hashed world seed.
    pub hashed_seed: i64,
    /// Current game mode (0 survival, 1 creative, 2 adventure, 3 spectator).
    pub game_mode: u8,
    /// Previous game mode, or -1 for none.
    pub previous_game_mode: i8,
    /// Whether the world is a debug world.
    pub is_debug: bool,
    /// Whether the world is flat.
    pub is_flat: bool,
    /// Whether a death location is present.
    pub has_death_location: bool,
    /// Portal cooldown in ticks.
    pub portal_cooldown: i32,
    /// Whether secure chat is enforced.
    pub enforces_secure_chat: bool,
}

impl Packet for VanillaPlayLoginS2C {
    const ID: i32 = 0x2B;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_i32(self.entity_id);
        w.write_bool(self.is_hardcore);
        write_count(&mut w, self.dimension_names.len());
        for name in &self.dimension_names {
            w.write_string(name);
        }
        w.write_varint(self.max_players);
        w.write_varint(self.view_distance);
        w.write_varint(self.simulation_distance);
        w.write_bool(self.reduced_debug_info);
        w.write_bool(self.enable_respawn_screen);
        w.write_bool(self.do_limited_crafting);
        w.write_varint(self.dimension_type_id);
        w.write_string(&self.dimension_name);
        w.write_i64(self.hashed_seed);
        w.write_u8(self.game_mode);
        w.write_u8(self.previous_game_mode.cast_unsigned());
        w.write_bool(self.is_debug);
        w.write_bool(self.is_flat);
        w.write_bool(self.has_death_location);
        w.write_varint(self.portal_cooldown);
        w.write_bool(self.enforces_secure_chat);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let entity_id = r.read_i32()?;
        let is_hardcore = r.read_bool()?;
        let count = read_count(&mut r)?;
        let mut dimension_names = Vec::new();
        for _ in 0..count {
            dimension_names.push(r.read_string()?);
        }
        let packet = Self {
            entity_id,
            is_hardcore,
            dimension_names,
            max_players: r.read_varint()?,
            view_distance: r.read_varint()?,
            simulation_distance: r.read_varint()?,
            reduced_debug_info: r.read_bool()?,
            enable_respawn_screen: r.read_bool()?,
            do_limited_crafting: r.read_bool()?,
            dimension_type_id: r.read_varint()?,
            dimension_name: r.read_string()?,
            hashed_seed: r.read_i64()?,
            game_mode: r.read_u8()?,
            previous_game_mode: r.read_u8()?.cast_signed(),
            is_debug: r.read_bool()?,
            is_flat: r.read_bool()?,
            has_death_location: r.read_bool()?,
            portal_cooldown: r.read_varint()?,
            enforces_secure_chat: r.read_bool()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Serverbound Player Action (Play C2S `0x24`): block breaking etc.
/// Status 0 = start destroy, 1 = abort destroying, 2 = finish destroy,
/// 3 = drop stack, 4 = drop item, 5 = release use item, 6 = swap item
/// with offhand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerActionC2S {
    /// Action status.
    pub status: i32,
    /// Target block position.
    pub location: BlockPos,
    /// Face clicked as an unsigned byte.
    pub face: u8,
    /// Block-change sequence acknowledged by the server.
    pub sequence: i32,
}

impl Packet for PlayerActionC2S {
    const ID: i32 = 0x24;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_varint(self.status);
        w.write_block_pos(self.location);
        w.write_u8(self.face);
        w.write_varint(self.sequence);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            status: r.read_varint()?,
            location: r.read_block_pos()?,
            face: r.read_u8()?,
            sequence: r.read_varint()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Serverbound Use Item On (Play C2S `0x38`): block placement and
/// right-click block interaction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UseItemOnC2S {
    /// Hand used (0 = main, 1 = offhand).
    pub hand: i32,
    /// Target block position.
    pub location: BlockPos,
    /// Face clicked.
    pub face: i32,
    /// Cursor x within the block.
    pub cursor_x: f32,
    /// Cursor y within the block.
    pub cursor_y: f32,
    /// Cursor z within the block.
    pub cursor_z: f32,
    /// Whether the cursor is inside the block.
    pub inside_block: bool,
    /// Block-change sequence acknowledged by the server.
    pub sequence: i32,
}

impl Packet for UseItemOnC2S {
    const ID: i32 = 0x38;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_varint(self.hand);
        w.write_block_pos(self.location);
        w.write_varint(self.face);
        w.write_f32(self.cursor_x);
        w.write_f32(self.cursor_y);
        w.write_f32(self.cursor_z);
        w.write_bool(self.inside_block);
        w.write_varint(self.sequence);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            hand: r.read_varint()?,
            location: r.read_block_pos()?,
            face: r.read_varint()?,
            cursor_x: r.read_f32()?,
            cursor_y: r.read_f32()?,
            cursor_z: r.read_f32()?,
            inside_block: r.read_bool()?,
            sequence: r.read_varint()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Clientbound Acknowledge Block Change (Play S2C `0x05`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AcknowledgeBlockChangeS2C {
    /// Sequence of the client block change being acknowledged.
    pub sequence: i32,
}

impl Packet for AcknowledgeBlockChangeS2C {
    const ID: i32 = 0x05;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_varint(self.sequence);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            sequence: r.read_varint()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Clientbound System Chat Message (Play S2C `0x6C`): an anonymous
/// network-NBT chat component plus the overlay (action-bar) flag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemChatMessageS2C {
    /// Anonymous network-NBT component bytes (`0x0A ... 0x00`).
    pub content_nbt: Vec<u8>,
    /// Whether shown in the overlay (action bar) instead of chat.
    pub overlay: bool,
}

impl SystemChatMessageS2C {
    /// Builds a plain-text system message. Encodes a valid anonymous
    /// network-NBT text compound: `0x0A`, a string tag named `text`,
    /// then the `0x00` terminator.
    pub fn from_plain_text(msg: &str, overlay: bool) -> Self {
        let mut value = Vec::new();
        for ch in msg.chars() {
            let mut unit = Vec::new();
            write_modified_utf8(&mut unit, ch);
            if value.len() + unit.len() > u16::MAX as usize {
                break;
            }
            value.extend_from_slice(&unit);
        }
        let mut nbt = Vec::with_capacity(value.len() + 16);
        nbt.push(10);
        nbt.push(8);
        nbt.extend_from_slice(&4u16.to_be_bytes());
        nbt.extend_from_slice(b"text");
        nbt.extend_from_slice(&(value.len() as u16).to_be_bytes());
        nbt.extend_from_slice(&value);
        nbt.push(0);
        Self {
            content_nbt: nbt,
            overlay,
        }
    }
}

impl Packet for SystemChatMessageS2C {
    const ID: i32 = 0x6C;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_raw(&self.content_nbt);
        w.write_bool(self.overlay);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut c = SliceCursor::new(bytes);
        let content_nbt = c.read_nbt_root()?;
        let overlay = c.read_bool()?;
        c.ensure_done()?;
        Ok(Self {
            content_nbt,
            overlay,
        })
    }
}

/// Serverbound Chat Command (Play C2S `0x04`): a `/`-less command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatCommandC2S {
    /// Command text without the leading slash, e.g. `say hello`.
    pub command: String,
}

impl Packet for ChatCommandC2S {
    const ID: i32 = 0x04;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_string(&self.command);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            command: r.read_string()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Serverbound Set Player Position and Rotation (Play C2S `0x1B`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SetPlayerPositionAndRotationC2S {
    /// Player x coordinate.
    pub x: f64,
    /// Player y coordinate.
    pub y: f64,
    /// Player z coordinate.
    pub z: f64,
    /// Player yaw in degrees.
    pub yaw: f32,
    /// Player pitch in degrees.
    pub pitch: f32,
    /// Whether the player is on the ground.
    pub on_ground: bool,
}

impl Packet for SetPlayerPositionAndRotationC2S {
    const ID: i32 = 0x1B;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_f64(self.x);
        w.write_f64(self.y);
        w.write_f64(self.z);
        w.write_f32(self.yaw);
        w.write_f32(self.pitch);
        w.write_bool(self.on_ground);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            x: r.read_f64()?,
            y: r.read_f64()?,
            z: r.read_f64()?,
            yaw: r.read_f32()?,
            pitch: r.read_f32()?,
            on_ground: r.read_bool()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// GameEvent value that exits the "Loading terrain..." screen.
pub const GAME_EVENT_START_WAITING_FOR_LEVEL_CHUNKS: u8 = 13;

/// Clientbound Game Event (Play S2C `0x22`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GameEventS2C {
    /// Game event id.
    pub event: u8,
    /// Event value.
    pub value: f32,
}

impl Packet for GameEventS2C {
    const ID: i32 = 0x22;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_u8(self.event);
        w.write_f32(self.value);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            event: r.read_u8()?,
            value: r.read_f32()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Clientbound Chunk Batch Start (Play S2C `0x0D`): zero-byte payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ChunkBatchStartS2C;

impl Packet for ChunkBatchStartS2C {
    const ID: i32 = 0x0D;

    fn encode(&self) -> Vec<u8> {
        Vec::new()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        if bytes.is_empty() {
            Ok(Self)
        } else {
            Err(ProtoError::TrailingBytes)
        }
    }
}

/// Clientbound Chunk Batch Finished (Play S2C `0x0C`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkBatchFinishedS2C {
    /// Number of chunks in the finished batch; must be `>= 0`.
    pub batch_size: i32,
}

impl Packet for ChunkBatchFinishedS2C {
    const ID: i32 = 0x0C;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_varint(self.batch_size);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let batch_size = r.read_varint()?;
        if batch_size < 0 {
            return Err(ProtoError::InvalidData);
        }
        finish(&r)?;
        Ok(Self { batch_size })
    }
}

/// Serverbound Chunk Batch Received (Play C2S `0x08`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChunkBatchReceivedC2S {
    /// Desired chunks per tick; finite and `>= 0`.
    pub chunks_per_tick: f32,
}

impl Packet for ChunkBatchReceivedC2S {
    const ID: i32 = 0x08;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_f32(self.chunks_per_tick);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let chunks_per_tick = r.read_f32()?;
        if !chunks_per_tick.is_finite() || chunks_per_tick < 0.0 {
            return Err(ProtoError::InvalidData);
        }
        finish(&r)?;
        Ok(Self { chunks_per_tick })
    }
}

/// Serverbound Confirm Teleportation (Play C2S `0x00`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfirmTeleportationC2S {
    /// Teleport id being confirmed.
    pub teleport_id: i32,
}

impl Packet for ConfirmTeleportationC2S {
    const ID: i32 = 0x00;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_varint(self.teleport_id);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            teleport_id: r.read_varint()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Clientbound Set Default Spawn Position (Play S2C `0x56`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SetDefaultSpawnPositionS2C {
    /// Default spawn block position.
    pub location: BlockPos,
    /// Spawn yaw angle.
    pub angle: f32,
}

impl Packet for SetDefaultSpawnPositionS2C {
    const ID: i32 = 0x56;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_block_pos(self.location);
        w.write_f32(self.angle);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            location: r.read_block_pos()?,
            angle: r.read_f32()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Clientbound Set Held Item (Play S2C `0x53`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetHeldItemS2C {
    /// Hotbar slot, `0..=8`.
    pub slot: u8,
}

impl Packet for SetHeldItemS2C {
    const ID: i32 = 0x53;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_u8(self.slot);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let slot = r.read_u8()?;
        if slot > 8 {
            return Err(ProtoError::InvalidData);
        }
        finish(&r)?;
        Ok(Self { slot })
    }
}

/// Clientbound Keep Alive (Play S2C `0x26`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayKeepAliveS2C {
    /// Keep-alive id the client must echo back.
    pub keep_alive_id: i64,
}

impl Packet for PlayKeepAliveS2C {
    const ID: i32 = 0x26;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_i64(self.keep_alive_id);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            keep_alive_id: r.read_i64()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Serverbound Keep Alive (Play C2S `0x18`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayKeepAliveC2S {
    /// Keep-alive id echoed from the server.
    pub keep_alive_id: i64,
}

impl Packet for PlayKeepAliveC2S {
    const ID: i32 = 0x18;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_i64(self.keep_alive_id);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            keep_alive_id: r.read_i64()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}
