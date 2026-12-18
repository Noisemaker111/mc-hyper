//! Exact Vanilla Minecraft 1.21.1 (protocol 767) Play wire codecs for
//! world interaction, block-entity NBT sync, full container inventory
//! sync, entity equipment, and player actions.
//!
//! Every decode is fail-closed: truncation, trailing bytes, negative
//! counts or IDs where forbidden, non-finite floats, invalid anonymous
//! NBT, and out-of-range enum or slot values return [`ProtoError`]
//! rather than panicking or clamping.

use crate::ProtoError;
use crate::codec::{BlockPos, WireReader, WireWriter};
use crate::packets::Packet;
use crate::vanilla_1_21_1::validate_anonymous_nbt;

/// Maximum equipment slot index (`0` main hand ..= `5` helmet).
pub const MAX_EQUIPMENT_SLOT: u8 = 5;

/// Main hand identifier for hand-bearing interaction packets.
pub const HAND_MAIN: i32 = 0;

/// Off-hand identifier for hand-bearing interaction packets.
pub const HAND_OFF: i32 = 1;

/// Maximum valid `action_id` in [`PlayerCommandC2S`] (`0..=8`).
pub const MAX_PLAYER_COMMAND_ACTION: i32 = 8;

/// Maximum valid `jump_boost` in [`PlayerCommandC2S`] (`0..=100`).
pub const MAX_JUMP_BOOST: i32 = 100;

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

fn read_finite_f32(r: &mut WireReader<'_>) -> Result<f32, ProtoError> {
    let value = r.read_f32()?;
    if !value.is_finite() {
        return Err(ProtoError::InvalidData);
    }
    Ok(value)
}

fn read_hand(r: &mut WireReader<'_>) -> Result<i32, ProtoError> {
    let hand = r.read_varint()?;
    if hand == HAND_MAIN || hand == HAND_OFF {
        Ok(hand)
    } else {
        Err(ProtoError::InvalidData)
    }
}

/// An item stack slot carried in 1.21.1 container, equipment, and
/// creative-slot packets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WireSlot {
    /// Item count (`>= 0`); zero represents an empty slot.
    pub count: i32,
    /// Item registry ID, present on the wire iff `count > 0` (`>= 0`).
    pub item_id: Option<i32>,
}

impl WireSlot {
    /// An empty slot (`count = 0`, `item_id = None`).
    pub const EMPTY: Self = Self {
        count: 0,
        item_id: None,
    };

    /// Creates a populated slot with `count` items of `item_id`.
    pub const fn new(count: i32, item_id: i32) -> Self {
        Self {
            count,
            item_id: Some(item_id),
        }
    }

    fn encode_into(self, w: &mut WireWriter) {
        w.write_varint(self.count);
        if self.count > 0 && let Some(item_id) = self.item_id {
            w.write_varint(item_id);
            // DataComponentPatch: zero additions, zero removals for plain stacks.
            w.write_varint(0);
            w.write_varint(0);
        }
    }

    fn decode_from(r: &mut WireReader<'_>) -> Result<Self, ProtoError> {
        let count = read_nonneg_varint(r)?;
        let item_id = if count == 0 {
            None
        } else {
            let id = read_nonneg_varint(r)?;
            if r.read_varint()? != 0 || r.read_varint()? != 0 {
                return Err(ProtoError::InvalidData);
            }
            Some(id)
        };
        Ok(Self { count, item_id })
    }
}

/// Clientbound Block Entity Data (Play S2C `0x07`, 1.21.1): syncs
/// a block entity's anonymous network NBT tag (`0x0A ... 0x00`) at
/// `location`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockEntityDataS2C {
    /// Packed block coordinates.
    pub location: BlockPos,
    /// Block entity type registry ID (`>= 0`).
    pub block_entity_type: i32,
    /// Self-delimiting anonymous network NBT compound (`0x0A ... 0x00`).
    pub nbt_data: Vec<u8>,
}

