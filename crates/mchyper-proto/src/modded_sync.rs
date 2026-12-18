//! Modded NeoForge/Fabric 1.21.1 registry synchronization, container /
//! machine / drawer GUI wire packets, and crafting recipe sync.
//!
//! All decoding fails closed: truncated input, negative counts or ids,
//! out-of-range enum values, invalid identifiers or NBT, missing item
//! ids where a count demands one, and trailing bytes are errors.
//!
//! Wire layouts (counts and ids are VarInts, strings are
//! VarInt-length-prefixed UTF-8, fixed-width numbers are big-endian):
//! - Registry sync payload: loader VarInt, snapshot count, then per
//!   snapshot a namespaced registry name, entry count, and per entry a
//!   non-negative VarInt id plus a namespaced name. Entry ids must be
//!   strictly increasing (sorted, no duplicates) within a snapshot.
//! - `OpenScreenS2C`: window id, window type, raw anonymous network
//!   NBT title (`0x0A ... 0x00`, self-delimiting, no length prefix).
//! - `ContainerSetSlotS2C`: window id byte, state id, slot, item count,
//!   and an item id iff the count is positive.
//! - `ClickContainerC2S`: window id byte, state id, slot, button byte,
//!   click mode (`0..=6`), changed-slot list (slot, count, item id iff
//!   count positive), carried count, carried item id iff positive.
//! - `UpdateRecipesS2C`: recipe count, then per recipe id, type,
//!   result item, result count, and ingredient identifiers.

use crate::ProtoError;
use crate::codec::{WireReader, WireWriter};
use crate::packets::Packet;
use crate::plugin_channel::CustomPayloadPacket;
use crate::vanilla_1_21_1::validate_anonymous_nbt;

/// NeoForge frozen-registry sync channel.
pub const CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC: &str = "neoforge:frozen_registry_sync";
/// NeoForge registry data-map sync channel.
pub const CHANNEL_NEOFORGE_REGISTRY_DATA_MAP: &str = "neoforge:registry_data_map_sync";
/// Fabric direct registry sync channel (v1).
pub const CHANNEL_FABRIC_REGISTRY_SYNC_V1: &str = "fabric:registry/sync/direct";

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

fn read_nonneg_varint(r: &mut WireReader<'_>) -> Result<i32, ProtoError> {
    let value = r.read_varint()?;
    if value < 0 {
        return Err(ProtoError::InvalidData);
    }
    Ok(value)
}

/// Whether `value` is a non-empty namespaced identifier `ns:path` with
/// a single colon and ASCII identifier characters on both sides.
fn is_namespaced(value: &str) -> bool {
    let Some((namespace, path)) = value.split_once(':') else {
        return false;
    };
    if namespace.is_empty() || path.is_empty() || path.contains(':') {
        return false;
    }
    let namespace_ok = namespace
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'));
    let path_ok = path
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'/'));
    namespace_ok && path_ok
}

fn read_namespaced(r: &mut WireReader<'_>) -> Result<String, ProtoError> {
    let value = r.read_string()?;
    if !is_namespaced(&value) {
        return Err(ProtoError::InvalidData);
    }
    Ok(value)
}

fn read_item_id(r: &mut WireReader<'_>, item_count: i32) -> Result<Option<i32>, ProtoError> {
    if item_count == 0 {
        return Ok(None);
    }
    let item_id = read_nonneg_varint(r)?;
    // A populated 1.21.1 stack always carries a DataComponentPatch.
    // This codec represents plain stacks only. Reject unsupported patches
    // rather than reading the next changed slot at the wrong offset.
    if r.read_varint()? != 0 || r.read_varint()? != 0 {
        return Err(ProtoError::InvalidData);
    }
    Ok(Some(item_id))
}

fn write_item_id(w: &mut WireWriter, item_count: i32, item_id: Option<i32>) {
    if item_count > 0 && let Some(item_id) = item_id {
        w.write_varint(item_id);
        w.write_varint(0); // added components
        w.write_varint(0); // removed components
    }
}

/// Which mod loader a registry sync payload originated from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SyncLoader {
    /// NeoForge (1.21.1).
    NeoForge,
    /// Fabric.
    Fabric,
    /// Legacy Forge.
    Forge,
}

