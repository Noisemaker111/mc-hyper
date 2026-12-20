//! Flat SoA chunk sections/columns decoded from Anvil NBT, and their
//! 1.21.1 wire serialization.

use std::collections::HashMap;
use std::fmt;

use mchyper_core::ChunkPos;

use crate::nbt::{NbtCompound, NbtRoot, NbtTag};
use crate::palette::{
    PaletteError, encode_paletted_blocks_wire, unpack_section_indices,
    unpack_section_indices_stretched, write_var_int,
};
use crate::{SECTION_VOLUME, WorldError, pack_local};

/// Why NBT-to-chunk decoding failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChunkDecodeError {
    /// A required field was absent.
    MissingField(String),
    /// A field held an unexpected tag type.
    InvalidType {
        /// Field name (or path) that mismatched.
        field: String,
        /// What was expected.
        expected: &'static str,
    },
    /// A section's paletted container was malformed.
    Palette(PaletteError),
}

impl fmt::Display for ChunkDecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingField(field) => write!(f, "missing chunk field {field}"),
            Self::InvalidType { field, expected } => {
                write!(f, "chunk field {field} must be {expected}")
            }
            Self::Palette(err) => write!(f, "chunk palette decode failed: {err}"),
        }
    }
}

impl std::error::Error for ChunkDecodeError {}

impl From<PaletteError> for ChunkDecodeError {
    fn from(err: PaletteError) -> Self {
        Self::Palette(err)
    }
}

/// Which Anvil storage era a chunk root belongs to (1.7.10-26.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChunkStorageEra {
    /// 1.7.10-1.12.2: `Level.Sections[]` with `Blocks`/`Data`/`Add`.
    PreFlattening1_7_12,
    /// 1.13-1.15.2: `Level.Sections[]` with `Palette` + `BlockStates`,
    /// stretched (spanning) bit packing, `DataVersion < 2529`.
    FlattenedStretched1_13_15,
    /// 1.16-1.17.1: `Level.Sections[]` with `Palette` + `BlockStates`,
    /// padded (non-spanning) bit packing, `DataVersion >= 2529`.
    FlattenedPadded1_16_17,
    /// 1.18-26.3: root `sections[].block_states.{palette,data}`.
    Modern1_18Plus,
}

impl ChunkStorageEra {
    /// Stable short name for reports/logs.
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::PreFlattening1_7_12 => "pre_flattening_1_7_12",
            Self::FlattenedStretched1_13_15 => "flattened_stretched_1_13_15",
            Self::FlattenedPadded1_16_17 => "flattened_padded_1_16_17",
            Self::Modern1_18Plus => "modern_1_18_plus",
        }
    }
}

