//! Flat SoA chunk sections/columns decoded from Anvil NBT, and their
//! 1.21.1 wire serialization.

use std::fmt;

use mchyper_core::ChunkPos;

use crate::nbt::{NbtCompound, NbtRoot, NbtTag};
use crate::palette::{
    PaletteError, encode_paletted_blocks_wire, unpack_section_indices, write_var_int,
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
        let mut out = Vec::new();
        out.extend_from_slice(&self.non_air_count.to_be_bytes());
        let state_ids: Vec<i32> = self
            .palette
            .iter()
            .map(|entry| state_id_lookup(&entry.name))
            .collect();
        out.extend_from_slice(&encode_paletted_blocks_wire(&state_ids, &self.blocks));
        out.push(0u8);
        write_var_int(&mut out, 0);
        write_var_int(&mut out, 0);
        out
    }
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
    /// Decodes a real 1.18-1.21.1 Anvil chunk root (modern root fields,
    /// with a legacy `Level` compound fallback). Sections without
    /// `block_states` are skipped.
    pub fn from_nbt(root: &NbtRoot) -> Result<Self, ChunkDecodeError> {
        let compound = root_compound(root);
        let x = required_int(compound, "xPos")?;
        let z = required_int(compound, "zPos")?;
        let data_version = optional_int(compound, "DataVersion").unwrap_or(0);
        let mut sections = Vec::new();
        if let Some(list_tag) = compound.get("sections") {
            let NbtTag::List(list) = list_tag else {
                return Err(ChunkDecodeError::InvalidType {
                    field: "sections".to_string(),
                    expected: "a list",
                });
            };
            for (position, item) in list.items.iter().enumerate() {
                let NbtTag::Compound(section) = item else {
                    return Err(ChunkDecodeError::InvalidType {
                        field: format!("sections[{position}]"),
                        expected: "a compound",
                    });
                };
                if section.get("block_states").is_none() {
                    continue;
                }
                sections.push(decode_section(section)?);
            }
        }
        sections.sort_by_key(|section| section.section_y);
        Ok(Self {
            pos: ChunkPos::new(x, z),
            data_version,
            sections,
        })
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
    let NbtTag::List(list) = palette_tag else {
        return Err(ChunkDecodeError::InvalidType {
            field: "block_states.palette".to_string(),
            expected: "a list",
        });
    };
    let mut palette = Vec::with_capacity(list.items.len());
    for (position, item) in list.items.iter().enumerate() {
        let NbtTag::Compound(entry) = item else {
            return Err(ChunkDecodeError::InvalidType {
                field: format!("block_states.palette[{position}]"),
                expected: "a compound",
            });
        };
        let Some(NbtTag::String(name)) = entry.get("Name") else {
            return Err(ChunkDecodeError::MissingField(format!(
                "block_states.palette[{position}].Name"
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