impl SyncLoader {
    /// VarInt discriminator used on the wire.
    pub const fn discriminator(self) -> i32 {
        match self {
            Self::NeoForge => 0,
            Self::Fabric => 1,
            Self::Forge => 2,
        }
    }

    /// Decodes a VarInt discriminator, rejecting unknown values.
    pub fn from_discriminator(value: i32) -> Result<Self, ProtoError> {
        match value {
            0 => Ok(Self::NeoForge),
            1 => Ok(Self::Fabric),
            2 => Ok(Self::Forge),
            _ => Err(ProtoError::InvalidData),
        }
    }

    /// Custom-payload channel this loader's frozen sync travels on.
    pub const fn channel(self) -> &'static str {
        match self {
            Self::NeoForge => CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC,
            Self::Fabric => CHANNEL_FABRIC_REGISTRY_SYNC_V1,
            Self::Forge => CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC,
        }
    }
}

/// One registry entry: a non-negative numeric id and its namespaced name.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RegistryIdEntry {
    /// Numeric registry id (`>= 0`).
    pub id: i32,
    /// Namespaced identifier, e.g. `mymod:widget`.
    pub name: String,
}

/// One registry snapshot: a namespaced registry name plus its entries.
/// Entry ids are strictly increasing on the wire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModdedRegistrySnapshot {
    /// Namespaced registry name, e.g. `minecraft:block`.
    pub registry_name: String,
    /// Entries in strictly increasing id order.
    pub entries: Vec<RegistryIdEntry>,
}

/// A complete modded registry sync payload across one or more registries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModdedRegistrySyncPayload {
    /// Loader the snapshots came from.
    pub loader: SyncLoader,
    /// Per-registry snapshots.
    pub snapshots: Vec<ModdedRegistrySnapshot>,
}

impl ModdedRegistrySyncPayload {
    /// Encodes the raw sync payload (no channel string, no frame).
    pub fn encode_payload(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_varint(self.loader.discriminator());
        write_count(&mut w, self.snapshots.len());
        for snapshot in &self.snapshots {
            w.write_string(&snapshot.registry_name);
            write_count(&mut w, snapshot.entries.len());
            for entry in &snapshot.entries {
                w.write_varint(entry.id);
                w.write_string(&entry.name);
            }
        }
        w.into_bytes()
    }

    /// Decodes a raw sync payload produced by [`Self::encode_payload`],
    /// rejecting truncation, negative counts/ids, unknown loaders,
    /// invalid identifiers, unsorted or duplicate entry ids, and
    /// trailing bytes.
    pub fn decode_payload(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let loader = SyncLoader::from_discriminator(r.read_varint()?)?;
        let snapshot_count = read_count(&mut r)?;
        let mut snapshots = Vec::new();
        for _ in 0..snapshot_count {
            let registry_name = read_namespaced(&mut r)?;
            let entry_count = read_count(&mut r)?;
            let mut entries = Vec::new();
            let mut previous_id: Option<i32> = None;
            for _ in 0..entry_count {
                let id = read_nonneg_varint(&mut r)?;
                if previous_id.is_some_and(|previous| id <= previous) {
                    return Err(ProtoError::InvalidData);
                }
                previous_id = Some(id);
                let name = read_namespaced(&mut r)?;
                entries.push(RegistryIdEntry { id, name });
            }
            snapshots.push(ModdedRegistrySnapshot {
                registry_name,
                entries,
            });
        }
        finish(&r)?;
        Ok(Self { loader, snapshots })
    }

    /// Custom-payload channel for this sync.
    pub fn channel(&self) -> &'static str {
        self.loader.channel()
    }

    /// Wraps the payload as Configuration `CustomPayloadS2C` bytes:
    /// VarInt-length-prefixed channel string followed by the raw
    /// [`Self::encode_payload`] bytes.
    pub fn to_custom_payload_bytes(&self) -> Vec<u8> {
        CustomPayloadPacket::new(self.channel(), self.encode_payload()).encode()
    }

    /// Inverse of [`Self::to_custom_payload_bytes`]: decodes the custom
    /// payload frame, requires the channel to match the payload's
    /// loader channel, then strictly decodes the registry sync body.
    pub fn from_custom_payload_bytes(bytes: &[u8]) -> Result<Self, ProtoError> {
        let frame = CustomPayloadPacket::decode(bytes)?;
        let payload = Self::decode_payload(&frame.data)?;
        if frame.channel != payload.channel() {
            return Err(ProtoError::InvalidData);
        }
        Ok(payload)
    }
}