impl fmt::Display for ChunkStorageEra {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The `DataVersion` threshold where 1.16 switched paletted containers
/// from stretched to padded (non-spanning) packing.
pub const PADDED_DATA_VERSION: i32 = 2529;

/// Detects which Anvil storage era `root` belongs to, by inspecting the
/// section list structure first and the `DataVersion` second.
pub fn detect_chunk_era(root: &NbtRoot) -> Result<ChunkStorageEra, ChunkDecodeError> {
    let level = level_compound(root);
    let data_version = root_data_version(root, level).unwrap_or(0);
    if let Some(sections) = sections_list(root, level) {
        for item in &sections.items {
            let NbtTag::Compound(section) = item else {
                continue;
            };
            if section.get("Blocks").is_some() {
                return Ok(ChunkStorageEra::PreFlattening1_7_12);
            }
            if section.get("Palette").is_some() || section.get("BlockStates").is_some() {
                return Ok(flattened_era(data_version));
            }
            if section.get("block_states").is_some() {
                return Ok(ChunkStorageEra::Modern1_18Plus);
            }
        }
    }
    // No recognizable section payload: fall back to structure/version.
    if root.get("sections").is_some() {
        return Ok(ChunkStorageEra::Modern1_18Plus);
    }
    if level.is_some() {
        return Ok(match data_version {
            version if version >= PADDED_DATA_VERSION => {
                ChunkStorageEra::FlattenedPadded1_16_17
            }
            version if version >= 1451 => ChunkStorageEra::FlattenedStretched1_13_15,
            _ => ChunkStorageEra::PreFlattening1_7_12,
        });
    }
    Ok(ChunkStorageEra::Modern1_18Plus)
}

fn flattened_era(data_version: i32) -> ChunkStorageEra {
    if data_version > 0 && data_version < PADDED_DATA_VERSION {
        ChunkStorageEra::FlattenedStretched1_13_15
    } else {
        ChunkStorageEra::FlattenedPadded1_16_17
    }
}

fn level_compound(root: &NbtRoot) -> Option<&NbtCompound> {
    match root.get("Level") {
        Some(NbtTag::Compound(level)) => Some(level),
        _ => None,
    }
}

fn root_data_version(root: &NbtRoot, level: Option<&NbtCompound>) -> Option<i32> {
    optional_int(&root.value, "DataVersion")
        .or_else(|| level.and_then(|level| optional_int(level, "DataVersion")))
}

fn sections_list<'a>(
    root: &'a NbtRoot,
    level: Option<&'a NbtCompound>,
) -> Option<&'a crate::nbt::NbtList> {
    for holder in [Some(&root.value), level] {
        let Some(holder) = holder else { continue };
        for field in ["sections", "Sections"] {
            if let Some(NbtTag::List(list)) = holder.get(field) {
                return Some(list);
            }
        }
    }
    None
}

/// One block-state palette entry: a canonical block name plus sorted
/// `name=value` properties.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteEntry {
    /// Canonical name, e.g. `"minecraft:stone"`.
    pub name: String,
    /// Sorted block-state properties.
    pub properties: Vec<(String, String)>,
}

impl PaletteEntry {
    /// Creates an entry with no properties.
    pub fn plain(name: &str) -> Self {
        Self {
            name: name.to_string(),
            properties: Vec::new(),
        }
    }

    /// Whether this entry is one of the three air blocks.
    pub fn is_air(&self) -> bool {
        is_air_name(&self.name)
    }
}

/// Whether `name` is an air block name.
pub fn is_air_name(name: &str) -> bool {
    matches!(
        name,
        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
    )
}

/// A 16x16x16 section: flat SoA palette indices plus the palette itself.
#[derive(Debug, Clone, PartialEq)]
pub struct ChunkSection {
    /// Vertical section index (`Y`), e.g. `-4` for blocks `-64..-49`.
    pub section_y: i8,
    /// Palette entries; `blocks[i]` indexes into this.
    pub palette: Vec<PaletteEntry>,
    /// Flat SoA palette indices in `pack_local(x, y, z)` order.
    pub blocks: Box<[u16; SECTION_VOLUME]>,
    /// Blocks whose palette name is not an air name.
    pub non_air_count: u16,
}

impl ChunkSection {
    /// Builds a section, computing `non_air_count` from the palette.
    pub fn new(
        section_y: i8,
        palette: Vec<PaletteEntry>,
        blocks: Box<[u16; SECTION_VOLUME]>,
    ) -> Self {
        let non_air_count = count_non_air(&palette, &blocks);
        Self {
            section_y,
            palette,
            blocks,
            non_air_count,
        }
    }

    /// The palette entry at local `(x, y, z)`.
    pub fn get_block(&self, x: u8, y: u8, z: u8) -> Result<&PaletteEntry, WorldError> {
        let index = pack_local(x, y, z)?;
        let palette_index = self.blocks[index];
        self.palette
            .get(usize::from(palette_index))
            .ok_or(WorldError::OutOfRange(i32::from(palette_index)))
    }

