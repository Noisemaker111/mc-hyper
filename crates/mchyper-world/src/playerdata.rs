//! Pure-Rust `playerdata/<uuid>.dat` codec with zero modded-tag loss.
//!
//! Reads and atomically writes GZip-compressed (or raw `0x0A`) player NBT
//! saves across Minecraft eras (1.7.10–26.x), handling both 1.21+
//! `count: Int` + `components` and legacy `Count: Byte` + `tag` item
//! formats while retaining the full `raw_root` so surgical Copy-on-Write
//! updates never drop `ForgeData`, `neoforge:attachments`, `abilities`,
//! `recipeBook`, or any unknown modded player/item data.

use std::fmt;
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;

use crate::nbt::{NbtCompound, NbtError, NbtList, NbtRoot, NbtTag, decode_nbt, encode_nbt};

/// First `DataVersion` (1.20.5) where inventory items switched from
/// `Count: Byte` + `tag` to `count: Int` + `components`.
const MODERN_ITEM_DATA_VERSION: i32 = 3837;

/// Why reading, decoding, or saving a `playerdata/<uuid>.dat` file failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayerDataError {
    /// Filesystem read, write, sync, or atomic rename failed.
    Io(String),
    /// GZip decompression or compression failed.
    Gzip(String),
    /// Input bytes were neither GZip (`1f 8b`) nor raw NBT (`0a`).
    InvalidHeader,
    /// Binary NBT decoding failed.
    Nbt(NbtError),
    /// A playerdata or item tag had an unexpected NBT type or shape.
    InvalidField {
        /// Dotted field path or tag name that failed validation.
        field: String,
        /// Explanation of the structural mismatch.
        reason: String,
    },
}

impl fmt::Display for PlayerDataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(msg) => write!(f, "playerdata io failed: {msg}"),
            Self::Gzip(msg) => write!(f, "playerdata gzip failed: {msg}"),
            Self::InvalidHeader => {
                write!(f, "playerdata bytes are neither gzip nor raw NBT (0x0a)")
            }
            Self::Nbt(err) => write!(f, "playerdata NBT decode failed: {err}"),
            Self::InvalidField { field, reason } => {
                write!(f, "invalid playerdata field {field}: {reason}")
            }
        }
    }
}

impl std::error::Error for PlayerDataError {}

impl From<NbtError> for PlayerDataError {
    fn from(err: NbtError) -> Self {
        Self::Nbt(err)
    }
}

/// One item stack inside `Inventory` or `EnderItems`, preserving all
/// 1.21+ `components`, legacy `tag`/`Damage`, and arbitrary modded sub-tags.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerItemStack {
    /// Inventory/ender-chest slot byte (`Slot`).
    pub slot: i8,
    /// Namespaced item registry id (`id`), e.g. `"mekanism:atomic_disassembler"`.
    pub id: String,
    /// Stack size (`count: Int` on 1.20.5+, `Count: Byte` on pre-1.20.5).
    pub count: i32,
    /// Every other tag in the item compound (`components`, `tag`, `Damage`, etc.)
    /// preserved verbatim in original order.
    pub extra_tags: Vec<(String, NbtTag)>,
}

/// Parsed `playerdata/<uuid>.dat` save backed by the complete original `NbtRoot`.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerSave {
    /// World coordinates (`Pos`: `[x, y, z]`).
    pub pos: [f64; 3],
    /// Look angles (`Rotation`: `[yaw, pitch]`).
    pub rotation: [f32; 2],
    /// Dimension registry id (`Dimension`, mapping legacy `-1/0/1` cleanly).
    pub dimension: String,
    /// Player gamemode (`playerGameType`).
    pub game_type: i32,
    /// Current health (`Health`).
    pub health: f32,
    /// Hunger level (`foodLevel`).
    pub food_level: i32,
    /// Experience level (`XpLevel`).
    pub xp_level: i32,
    /// Experience bar progress in `0.0..1.0` (`XpP`).
    pub xp_progress: f32,
    /// Selected hotbar slot `0..=8` (`SelectedItemSlot`).
    pub selected_item_slot: i32,
    /// Main inventory, armor, and offhand stacks (`Inventory`).
    pub inventory: Vec<PlayerItemStack>,
    /// Ender chest stacks (`EnderItems`).
    pub ender_items: Vec<PlayerItemStack>,
    /// Complete original NBT root retained for surgical CoW saving.
    pub raw_root: NbtRoot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ItemCountStyle {
    ModernInt,
    LegacyByte,
}