/// Encodes a registry sync payload; see
/// [`ModdedRegistrySyncPayload::encode_payload`].
pub fn encode_payload(payload: &ModdedRegistrySyncPayload) -> Vec<u8> {
    payload.encode_payload()
}

/// Decodes a registry sync payload; see
/// [`ModdedRegistrySyncPayload::decode_payload`].
pub fn decode_payload(bytes: &[u8]) -> Result<ModdedRegistrySyncPayload, ProtoError> {
    ModdedRegistrySyncPayload::decode_payload(bytes)
}

/// Clientbound Open Screen (Play S2C `0x33`, 1.21.1): opens a
/// container/machine/drawer GUI with an anonymous-NBT title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenScreenS2C {
    /// Window (container) id (`>= 0`).
    pub window_id: i32,
    /// Window type id (`>= 0`; e.g. generic 9x3 chest = 2, crafting
    /// table = 11, furnace = 13).
    pub window_type: i32,
    /// Anonymous network NBT title (`0x0A ... 0x00`), no length prefix.
    pub title_nbt: Vec<u8>,
}

impl Packet for OpenScreenS2C {
    const ID: i32 = 0x33;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_varint(self.window_id);
        w.write_varint(self.window_type);
        w.write_raw(&self.title_nbt);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let window_id = read_nonneg_varint(&mut r)?;
        let window_type = read_nonneg_varint(&mut r)?;
        let title_nbt = bytes[r.position()..].to_vec();
        // Strict anonymous-NBT length check: exactly one root compound
        // must consume the remainder, so a truncated, invalid, or
        // trailing-garbage title is rejected here.
        validate_anonymous_nbt(&title_nbt)?;
        Ok(Self {
            window_id,
            window_type,
            title_nbt,
        })
    }
}

/// Clientbound Set Container Slot (Play S2C `0x15`, 1.21.1): updates
/// one slot of an open container.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContainerSetSlotS2C {
    /// Window (container) id (`>= 0`, one signed byte on the wire).
    pub window_id: i8,
    /// Container state id echoed by the client.
    pub state_id: i32,
    /// Slot index within the container.
    pub slot: i16,
    /// Item count in the slot (`>= 0`); zero means empty.
    pub item_count: i32,
    /// Item id, present iff `item_count > 0` (`>= 0` when present).
    pub item_id: Option<i32>,
}

impl Packet for ContainerSetSlotS2C {
    const ID: i32 = 0x15;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_u8(self.window_id.cast_unsigned());
        w.write_varint(self.state_id);
        w.write_i16(self.slot);
        w.write_varint(self.item_count);
        write_item_id(&mut w, self.item_count, self.item_id);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let window_id = r.read_u8()?.cast_signed();
        if window_id < 0 {
            return Err(ProtoError::InvalidData);
        }
        let state_id = r.read_varint()?;
        let slot = r.read_i16()?;
        let item_count = read_nonneg_varint(&mut r)?;
        let item_id = read_item_id(&mut r, item_count)?;
        finish(&r)?;
        Ok(Self {
            window_id,
            state_id,
            slot,
            item_count,
            item_id,
        })
    }
}

/// Serverbound Click Container (Play C2S `0x0E`, 1.21.1): a slot
/// click with the resulting changed slots and carried stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClickContainerC2S {
    /// Window (container) id (one unsigned byte).
    pub window_id: u8,
    /// Container state id the client clicked against.
    pub state_id: i32,
    /// Clicked slot index.
    pub slot: i16,
    /// Mouse button (one signed byte).
    pub button: i8,
    /// Click mode (`0..=6`).
    pub mode: i32,
    /// Resulting slot changes: `(slot, count, item_id)` where the item
    /// id is present iff the count is positive.
    pub changed_slots: Vec<(i16, i32, Option<i32>)>,
    /// Carried (cursor) item count (`>= 0`); zero means empty cursor.
    pub carried_count: i32,
    /// Carried item id, present iff `carried_count > 0`.
    pub carried_item_id: Option<i32>,
}