    /// Sets the block at local `(x, y, z)` by name, reusing an existing
    /// plain palette entry or appending a new one, and keeps
    /// `non_air_count` exact.
    pub fn set_block_name(&mut self, x: u8, y: u8, z: u8, name: &str) -> Result<(), WorldError> {
        let index = pack_local(x, y, z)?;
        let old_index = usize::from(self.blocks[index]);
        let old_is_air = self
            .palette
            .get(old_index)
            .is_none_or(|entry| entry.is_air());
        let new_index = match self
            .palette
            .iter()
            .position(|entry| entry.name == name && entry.properties.is_empty())
        {
            Some(existing) => existing,
            None => {
                if self.palette.len() >= usize::from(u16::MAX) {
                    return Err(WorldError::OutOfRange(
                        i32::try_from(self.palette.len()).unwrap_or(i32::MAX),
                    ));
                }
                self.palette.push(PaletteEntry::plain(name));
                self.palette.len() - 1
            }
        };
        self.blocks[index] = u16::try_from(new_index).unwrap_or(u16::MAX);
        let new_is_air = is_air_name(name);
        let count = i32::from(self.non_air_count) + i32::from(u8::from(old_is_air))
            - i32::from(u8::from(new_is_air));
        self.non_air_count = u16::try_from(count.clamp(0, 4096)).unwrap_or_default();
        Ok(())
    }

    /// Serializes this section as a 1.21.1 wire chunk section:
    /// 2-byte big-endian `non_air_count`, paletted block container, and a
    /// single-valued biome container (plains, id 0).
    pub fn encode_wire_1_21_1<F: Fn(&str) -> i32>(&self, state_id_lookup: F) -> Vec<u8> {
        self.encode_wire_with_biome_1_21_1(state_id_lookup, 0)
    }

    /// Encode the single-biome fallback using the connection's negotiated biome ID.
    pub fn encode_wire_with_biome_1_21_1<F: Fn(&str) -> i32>(
        &self,
        state_id_lookup: F,
        biome_id: i32,
    ) -> Vec<u8> {
        self.encode_wire_states_1_21_1(|entry| state_id_lookup(&entry.name), biome_id)
    }

    /// Encode states using both the saved name and its palette properties.
    pub fn encode_wire_states_1_21_1(
        &self,
        state_id_lookup: impl Fn(&PaletteEntry) -> i32,
        biome_id: i32,
    ) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&self.non_air_count.to_be_bytes());
        let state_ids: Vec<i32> = self
            .palette
            .iter()
            .map(state_id_lookup)
            .collect();
        out.extend_from_slice(&encode_paletted_blocks_wire(&state_ids, &self.blocks));
        out.push(0u8);
        write_var_int(&mut out, biome_id);
        write_var_int(&mut out, 0);
        out
    }

    /// Encodes this section in pre-flattening (1.7.10-1.12.2) form:
    /// a compound with `Y`, `Blocks` (4096 low bytes), `Data` (2048
    /// metadata nibbles) and `Add` (2048 high block-ID nibbles), in the
    /// same `pack_local` order the legacy decoder reads. Canonical
    /// vanilla IDs come from the reverse legacy name table; anything
    /// else must use the `legacy:id_<id>_meta_<meta>` form the decoder
    /// assigns to unknown/modded IDs (such entries round-trip exactly;
    /// unknown plain names are written as air `0`).
    pub fn to_legacy_pre_flattening_nbt(&self) -> NbtTag {
        let mut blocks = vec![0i8; SECTION_VOLUME];
        let mut data = vec![0i8; SECTION_VOLUME / 2];
        let mut add = vec![0i8; SECTION_VOLUME / 2];
        for (position, &palette_index) in self.blocks.iter().enumerate() {
            let entry = self.palette.get(usize::from(palette_index));
            let (id, meta) = entry.map_or((0, 0), legacy_id_meta_of);
            blocks[position] = (id & 0xFF) as i8;
            set_nibble(&mut data, position, u16::from(meta));
            set_nibble(&mut add, position, (id >> 8) & 0x0F);
        }
        let mut section = NbtCompound::new();
        section.insert("Y", NbtTag::Byte(self.section_y));
        section.insert("Blocks", NbtTag::ByteArray(blocks));
        section.insert("Data", NbtTag::ByteArray(data));
        section.insert("Add", NbtTag::ByteArray(add));
        NbtTag::Compound(section)
    }
}