impl PlayerSave {
    /// Reads and parses a `playerdata/<uuid>.dat` file from disk.
    pub fn read_from_file(path: &Path) -> Result<Self, PlayerDataError> {
        let bytes = std::fs::read(path).map_err(|err| PlayerDataError::Io(err.to_string()))?;
        Self::from_gzip_bytes(&bytes)
    }

    /// Parses `playerdata/<uuid>.dat` bytes: GZip-compressed NBT (`1f 8b`) or
    /// raw uncompressed NBT (`0a`). Fails closed on corrupt or truncated input.
    pub fn from_gzip_bytes(bytes: &[u8]) -> Result<Self, PlayerDataError> {
        let root = if bytes.starts_with(&[0x1f, 0x8b]) {
            let mut decoder = GzDecoder::new(bytes);
            let mut raw = Vec::new();
            decoder
                .read_to_end(&mut raw)
                .map_err(|err| PlayerDataError::Gzip(err.to_string()))?;
            decode_nbt(&raw)?
        } else if bytes.first() == Some(&0x0a) {
            decode_nbt(bytes)?
        } else {
            return Err(PlayerDataError::InvalidHeader);
        };
        Self::from_root(root)
    }

    /// Extracts typed player fields from a decoded root NBT compound while
    /// retaining `raw_root` in full.
    pub fn from_root(root: NbtRoot) -> Result<Self, PlayerDataError> {
        let c = &root.value;
        let pos = parse_pos(c.get("Pos"))?;
        let rotation = parse_rotation(c.get("Rotation"))?;
        let dimension = parse_dimension(c.get("Dimension"))?;
        let game_type = parse_optional_int(c, "playerGameType")?.unwrap_or(0);
        let health = parse_optional_float(c, "Health")?.unwrap_or(20.0);
        let food_level = parse_optional_int(c, "foodLevel")?.unwrap_or(20);
        let xp_level = parse_optional_int(c, "XpLevel")?.unwrap_or(0);
        let xp_progress = parse_optional_float(c, "XpP")?.unwrap_or(0.0);
        let selected_item_slot = parse_optional_int(c, "SelectedItemSlot")?.unwrap_or(0);
        let inventory = parse_item_list(c.get("Inventory"), "Inventory")?;
        let ender_items = parse_item_list(c.get("EnderItems"), "EnderItems")?;

        Ok(Self {
            pos,
            rotation,
            dimension,
            game_type,
            health,
            food_level,
            xp_level,
            xp_progress,
            selected_item_slot,
            inventory,
            ender_items,
            raw_root: root,
        })
    }

    /// Sums the item counts across [`Self::inventory`] as a conservation check.
    pub fn total_inventory_items(&self) -> i64 {
        self.inventory
            .iter()
            .map(|item| i64::from(item.count))
            .sum()
    }