impl Packet for BlockEntityDataS2C {
    const ID: i32 = 0x07;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_block_pos(self.location);
        w.write_varint(self.block_entity_type);
        w.write_raw(&self.nbt_data);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let location = r.read_block_pos()?;
        let block_entity_type = read_nonneg_varint(&mut r)?;
        let nbt_data = bytes[r.position()..].to_vec();
        validate_anonymous_nbt(&nbt_data)?;
        Ok(Self {
            location,
            block_entity_type,
            nbt_data,
        })
    }
}

/// Clientbound Set Container Content (Play S2C `0x13`, 1.21.1): sends
/// every slot of a container (such as the 46-slot player inventory)
/// plus the item currently carried on the cursor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerSetContentS2C {
    /// Window (container) ID (`0` for the player inventory).
    pub window_id: u8,
    /// Container state ID echoed by subsequent clicks.
    pub state_id: i32,
    /// Ordered slot contents.
    pub slots: Vec<WireSlot>,
    /// Item currently carried on the cursor.
    pub carried: WireSlot,
}

impl Packet for ContainerSetContentS2C {
    const ID: i32 = 0x13;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_u8(self.window_id);
        w.write_varint(self.state_id);
        write_count(&mut w, self.slots.len());
        for &slot in &self.slots {
            slot.encode_into(&mut w);
        }
        self.carried.encode_into(&mut w);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let window_id = r.read_u8()?;
        let state_id = r.read_varint()?;
        let count = read_count(&mut r)?;
        if count > r.remaining() {
            return Err(ProtoError::Truncated);
        }
        let mut slots = Vec::with_capacity(count);
        for _ in 0..count {
            slots.push(WireSlot::decode_from(&mut r)?);
        }
        let carried = WireSlot::decode_from(&mut r)?;
        finish(&r)?;
        Ok(Self {
            window_id,
            state_id,
            slots,
            carried,
        })
    }
}

/// Clientbound Set Equipment (Play S2C `0x5B`, 1.21.1): updates one or
/// more equipment slots (`0..=5`) on an entity using Vanilla's `0x80`
/// MSB-continuation encoding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetEquipmentS2C {
    /// Target entity ID.
    pub entity_id: i32,
    /// Non-empty list of `(slot_id, item)` pairs (`slot_id` in `0..=5`).
    pub equipment: Vec<(u8, WireSlot)>,
}

impl Packet for SetEquipmentS2C {
    const ID: i32 = 0x5B;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_varint(self.entity_id);
        let len = self.equipment.len();
        for (idx, &(slot, item)) in self.equipment.iter().enumerate() {
            let wire_slot = if idx + 1 < len {
                (slot & 0x7F) | 0x80
            } else {
                slot & 0x7F
            };
            w.write_u8(wire_slot);
            item.encode_into(&mut w);
        }
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let entity_id = r.read_varint()?;
        let mut equipment = Vec::new();
        loop {
            let raw_slot = r.read_u8()?;
            let has_more = raw_slot & 0x80 != 0;
            let slot = raw_slot & 0x7F;
            if slot > MAX_EQUIPMENT_SLOT {
                return Err(ProtoError::InvalidData);
            }
            let item = WireSlot::decode_from(&mut r)?;
            equipment.push((slot, item));
            if !has_more {
                break;
            }
        }
        finish(&r)?;
        Ok(Self {
            entity_id,
            equipment,
        })
    }
}

/// Serverbound Swing Arm (Play C2S `0x36`, 1.21.1): animates swinging
/// the main hand (`0`) or off-hand (`1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SwingArmC2S {
    /// Hand identifier (`0` = main hand, `1` = off-hand).
    pub hand: i32,
}

impl Packet for SwingArmC2S {
    const ID: i32 = 0x36;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_varint(self.hand);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let hand = read_hand(&mut r)?;
        finish(&r)?;
        Ok(Self { hand })
    }
}