fn set_nibble(bytes: &mut [i8], position: usize, nibble: u16) {
    let value = (nibble & 0x0F) as i8;
    if position.is_multiple_of(2) {
        bytes[position / 2] |= value;
    } else {
        bytes[position / 2] |= value << 4;
    }
}

fn get_nibble(bytes: &[i8], position: usize) -> u16 {
    let byte = bytes[position / 2] as u8;
    if position.is_multiple_of(2) {
        u16::from(byte & 0x0F)
    } else {
        u16::from((byte >> 4) & 0x0F)
    }
}

/// Canonical vanilla name for a pre-flattening numeric block ID, or
/// `None` for IDs outside the common vanilla table.
pub fn legacy_block_name(id: u16) -> Option<&'static str> {
    Some(match id {
        0 => "minecraft:air",
        1 => "minecraft:stone",
        2 => "minecraft:grass_block",
        3 => "minecraft:dirt",
        4 => "minecraft:cobblestone",
        5 => "minecraft:oak_planks",
        7 => "minecraft:bedrock",
        8 | 9 => "minecraft:water",
        10 | 11 => "minecraft:lava",
        12 => "minecraft:sand",
        13 => "minecraft:gravel",
        14 => "minecraft:gold_ore",
        15 => "minecraft:iron_ore",
        16 => "minecraft:coal_ore",
        17 => "minecraft:oak_log",
        18 => "minecraft:oak_leaves",
        20 => "minecraft:glass",
        49 => "minecraft:obsidian",
        54 => "minecraft:chest",
        56 => "minecraft:diamond_ore",
        58 => "minecraft:crafting_table",
        61 | 62 => "minecraft:furnace",
        73 | 74 => "minecraft:redstone_ore",
        79 => "minecraft:ice",
        87 => "minecraft:netherrack",
        89 => "minecraft:glowstone",
        121 => "minecraft:end_stone",
        _ => return None,
    })
}

fn legacy_palette_entry(id: u16, meta: u8) -> PaletteEntry {
    match legacy_block_name(id) {
        Some(name) if meta == 0 => PaletteEntry::plain(name),
        Some(name) => PaletteEntry {
            name: name.to_string(),
            properties: vec![("meta".to_string(), meta.to_string())],
        },
        None => PaletteEntry::plain(&format!("legacy:id_{id}_meta_{meta}")),
    }
}

/// Reverse of [`legacy_palette_entry`]: the numeric `(id, meta)` a
/// palette entry encodes to in pre-flattening form. Alias IDs share a
/// name, so the first-listed ID is the canonical encoding.
fn legacy_id_meta_of(entry: &PaletteEntry) -> (u16, u8) {
    let meta_prop = entry
        .properties
        .iter()
        .find(|(key, _)| key == "meta")
        .and_then(|(_, value)| value.parse::<u8>().ok());
    if let Some(rest) = entry.name.strip_prefix("legacy:id_")
        && let Some((id, meta)) = rest.split_once("_meta_")
    {
        let parsed_id = id.parse::<u16>().unwrap_or_default();
        let parsed_meta = meta.parse::<u8>().ok().or(meta_prop).unwrap_or_default();
        return (parsed_id, parsed_meta);
    }
    let id = match entry.name.as_str() {
        "minecraft:air" => 0,
        "minecraft:stone" => 1,
        "minecraft:grass_block" => 2,
        "minecraft:dirt" => 3,
        "minecraft:cobblestone" => 4,
        "minecraft:oak_planks" => 5,
        "minecraft:bedrock" => 7,
        "minecraft:water" => 8,
        "minecraft:lava" => 10,
        "minecraft:sand" => 12,
        "minecraft:gravel" => 13,
        "minecraft:gold_ore" => 14,
        "minecraft:iron_ore" => 15,
        "minecraft:coal_ore" => 16,
        "minecraft:oak_log" => 17,
        "minecraft:oak_leaves" => 18,
        "minecraft:glass" => 20,
        "minecraft:obsidian" => 49,
        "minecraft:chest" => 54,
        "minecraft:diamond_ore" => 56,
        "minecraft:crafting_table" => 58,
        "minecraft:furnace" => 61,
        "minecraft:redstone_ore" => 73,
        "minecraft:ice" => 79,
        "minecraft:netherrack" => 87,
        "minecraft:glowstone" => 89,
        "minecraft:end_stone" => 121,
        _ => 0,
    };
    (id, meta_prop.unwrap_or_default())
}