    /// Surgically patches only the core player fields (`Pos`, `Rotation`,
    /// `Dimension`, `playerGameType`, `Health`, `foodLevel`, `XpLevel`, `XpP`,
    /// `SelectedItemSlot`, `Inventory`, `EnderItems`) inside a clone of
    /// `raw_root` and encodes the result as GZip-compressed NBT.
    pub fn apply_to_root_and_encode_gzip(&self) -> Result<Vec<u8>, PlayerDataError> {
        let mut root = self.raw_root.clone();
        let default_item_style = infer_root_item_style(&self.raw_root);

        root.value.insert(
            "Pos",
            NbtTag::List(NbtList::new(
                6,
                vec![
                    NbtTag::Double(self.pos[0]),
                    NbtTag::Double(self.pos[1]),
                    NbtTag::Double(self.pos[2]),
                ],
            )),
        );
        root.value.insert(
            "Rotation",
            NbtTag::List(NbtList::new(
                5,
                vec![
                    NbtTag::Float(self.rotation[0]),
                    NbtTag::Float(self.rotation[1]),
                ],
            )),
        );
        root.value.insert(
            "Dimension",
            encode_dimension(self.raw_root.get("Dimension"), &self.dimension),
        );
        root.value
            .insert("playerGameType", NbtTag::Int(self.game_type));
        root.value.insert("Health", NbtTag::Float(self.health));
        root.value.insert("foodLevel", NbtTag::Int(self.food_level));
        root.value.insert("XpLevel", NbtTag::Int(self.xp_level));
        root.value.insert("XpP", NbtTag::Float(self.xp_progress));
        root.value
            .insert("SelectedItemSlot", NbtTag::Int(self.selected_item_slot));

        let inv_empty_type = empty_list_elem_type(self.raw_root.get("Inventory"));
        let ender_empty_type = empty_list_elem_type(self.raw_root.get("EnderItems"));
        root.value.insert(
            "Inventory",
            encode_item_list(&self.inventory, inv_empty_type, default_item_style),
        );
        root.value.insert(
            "EnderItems",
            encode_item_list(&self.ender_items, ender_empty_type, default_item_style),
        );

        let nbt_bytes = encode_nbt(&root);
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder
            .write_all(&nbt_bytes)
            .map_err(|err| PlayerDataError::Gzip(err.to_string()))?;
        encoder
            .finish()
            .map_err(|err| PlayerDataError::Gzip(err.to_string()))
    }

    /// Atomically writes the player save to `path` via `<path>.tmp.<pid>`,
    /// `sync_all`, and `fs::rename`.
    pub fn save_atomic(&self, path: &Path) -> Result<(), PlayerDataError> {
        let encoded = self.apply_to_root_and_encode_gzip()?;
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .map_err(|err| PlayerDataError::Io(err.to_string()))?;
        }
        let mut tmp_os = path.as_os_str().to_os_string();
        tmp_os.push(format!(".tmp.{}", std::process::id()));
        let tmp_path = PathBuf::from(tmp_os);
        write_atomic(&tmp_path, path, &encoded)
    }
}