impl Packet for ClickContainerC2S {
    const ID: i32 = 0x0E;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_u8(self.window_id);
        w.write_varint(self.state_id);
        w.write_i16(self.slot);
        w.write_u8(self.button.cast_unsigned());
        w.write_varint(self.mode);
        write_count(&mut w, self.changed_slots.len());
        for &(slot, count, item_id) in &self.changed_slots {
            w.write_i16(slot);
            w.write_varint(count);
            write_item_id(&mut w, count, item_id);
        }
        w.write_varint(self.carried_count);
        write_item_id(&mut w, self.carried_count, self.carried_item_id);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let window_id = r.read_u8()?;
        let state_id = r.read_varint()?;
        let slot = r.read_i16()?;
        let button = r.read_u8()?.cast_signed();
        let mode = r.read_varint()?;
        if !(0..=6).contains(&mode) {
            return Err(ProtoError::InvalidData);
        }
        let changed_count = read_count(&mut r)?;
        let mut changed_slots = Vec::new();
        for _ in 0..changed_count {
            let changed_slot = r.read_i16()?;
            let count = read_nonneg_varint(&mut r)?;
            let item_id = read_item_id(&mut r, count)?;
            changed_slots.push((changed_slot, count, item_id));
        }
        let carried_count = read_nonneg_varint(&mut r)?;
        let carried_item_id = read_item_id(&mut r, carried_count)?;
        finish(&r)?;
        Ok(Self {
            window_id,
            state_id,
            slot,
            button,
            mode,
            changed_slots,
            carried_count,
            carried_item_id,
        })
    }
}

/// Serverbound Close Container (Play C2S `0x0F`, 1.21.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CloseContainerC2S {
    /// Window (container) id (one unsigned byte).
    pub window_id: u8,
}

impl Packet for CloseContainerC2S {
    const ID: i32 = 0x0F;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_u8(self.window_id);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            window_id: r.read_u8()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// One crafting recipe on the wire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireRecipe {
    /// Recipe identifier, e.g. `mymod:widget`.
    pub id: String,
    /// Recipe type identifier, e.g. `minecraft:crafting_shaped`.
    pub recipe_type: String,
    /// Result item identifier.
    pub result_item: String,
    /// Result stack count (`>= 1`).
    pub result_count: i32,
    /// Ingredient item identifiers.
    pub ingredients: Vec<String>,
}

/// Clientbound Update Recipes (Play S2C `0x77`): the full synchronized
/// recipe list. Supports thousands of modded recipes per packet.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UpdateRecipesS2C {
    /// Synchronized recipes.
    pub recipes: Vec<WireRecipe>,
}

impl Packet for UpdateRecipesS2C {
    const ID: i32 = 0x77;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        write_count(&mut w, self.recipes.len());
        for recipe in &self.recipes {
            w.write_string(&recipe.id);
            w.write_string(&recipe.recipe_type);
            w.write_string(&recipe.result_item);
            w.write_varint(recipe.result_count);
            write_count(&mut w, recipe.ingredients.len());
            for ingredient in &recipe.ingredients {
                w.write_string(ingredient);
            }
        }
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let recipe_count = read_count(&mut r)?;
        let mut recipes = Vec::new();
        for _ in 0..recipe_count {
            let id = read_namespaced(&mut r)?;
            let recipe_type = read_namespaced(&mut r)?;
            let result_item = read_namespaced(&mut r)?;
            let result_count = r.read_varint()?;
            if result_count < 1 {
                return Err(ProtoError::InvalidData);
            }
            let ingredient_count = read_count(&mut r)?;
            let mut ingredients = Vec::new();
            for _ in 0..ingredient_count {
                ingredients.push(read_namespaced(&mut r)?);
            }
            recipes.push(WireRecipe {
                id,
                recipe_type,
                result_item,
                result_count,
                ingredients,
            });
        }
        finish(&r)?;
        Ok(Self { recipes })
    }
}