fn count_non_air(palette: &[PaletteEntry], blocks: &[u16; SECTION_VOLUME]) -> u16 {
    let flags: Vec<bool> = palette.iter().map(|entry| !entry.is_air()).collect();
    let total: i32 = blocks
        .iter()
        .map(|&index| i32::from(flags.get(usize::from(index)).copied().unwrap_or(false)))
        .sum();
    u16::try_from(total.clamp(0, 4096)).unwrap_or_default()
}

/// A decoded chunk column: position, data version, and sections sorted
/// by `section_y` ascending.
#[derive(Debug, Clone, PartialEq)]
pub struct ChunkColumn {
    /// Chunk column position.
    pub pos: ChunkPos,
    /// Chunk `DataVersion` (0 when absent).
    pub data_version: i32,
    /// Sections sorted by `section_y` ascending.
    pub sections: Vec<ChunkSection>,
}

impl ChunkColumn {
    /// Decodes an Anvil chunk root from any era (1.7.10-26.3): modern
    /// root `sections`, `Level.Sections` (legacy `Blocks`/`Data`/`Add`
    /// or flattened `Palette`+`BlockStates`), with section contents
    /// dispatching the exact payload decoder. Modern sections without
    /// `block_states` are skipped; `Level` sections without block data
    /// become single-entry air sections.
    pub fn from_nbt(root: &NbtRoot) -> Result<Self, ChunkDecodeError> {
        Ok(Self::from_nbt_with_era(root)?.0)
    }

    /// Like [`ChunkColumn::from_nbt`], also returning the detected
    /// storage era. `from_nbt` keeps its original signature for
    /// existing callers.
    pub fn from_nbt_with_era(
        root: &NbtRoot,
    ) -> Result<(Self, ChunkStorageEra), ChunkDecodeError> {
        let era = detect_chunk_era(root)?;
        let level = level_compound(root);
        let compound = root_compound(root);
        let x = required_int_any(&root.value, compound, "xPos")?;
        let z = required_int_any(&root.value, compound, "zPos")?;
        let data_version = root_data_version(root, level).unwrap_or(0);
        let mut sections = Vec::new();
        if let Some(list) = sections_list(root, level) {
            for (position, item) in list.items.iter().enumerate() {
                let NbtTag::Compound(section) = item else {
                    return Err(ChunkDecodeError::InvalidType {
                        field: format!("sections[{position}]"),
                        expected: "a compound",
                    });
                };
                if let Some(decoded) = decode_section_any(section, era)? {
                    sections.push(decoded);
                }
            }
        }
        sections.sort_by_key(|section| section.section_y);
        Ok((
            Self {
                pos: ChunkPos::new(x, z),
                data_version,
                sections,
            },
            era,
        ))
    }

    /// The palette entry at local `(x, z)` and world `y`, if the section
    /// and position exist.
    pub fn get_block_at(&self, local_x: u8, world_y: i32, local_z: u8) -> Option<&PaletteEntry> {
        let section = self.section_at(world_y)?;
        section.get_block(local_x, local_y(world_y), local_z).ok()
    }

    /// Sets the block at local `(x, z)` and world `y` by name.
    /// Returns `false` when no such section exists.
    pub fn set_block_at(&mut self, local_x: u8, world_y: i32, local_z: u8, name: &str) -> bool {
        let Some(section_y) = section_y_of(world_y) else {
            return false;
        };
        let Some(section) = self
            .sections
            .iter_mut()
            .find(|section| section.section_y == section_y)
        else {
            return false;
        };
        section
            .set_block_name(local_x, local_y(world_y), local_z, name)
            .is_ok()
    }