/// Returns a deterministic, sorted list of `world_dir/playerdata/*.dat` files.
/// Returns an empty list if `world_dir/playerdata` does not exist yet, and
/// returns `Err(NotFound)` if `world_dir` itself does not exist.
pub fn discover_playerdata_files(world_dir: &Path) -> Result<Vec<PathBuf>, io::Error> {
    if !world_dir.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("world directory {} does not exist", world_dir.display()),
        ));
    }
    let playerdata_dir = world_dir.join("playerdata");
    if !playerdata_dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&playerdata_dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_file() && path.extension().is_some_and(|ext| ext == "dat") {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

fn write_atomic(tmp_path: &Path, target_path: &Path, bytes: &[u8]) -> Result<(), PlayerDataError> {
    let write_result = (|| -> io::Result<()> {
        let mut file = std::fs::File::create(tmp_path)?;
        file.write_all(bytes)?;
        file.flush()?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_result {
        if tmp_path.exists()
            && let Err(rm_err) = std::fs::remove_file(tmp_path)
        {
            return Err(PlayerDataError::Io(format!(
                "{err} (also failed to remove {}: {rm_err})",
                tmp_path.display()
            )));
        }
        return Err(PlayerDataError::Io(err.to_string()));
    }
    if let Err(err) = std::fs::rename(tmp_path, target_path) {
        if tmp_path.exists()
            && let Err(rm_err) = std::fs::remove_file(tmp_path)
        {
            return Err(PlayerDataError::Io(format!(
                "rename {} -> {} failed: {err} (cleanup failed: {rm_err})",
                tmp_path.display(),
                target_path.display()
            )));
        }
        return Err(PlayerDataError::Io(format!(
            "rename {} -> {} failed: {err}",
            tmp_path.display(),
            target_path.display()
        )));
    }
    Ok(())
}

fn tag_to_i32(tag: &NbtTag, field: &str) -> Result<i32, PlayerDataError> {
    match tag {
        NbtTag::Byte(v) => Ok(i32::from(*v)),
        NbtTag::Short(v) => Ok(i32::from(*v)),
        NbtTag::Int(v) => Ok(*v),
        NbtTag::Long(v) => i32::try_from(*v).map_err(|_| PlayerDataError::InvalidField {
            field: field.to_string(),
            reason: format!("long value {v} out of i32 range"),
        }),
        other => Err(PlayerDataError::InvalidField {
            field: field.to_string(),
            reason: format!("expected integer tag, got {}", other.tag_name()),
        }),
    }
}

fn tag_to_f32(tag: &NbtTag, field: &str) -> Result<f32, PlayerDataError> {
    match tag {
        NbtTag::Float(v) => Ok(*v),
        NbtTag::Double(v) => Ok(*v as f32),
        NbtTag::Byte(v) => Ok(f32::from(*v)),
        NbtTag::Short(v) => Ok(f32::from(*v)),
        NbtTag::Int(v) => Ok(*v as f32),
        other => Err(PlayerDataError::InvalidField {
            field: field.to_string(),
            reason: format!("expected float tag, got {}", other.tag_name()),
        }),
    }
}

fn tag_to_f64(tag: &NbtTag, field: &str) -> Result<f64, PlayerDataError> {
    match tag {
        NbtTag::Double(v) => Ok(*v),
        NbtTag::Float(v) => Ok(f64::from(*v)),
        NbtTag::Byte(v) => Ok(f64::from(*v)),
        NbtTag::Short(v) => Ok(f64::from(*v)),
        NbtTag::Int(v) => Ok(f64::from(*v)),
        NbtTag::Long(v) => Ok(*v as f64),
        other => Err(PlayerDataError::InvalidField {
            field: field.to_string(),
            reason: format!("expected double tag, got {}", other.tag_name()),
        }),
    }
}

fn parse_optional_int(compound: &NbtCompound, name: &str) -> Result<Option<i32>, PlayerDataError> {
    match compound.get(name) {
        None => Ok(None),
        Some(tag) => tag_to_i32(tag, name).map(Some),
    }
}

fn parse_optional_float(compound: &NbtCompound, name: &str) -> Result<Option<f32>, PlayerDataError> {
    match compound.get(name) {
        None => Ok(None),
        Some(tag) => tag_to_f32(tag, name).map(Some),
    }
}

fn parse_pos(tag: Option<&NbtTag>) -> Result<[f64; 3], PlayerDataError> {
    let Some(tag) = tag else {
        return Ok([0.0, 0.0, 0.0]);
    };
    let NbtTag::List(list) = tag else {
        return Err(PlayerDataError::InvalidField {
            field: "Pos".to_string(),
            reason: format!("expected List, got {}", tag.tag_name()),
        });
    };
    if list.items.len() != 3 {
        return Err(PlayerDataError::InvalidField {
            field: "Pos".to_string(),
            reason: format!("expected 3 coordinates, got {}", list.items.len()),
        });
    }
    Ok([
        tag_to_f64(&list.items[0], "Pos[0]")?,
        tag_to_f64(&list.items[1], "Pos[1]")?,
        tag_to_f64(&list.items[2], "Pos[2]")?,
    ])
}

fn parse_rotation(tag: Option<&NbtTag>) -> Result<[f32; 2], PlayerDataError> {
    let Some(tag) = tag else {
        return Ok([0.0, 0.0]);
    };
    let NbtTag::List(list) = tag else {
        return Err(PlayerDataError::InvalidField {
            field: "Rotation".to_string(),
            reason: format!("expected List, got {}", tag.tag_name()),
        });
    };
    if list.items.len() != 2 {
        return Err(PlayerDataError::InvalidField {
            field: "Rotation".to_string(),
            reason: format!("expected 2 angles, got {}", list.items.len()),
        });
    }
    Ok([
        tag_to_f32(&list.items[0], "Rotation[0]")?,
        tag_to_f32(&list.items[1], "Rotation[1]")?,
    ])
}

fn parse_dimension(tag: Option<&NbtTag>) -> Result<String, PlayerDataError> {
    let Some(tag) = tag else {
        return Ok("minecraft:overworld".to_string());
    };
    match tag {
        NbtTag::String(s) => Ok(s.clone()),
        NbtTag::Byte(_) | NbtTag::Short(_) | NbtTag::Int(_) | NbtTag::Long(_) => {
            let id = tag_to_i32(tag, "Dimension")?;
            Ok(match id {
                -1 => "minecraft:the_nether".to_string(),
                0 => "minecraft:overworld".to_string(),
                1 => "minecraft:the_end".to_string(),
                other => format!("dimension:{other}"),
            })
        }
        other => Err(PlayerDataError::InvalidField {
            field: "Dimension".to_string(),
            reason: format!("expected String or Int, got {}", other.tag_name()),
        }),
    }
}

fn encode_dimension(original: Option<&NbtTag>, dimension: &str) -> NbtTag {
    let was_numeric = matches!(
        original,
        Some(NbtTag::Byte(_) | NbtTag::Short(_) | NbtTag::Int(_) | NbtTag::Long(_))
    );
    if was_numeric {
        let numeric = match dimension {
            "minecraft:the_nether" => Some(-1),
            "minecraft:overworld" => Some(0),
            "minecraft:the_end" => Some(1),
            other => other
                .strip_prefix("dimension:")
                .and_then(|rest| rest.parse::<i32>().ok()),
        };
        if let Some(id) = numeric {
            return NbtTag::Int(id);
        }
    }
    NbtTag::String(dimension.to_string())
}

fn parse_item_list(
    tag: Option<&NbtTag>,
    field_name: &str,
) -> Result<Vec<PlayerItemStack>, PlayerDataError> {
    let Some(tag) = tag else {
        return Ok(Vec::new());
    };
    let NbtTag::List(list) = tag else {
        return Err(PlayerDataError::InvalidField {
            field: field_name.to_string(),
            reason: format!("expected List, got {}", tag.tag_name()),
        });
    };
    let mut items = Vec::with_capacity(list.items.len());
    for (idx, item_tag) in list.items.iter().enumerate() {
        let NbtTag::Compound(compound) = item_tag else {
            return Err(PlayerDataError::InvalidField {
                field: format!("{field_name}[{idx}]"),
                reason: format!("expected Compound, got {}", item_tag.tag_name()),
            });
        };
        items.push(parse_item_stack(compound, &format!("{field_name}[{idx}]"))?);
    }
    Ok(items)
}

fn parse_item_stack(
    compound: &NbtCompound,
    path: &str,
) -> Result<PlayerItemStack, PlayerDataError> {
    let slot_tag = compound
        .get("Slot")
        .ok_or_else(|| PlayerDataError::InvalidField {
            field: format!("{path}.Slot"),
            reason: "missing item Slot".to_string(),
        })?;
    let slot_i32 = tag_to_i32(slot_tag, &format!("{path}.Slot"))?;
    let slot = i8::try_from(slot_i32).map_err(|_| PlayerDataError::InvalidField {
        field: format!("{path}.Slot"),
        reason: format!("slot {slot_i32} out of i8 range"),
    })?;

    let id = match compound.get("id") {
        Some(NbtTag::String(s)) => s.clone(),
        Some(other) => {
            return Err(PlayerDataError::InvalidField {
                field: format!("{path}.id"),
                reason: format!("expected String, got {}", other.tag_name()),
            });
        }
        None => {
            return Err(PlayerDataError::InvalidField {
                field: format!("{path}.id"),
                reason: "missing item id".to_string(),
            });
        }
    };

    let count = if let Some(tag) = compound.get("count") {
        tag_to_i32(tag, &format!("{path}.count"))?
    } else if let Some(tag) = compound.get("Count") {
        tag_to_i32(tag, &format!("{path}.Count"))?
    } else {
        1
    };

    let extra_tags = compound
        .entries()
        .iter()
        .filter(|(key, _)| !matches!(key.as_str(), "Slot" | "id" | "count" | "Count"))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();

    Ok(PlayerItemStack {
        slot,
        id,
        count,
        extra_tags,
    })
}

fn infer_root_item_style(root: &NbtRoot) -> ItemCountStyle {
    if let Some(tag) = root.get("DataVersion")
        && let Ok(version) = tag_to_i32(tag, "DataVersion")
    {
        return if version >= MODERN_ITEM_DATA_VERSION {
            ItemCountStyle::ModernInt
        } else {
            ItemCountStyle::LegacyByte
        };
    }
    for list_name in ["Inventory", "EnderItems"] {
        if let Some(NbtTag::List(list)) = root.get(list_name) {
            for item in &list.items {
                if let NbtTag::Compound(c) = item {
                    if c.get("count").is_some() || c.get("components").is_some() {
                        return ItemCountStyle::ModernInt;
                    }
                    if c.get("Count").is_some() || c.get("tag").is_some() {
                        return ItemCountStyle::LegacyByte;
                    }
                }
            }
        }
    }
    ItemCountStyle::ModernInt
}

fn empty_list_elem_type(original: Option<&NbtTag>) -> u8 {
    match original {
        Some(NbtTag::List(list)) if list.items.is_empty() => list.element_type,
        _ => 10,
    }
}

fn encode_item_list(
    items: &[PlayerItemStack],
    empty_elem_type: u8,
    default_style: ItemCountStyle,
) -> NbtTag {
    if items.is_empty() {
        return NbtTag::List(NbtList::empty(empty_elem_type));
    }
    let encoded = items
        .iter()
        .map(|item| encode_item_stack(item, default_style))
        .collect();
    NbtTag::List(NbtList::new(10, encoded))
}

fn encode_item_stack(item: &PlayerItemStack, default_style: ItemCountStyle) -> NbtTag {
    let style = if item.extra_tags.iter().any(|(k, _)| k == "components") {
        ItemCountStyle::ModernInt
    } else if item
        .extra_tags
        .iter()
        .any(|(k, _)| k == "tag" || k == "Damage")
    {
        ItemCountStyle::LegacyByte
    } else {
        default_style
    };

    let mut compound = NbtCompound::new();
    compound.insert("Slot", NbtTag::Byte(item.slot));
    compound.insert("id", NbtTag::String(item.id.clone()));
    match style {
        ItemCountStyle::ModernInt => {
            compound.insert("count", NbtTag::Int(item.count));
        }
        ItemCountStyle::LegacyByte => {
            if let Ok(byte_count) = i8::try_from(item.count) {
                compound.insert("Count", NbtTag::Byte(byte_count));
            } else {
                compound.insert("Count", NbtTag::Int(item.count));
            }
        }
    }
    for (key, value) in &item.extra_tags {
        if !matches!(key.as_str(), "Slot" | "id" | "count" | "Count") {
            compound.insert(key, value.clone());
        }
    }
    NbtTag::Compound(compound)
}