/// Serverbound Player Command (Play C2S `0x25`, 1.21.1): reports
/// discrete player state transitions (sneak, sprint, bed, horse jump,
/// elytra flight) with `action_id` in `0..=8` and `jump_boost` in
/// `0..=100`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerCommandC2S {
    /// Player entity ID.
    pub entity_id: i32,
    /// Action discriminator (`0..=8`).
    pub action_id: i32,
    /// Mount jump boost power (`0..=100`).
    pub jump_boost: i32,
}

impl Packet for PlayerCommandC2S {
    const ID: i32 = 0x25;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_varint(self.entity_id);
        w.write_varint(self.action_id);
        w.write_varint(self.jump_boost);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let entity_id = r.read_varint()?;
        let action_id = r.read_varint()?;
        if !(0..=MAX_PLAYER_COMMAND_ACTION).contains(&action_id) {
            return Err(ProtoError::InvalidData);
        }
        let jump_boost = r.read_varint()?;
        if !(0..=MAX_JUMP_BOOST).contains(&jump_boost) {
            return Err(ProtoError::InvalidData);
        }
        finish(&r)?;
        Ok(Self {
            entity_id,
            action_id,
            jump_boost,
        })
    }
}

/// Sub-action carried by [`InteractEntityC2S`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum InteractAction {
    /// Right-click interact (`type = 0`).
    Interact {
        /// Hand used (`0` = main hand, `1` = off-hand).
        hand: i32,
    },
    /// Left-click attack (`type = 1`).
    Attack,
    /// Right-click interact at a specific target offset (`type = 2`).
    InteractAt {
        /// Local target X offset (finite).
        target_x: f32,
        /// Local target Y offset (finite).
        target_y: f32,
        /// Local target Z offset (finite).
        target_z: f32,
        /// Hand used (`0` = main hand, `1` = off-hand).
        hand: i32,
    },
}

/// Serverbound Interact Entity (Play C2S `0x16`, 1.21.1): attacks or
/// interacts with a target entity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InteractEntityC2S {
    /// Target entity ID.
    pub entity_id: i32,
    /// Interaction kind and parameters.
    pub action: InteractAction,
    /// Whether the player is sneaking during the interaction.
    pub sneaking: bool,
}

impl Packet for InteractEntityC2S {
    const ID: i32 = 0x16;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_varint(self.entity_id);
        match self.action {
            InteractAction::Interact { hand } => {
                w.write_varint(0);
                w.write_varint(hand);
            }
            InteractAction::Attack => {
                w.write_varint(1);
            }
            InteractAction::InteractAt {
                target_x,
                target_y,
                target_z,
                hand,
            } => {
                w.write_varint(2);
                w.write_f32(target_x);
                w.write_f32(target_y);
                w.write_f32(target_z);
                w.write_varint(hand);
            }
        }
        w.write_bool(self.sneaking);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let entity_id = r.read_varint()?;
        let action = match r.read_varint()? {
            0 => InteractAction::Interact {
                hand: read_hand(&mut r)?,
            },
            1 => InteractAction::Attack,
            2 => InteractAction::InteractAt {
                target_x: read_finite_f32(&mut r)?,
                target_y: read_finite_f32(&mut r)?,
                target_z: read_finite_f32(&mut r)?,
                hand: read_hand(&mut r)?,
            },
            _ => return Err(ProtoError::InvalidData),
        };
        let sneaking = r.read_bool()?;
        finish(&r)?;
        Ok(Self {
            entity_id,
            action,
            sneaking,
        })
    }
}

/// Serverbound Set Creative Mode Slot (Play C2S `0x32`, 1.21.1): sets
/// or clears an inventory slot (`slot = -1` drops outside the window).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetCreativeModeSlotC2S {
    /// Target inventory slot index (`-1` when dropping outside).
    pub slot: i16,
    /// Item stack placed into the slot.
    pub item: WireSlot,
}

impl Packet for SetCreativeModeSlotC2S {
    const ID: i32 = 0x32;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_i16(self.slot);
        self.item.encode_into(&mut w);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let slot = r.read_i16()?;
        let item = WireSlot::decode_from(&mut r)?;
        finish(&r)?;
        Ok(Self { slot, item })
    }
}