    /// Serializes every section (ascending `section_y`) as consecutive
    /// 1.21.1 wire chunk sections.
    pub fn encode_all_sections_wire_1_21_1<F: Fn(&str) -> i32>(
        &self,
        state_id_lookup: F,
    ) -> Vec<u8> {
        let mut out = Vec::new();
        for section in &self.sections {
            out.extend_from_slice(&section.encode_wire_1_21_1(&state_id_lookup));
        }
        out
    }

    fn section_at(&self, world_y: i32) -> Option<&ChunkSection> {
        let section_y = section_y_of(world_y)?;
        self.sections
            .iter()
            .find(|section| section.section_y == section_y)
    }
}

fn section_y_of(world_y: i32) -> Option<i8> {
    i8::try_from(world_y.div_euclid(16)).ok()
}

fn local_y(world_y: i32) -> u8 {
    u8::try_from(world_y.rem_euclid(16)).unwrap_or_default()
}

fn root_compound(root: &NbtRoot) -> &NbtCompound {
    match root.get("sections") {
        Some(_) => &root.value,
        None => match root.get("Level") {
            Some(NbtTag::Compound(level)) => level,
            _ => &root.value,
        },
    }
}

fn optional_int(compound: &NbtCompound, field: &str) -> Option<i32> {
    match compound.get(field) {
        Some(NbtTag::Int(value)) => Some(*value),
        Some(NbtTag::Short(value)) => Some(i32::from(*value)),
        Some(NbtTag::Byte(value)) => Some(i32::from(*value)),
        Some(NbtTag::Long(value)) => i32::try_from(*value).ok(),
        _ => None,
    }
}

fn required_int(compound: &NbtCompound, field: &str) -> Result<i32, ChunkDecodeError> {
    match compound.get(field) {
        None => Err(ChunkDecodeError::MissingField(field.to_string())),
        Some(_) => optional_int(compound, field).ok_or_else(|| ChunkDecodeError::InvalidType {
            field: field.to_string(),
            expected: "an integer tag",
        }),
    }
}

fn required_int_any(
    root: &NbtCompound,
    holder: &NbtCompound,
    field: &str,
) -> Result<i32, ChunkDecodeError> {
    if let Some(value) = optional_int(holder, field) {
        return Ok(value);
    }
    if holder.get(field).is_some() {
        return Err(ChunkDecodeError::InvalidType {
            field: field.to_string(),
            expected: "an integer tag",
        });
    }
    required_int(root, field)
}

fn air_section(section_y: i8) -> ChunkSection {
    ChunkSection::new(
        section_y,
        vec![PaletteEntry::plain("minecraft:air")],
        Box::new([0u16; SECTION_VOLUME]),
    )
}

fn section_y_of_tag(section: &NbtCompound) -> Result<i8, ChunkDecodeError> {
    let y_value = required_int(section, "Y")?;
    i8::try_from(y_value).map_err(|_| ChunkDecodeError::InvalidType {
        field: "Y".to_string(),
        expected: "a byte in -128..=127",
    })
}

/// Dispatches one section by payload shape and era. Returns `None`
/// only for modern sections carrying no block data (e.g. light-only),
/// preserving the pre-existing skip behavior.
fn decode_section_any(
    section: &NbtCompound,
    era: ChunkStorageEra,
) -> Result<Option<ChunkSection>, ChunkDecodeError> {
    if section.get("Blocks").is_some() {
        return decode_legacy_section(section).map(Some);
    }
    if section.get("block_states").is_some() {
        return decode_section(section).map(Some);
    }
    if section.get("Palette").is_some() || section.get("BlockStates").is_some() {
        let stretched = era == ChunkStorageEra::FlattenedStretched1_13_15;
        return decode_level_paletted_section(section, stretched).map(Some);
    }
    match era {
        ChunkStorageEra::Modern1_18Plus => Ok(None),
        _ => Ok(Some(air_section(section_y_of_tag(section)?))),
    }
}

fn byte_array_field<'a>(
    section: &'a NbtCompound,
    field: &str,
) -> Result<Option<&'a [i8]>, ChunkDecodeError> {
    match section.get(field) {
        None => Ok(None),
        Some(NbtTag::ByteArray(values)) => Ok(Some(values.as_slice())),
        Some(_) => Err(ChunkDecodeError::InvalidType {
            field: field.to_string(),
            expected: "a byte array",
        }),
    }
}

fn decode_legacy_section(section: &NbtCompound) -> Result<ChunkSection, ChunkDecodeError> {
    let section_y = section_y_of_tag(section)?;
    let blocks = byte_array_field(section, "Blocks")?.ok_or_else(|| {
        ChunkDecodeError::MissingField("Blocks".to_string())
    })?;
    if blocks.len() != SECTION_VOLUME {
        return Err(ChunkDecodeError::InvalidType {
            field: "Blocks".to_string(),
            expected: "a 4096-byte byte array",
        });
    }
    let data = byte_array_field(section, "Data")?;
    if let Some(data) = data
        && data.len() != SECTION_VOLUME / 2
    {
        return Err(ChunkDecodeError::InvalidType {
            field: "Data".to_string(),
            expected: "a 2048-byte byte array",
        });
    }
    let add = byte_array_field(section, "Add")?;
    if let Some(add) = add
        && add.len() != SECTION_VOLUME / 2
    {
        return Err(ChunkDecodeError::InvalidType {
            field: "Add".to_string(),
            expected: "a 2048-byte byte array",
        });
    }
    let mut palette: Vec<PaletteEntry> = Vec::new();
    let mut palette_index: HashMap<(u16, u8), u16> = HashMap::new();
    let mut indices = Box::new([0u16; SECTION_VOLUME]);
    for (position, slot) in indices.iter_mut().enumerate() {
        let low = u16::from(blocks[position] as u8);
        let high = add.map_or(0, |add| get_nibble(add, position));
        let id = low | (high << 8);
        let meta = data.map_or(0, |data| get_nibble(data, position) as u8);
        let next = u16::try_from(palette.len()).unwrap_or(u16::MAX);
        let index = *palette_index.entry((id, meta)).or_insert_with(|| {
            palette.push(legacy_palette_entry(id, meta));
            next
        });
        *slot = index;
    }
    Ok(ChunkSection::new(section_y, palette, indices))
}

fn decode_level_paletted_section(
    section: &NbtCompound,
    stretched: bool,
) -> Result<ChunkSection, ChunkDecodeError> {
    let section_y = section_y_of_tag(section)?;
    let Some(palette_tag) = section.get("Palette") else {
        if section.get("BlockStates").is_some() {
            return Err(ChunkDecodeError::MissingField("Palette".to_string()));
        }
        return Ok(air_section(section_y));
    };
    let palette = decode_palette_list(palette_tag, "Palette")?;
    let data = match section.get("BlockStates") {
        None => None,
        Some(NbtTag::LongArray(values)) => Some(values.as_slice()),
        Some(_) => {
            return Err(ChunkDecodeError::InvalidType {
                field: "BlockStates".to_string(),
                expected: "a long array",
            });
        }
    };
    let blocks = if stretched {
        unpack_section_indices_stretched(palette.len(), data)?
    } else {
        unpack_section_indices(palette.len(), data)?
    };
    Ok(ChunkSection::new(section_y, palette, blocks))
}

fn decode_section(section: &NbtCompound) -> Result<ChunkSection, ChunkDecodeError> {
    let y_value = required_int(section, "Y")?;
    let section_y = i8::try_from(y_value).map_err(|_| ChunkDecodeError::InvalidType {
        field: "Y".to_string(),
        expected: "a byte in -128..=127",
    })?;
    let Some(NbtTag::Compound(block_states)) = section.get("block_states") else {
        return Err(ChunkDecodeError::InvalidType {
            field: "block_states".to_string(),
            expected: "a compound",
        });
    };
    let palette = decode_palette(block_states)?;
    let data = match block_states.get("data") {
        None => None,
        Some(NbtTag::LongArray(values)) => Some(values.as_slice()),
        Some(_) => {
            return Err(ChunkDecodeError::InvalidType {
                field: "block_states.data".to_string(),
                expected: "a long array",
            });
        }
    };
    let blocks = unpack_section_indices(palette.len(), data)?;
    Ok(ChunkSection::new(section_y, palette, blocks))
}

fn decode_palette(block_states: &NbtCompound) -> Result<Vec<PaletteEntry>, ChunkDecodeError> {
    let Some(palette_tag) = block_states.get("palette") else {
        return Err(ChunkDecodeError::MissingField(
            "block_states.palette".to_string(),
        ));
    };
    decode_palette_list(palette_tag, "block_states.palette")
}

fn decode_palette_list(
    palette_tag: &NbtTag,
    field: &str,
) -> Result<Vec<PaletteEntry>, ChunkDecodeError> {
    let NbtTag::List(list) = palette_tag else {
        return Err(ChunkDecodeError::InvalidType {
            field: field.to_string(),
            expected: "a list",
        });
    };
    let mut palette = Vec::with_capacity(list.items.len());
    for (position, item) in list.items.iter().enumerate() {
        // 26.3 palette entries are plain strings (optionally
        // `name[key=value,...]`); earlier eras use {Name, Properties}.
        if let NbtTag::String(text) = item {
            palette.push(parse_block_state_string(text, field, position)?);
            continue;
        }
        let NbtTag::Compound(entry) = item else {
            return Err(ChunkDecodeError::InvalidType {
                field: format!("{field}[{position}]"),
                expected: "a compound or block-state string",
            });
        };
        let Some(NbtTag::String(name)) = entry.get("Name") else {
            return Err(ChunkDecodeError::MissingField(format!(
                "{field}[{position}].Name"
            )));
        };
        let mut properties = Vec::new();
        if let Some(NbtTag::Compound(props)) = entry.get("Properties") {
            for (key, value) in props.entries() {
                properties.push((key.clone(), stringify_tag(value)));
            }
        }
        properties.sort_by(|a, b| a.0.cmp(&b.0));
        palette.push(PaletteEntry {
            name: name.clone(),
            properties,
        });
    }
    Ok(palette)
}

/// Parses a 26.3 string palette entry: `name` or `name[k=v,k2=v2]`.
fn parse_block_state_string(
    text: &str,
    field: &str,
    position: usize,
) -> Result<PaletteEntry, ChunkDecodeError> {
    let invalid = || ChunkDecodeError::InvalidType {
        field: format!("{field}[{position}]"),
        expected: "a block-state string",
    };
    if let Some(open) = text.find('[') {
        if !text.ends_with(']') {
            return Err(invalid());
        }
        let name = &text[..open];
        let inner = &text[open + 1..text.len() - 1];
        let mut properties = Vec::new();
        if !inner.is_empty() {
            for pair in inner.split(',') {
                let Some((key, value)) = pair.split_once('=') else {
                    return Err(invalid());
                };
                properties.push((key.to_string(), value.to_string()));
            }
        }
        properties.sort_by(|a, b| a.0.cmp(&b.0));
        return Ok(PaletteEntry {
            name: name.to_string(),
            properties,
        });
    }
    Ok(PaletteEntry::plain(text))
}

fn stringify_tag(tag: &NbtTag) -> String {
    match tag {
        NbtTag::String(value) => value.clone(),
        NbtTag::Byte(value) => value.to_string(),
        NbtTag::Short(value) => value.to_string(),
        NbtTag::Int(value) => value.to_string(),
        NbtTag::Long(value) => value.to_string(),
        other => other.describe(),
    }
}
