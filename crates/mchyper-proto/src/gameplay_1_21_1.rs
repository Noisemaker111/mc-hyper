//! Exact Vanilla Minecraft 1.21.1 (protocol 767) Play packets for
//! multiplayer entity visibility, player movement, hotbar selection,
//! signed/unsigned chat, health/XP status, and world time.
//!
//! Every decode is fail-closed: truncation, trailing bytes, negative
//! counts/IDs where forbidden, non-finite floats, and out-of-range
//! values return [`ProtoError`] rather than panicking or clamping.

use crate::ProtoError;
use crate::codec::{WireReader, WireWriter};
use crate::packets::Packet;

/// Entity type registry ID for `minecraft:player` in 1.21.1.
pub const ENTITY_TYPE_PLAYER: i32 = 128;

/// Maximum number of characters allowed in a vanilla chat message.
pub const MAX_CHAT_MESSAGE_CHARS: usize = 256;

/// `PlayerInfoUpdateS2C` action bit: add player profile entry.
pub const PLAYER_INFO_ADD_PLAYER: u8 = 0x01;
/// `PlayerInfoUpdateS2C` action bit: update game mode.
pub const PLAYER_INFO_UPDATE_GAME_MODE: u8 = 0x04;
/// `PlayerInfoUpdateS2C` action bit: update tab-list visibility.
pub const PLAYER_INFO_UPDATE_LISTED: u8 = 0x08;
/// `PlayerInfoUpdateS2C` action bit: update latency in milliseconds.
pub const PLAYER_INFO_UPDATE_LATENCY: u8 = 0x10;

const SUPPORTED_PLAYER_INFO_ACTIONS: u8 = PLAYER_INFO_ADD_PLAYER
    | PLAYER_INFO_UPDATE_GAME_MODE
    | PLAYER_INFO_UPDATE_LISTED
    | PLAYER_INFO_UPDATE_LATENCY;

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

fn read_fixed_bytes<const N: usize>(r: &mut WireReader<'_>) -> Result<[u8; N], ProtoError> {
    let slice = r.read_bytes(N)?;
    Ok(slice.try_into().expect("read_bytes(N) yields N bytes"))
}

fn skip_profile_properties(r: &mut WireReader<'_>) -> Result<(), ProtoError> {
    let prop_count = read_count(r)?;
    for _ in 0..prop_count {
        let _name = r.read_string()?;
        let _value = r.read_string()?;
        if r.read_bool()? {
            let _signature = r.read_string()?;
        }
    }
    Ok(())
}

/// One player row carried inside [`PlayerInfoUpdateS2C`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerInfoEntry {
    /// Player UUID (16 big-endian bytes).
    pub uuid: [u8; 16],
    /// Player username (encoded when `ADD_PLAYER` is set).
    pub name: String,
    /// Game mode ID (encoded when `UPDATE_GAME_MODE` is set).
    pub game_mode: i32,
    /// Whether the player appears in the Tab list (`UPDATE_LISTED`).
    pub listed: bool,
    /// Player ping in milliseconds (`UPDATE_LATENCY`).
    pub ping_ms: i32,
}

/// Clientbound Player Info Update (Play S2C `0x3E`): updates Tab-list
/// entries according to the `actions` bitmask.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerInfoUpdateS2C {
    /// Bitmask of `ADD_PLAYER | UPDATE_GAME_MODE | UPDATE_LISTED | UPDATE_LATENCY`.
    pub actions: u8,
    /// Deterministic ordered list of player entries.
    pub entries: Vec<PlayerInfoEntry>,
}

impl PlayerInfoUpdateS2C {
    /// Add player profile (`0x01`).
    pub const ADD_PLAYER: u8 = PLAYER_INFO_ADD_PLAYER;
    /// Update game mode (`0x04`).
    pub const UPDATE_GAME_MODE: u8 = PLAYER_INFO_UPDATE_GAME_MODE;
    /// Update Tab-list visibility (`0x08`).
    pub const UPDATE_LISTED: u8 = PLAYER_INFO_UPDATE_LISTED;
    /// Update ping latency (`0x10`).
    pub const UPDATE_LATENCY: u8 = PLAYER_INFO_UPDATE_LATENCY;
}

impl Packet for PlayerInfoUpdateS2C {
    const ID: i32 = 0x3E;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_u8(self.actions);
        write_count(&mut w, self.entries.len());
        for entry in &self.entries {
            w.write_uuid(&entry.uuid);
            if self.actions & Self::ADD_PLAYER != 0 {
                w.write_string(&entry.name);
                w.write_varint(0);
            }
            if self.actions & Self::UPDATE_GAME_MODE != 0 {
                w.write_varint(entry.game_mode);
            }
            if self.actions & Self::UPDATE_LISTED != 0 {
                w.write_bool(entry.listed);
            }
            if self.actions & Self::UPDATE_LATENCY != 0 {
                w.write_varint(entry.ping_ms);
            }
        }
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let actions = r.read_u8()?;
        if actions & !SUPPORTED_PLAYER_INFO_ACTIONS != 0 {
            return Err(ProtoError::InvalidData);
        }
        let count = read_count(&mut r)?;
        if count.saturating_mul(16) > r.remaining() {
            return Err(ProtoError::Truncated);
        }
        let mut entries = Vec::with_capacity(count);
        for _ in 0..count {
            let uuid = r.read_uuid()?;
            let name = if actions & Self::ADD_PLAYER != 0 {
                let name = r.read_string()?;
                skip_profile_properties(&mut r)?;
                name
            } else {
                String::new()
            };
            let game_mode = if actions & Self::UPDATE_GAME_MODE != 0 {
                r.read_varint()?
            } else {
                0
            };
            let listed = if actions & Self::UPDATE_LISTED != 0 {
                r.read_bool()?
            } else {
                false
            };
            let ping_ms = if actions & Self::UPDATE_LATENCY != 0 {
                r.read_varint()?
            } else {
                0
            };
            entries.push(PlayerInfoEntry {
                uuid,
                name,
                game_mode,
                listed,
                ping_ms,
            });
        }
        finish(&r)?;
        Ok(Self { actions, entries })
    }
}

/// Clientbound Player Info Remove (Play S2C `0x3D`): removes players
/// from the Tab list by UUID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerInfoRemoveS2C {
    /// UUIDs to remove from the Tab list.
    pub uuids: Vec<[u8; 16]>,
}

impl Packet for PlayerInfoRemoveS2C {
    const ID: i32 = 0x3D;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        write_count(&mut w, self.uuids.len());
        for uuid in &self.uuids {
            w.write_uuid(uuid);
        }
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let count = read_count(&mut r)?;
        if count.saturating_mul(16) > r.remaining() {
            return Err(ProtoError::Truncated);
        }
        let mut uuids = Vec::with_capacity(count);
        for _ in 0..count {
            uuids.push(r.read_uuid()?);
        }
        finish(&r)?;
        Ok(Self { uuids })
    }
}

/// Clientbound Spawn Entity (Play S2C `0x01`): spawns a non-living or
/// player entity in the client world.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpawnEntityS2C {
    /// Network entity ID.
    pub entity_id: i32,
    /// Entity UUID.
    pub entity_uuid: [u8; 16],
    /// Entity type registry ID (`>= 0`, e.g. `128` for `minecraft:player`).
    pub entity_type: i32,
    /// World X coordinate.
    pub x: f64,
    /// World Y coordinate.
    pub y: f64,
    /// World Z coordinate.
    pub z: f64,
    /// Quantized pitch angle (`1/256` of a full turn).
    pub pitch: i8,
    /// Quantized yaw angle (`1/256` of a full turn).
    pub yaw: i8,
    /// Quantized head yaw angle (`1/256` of a full turn).
    pub head_yaw: i8,
    /// Entity-type-specific object data.
    pub data: i32,
    /// Initial X velocity in `1/8000` blocks/tick.
    pub vel_x: i16,
    /// Initial Y velocity in `1/8000` blocks/tick.
    pub vel_y: i16,
    /// Initial Z velocity in `1/8000` blocks/tick.
    pub vel_z: i16,
}

impl Packet for SpawnEntityS2C {
    const ID: i32 = 0x01;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_varint(self.entity_id);
        w.write_uuid(&self.entity_uuid);
        w.write_varint(self.entity_type);
        w.write_f64(self.x);
        w.write_f64(self.y);
        w.write_f64(self.z);
        w.write_u8(self.pitch.cast_unsigned());
        w.write_u8(self.yaw.cast_unsigned());
        w.write_u8(self.head_yaw.cast_unsigned());
        w.write_varint(self.data);
        w.write_i16(self.vel_x);
        w.write_i16(self.vel_y);
        w.write_i16(self.vel_z);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let entity_id = r.read_varint()?;
        let entity_uuid = r.read_uuid()?;
        let entity_type = read_non_neg_varint(&mut r)?;
        let x = read_finite_f64(&mut r)?;
        let y = read_finite_f64(&mut r)?;
        let z = read_finite_f64(&mut r)?;
        let pitch = r.read_u8()?.cast_signed();
        let yaw = r.read_u8()?.cast_signed();
        let head_yaw = r.read_u8()?.cast_signed();
        let data = r.read_varint()?;
        let vel_x = r.read_i16()?;
        let vel_y = r.read_i16()?;
        let vel_z = r.read_i16()?;
        finish(&r)?;
        Ok(Self {
            entity_id,
            entity_uuid,
            entity_type,
            x,
            y,
            z,
            pitch,
            yaw,
            head_yaw,
            data,
            vel_x,
            vel_y,
            vel_z,
        })
    }
}

/// Clientbound Teleport Entity (Play S2C `0x70`): moves an entity to an
/// absolute world position and orientation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TeleportEntityS2C {
    /// Network entity ID.
    pub entity_id: i32,
    /// World X coordinate.
    pub x: f64,
    /// World Y coordinate.
    pub y: f64,
    /// World Z coordinate.
    pub z: f64,
    /// Quantized yaw angle (`1/256` of a full turn).
    pub yaw: i8,
    /// Quantized pitch angle (`1/256` of a full turn).
    pub pitch: i8,
    /// Whether the entity is on the ground.
    pub on_ground: bool,
}

impl Packet for TeleportEntityS2C {
    const ID: i32 = 0x70;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_varint(self.entity_id);
        w.write_f64(self.x);
        w.write_f64(self.y);
        w.write_f64(self.z);
        w.write_u8(self.yaw.cast_unsigned());
        w.write_u8(self.pitch.cast_unsigned());
        w.write_bool(self.on_ground);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let entity_id = r.read_varint()?;
        let x = read_finite_f64(&mut r)?;
        let y = read_finite_f64(&mut r)?;
        let z = read_finite_f64(&mut r)?;
        let yaw = r.read_u8()?.cast_signed();
        let pitch = r.read_u8()?.cast_signed();
        let on_ground = r.read_bool()?;
        finish(&r)?;
        Ok(Self {
            entity_id,
            x,
            y,
            z,
            yaw,
            pitch,
            on_ground,
        })
    }
}

/// Clientbound Remove Entities (Play S2C `0x42`): despawns a list of
/// entities from the client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveEntitiesS2C {
    /// Network entity IDs to despawn.
    pub entity_ids: Vec<i32>,
}

impl Packet for RemoveEntitiesS2C {
    const ID: i32 = 0x42;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        write_count(&mut w, self.entity_ids.len());
        for &id in &self.entity_ids {
            w.write_varint(id);
        }
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let count = read_count(&mut r)?;
        if count > r.remaining() {
            return Err(ProtoError::Truncated);
        }
        let mut entity_ids = Vec::with_capacity(count);
        for _ in 0..count {
            entity_ids.push(r.read_varint()?);
        }
        finish(&r)?;
        Ok(Self { entity_ids })
    }
}

/// Serverbound Set Player Position (Play C2S `0x1A`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SetPlayerPositionC2S {
    /// Player X coordinate.
    pub x: f64,
    /// Player Y coordinate.
    pub y: f64,
    /// Player Z coordinate.
    pub z: f64,
    /// Whether the player is on the ground.
    pub on_ground: bool,
}

impl Packet for SetPlayerPositionC2S {
    const ID: i32 = 0x1A;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_f64(self.x);
        w.write_f64(self.y);
        w.write_f64(self.z);
        w.write_bool(self.on_ground);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let x = read_finite_f64(&mut r)?;
        let y = read_finite_f64(&mut r)?;
        let z = read_finite_f64(&mut r)?;
        let on_ground = r.read_bool()?;
        finish(&r)?;
        Ok(Self { x, y, z, on_ground })
    }
}

/// Serverbound Set Player Position and Rotation (Play C2S `0x1B`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SetPlayerPositionAndRotationC2S {
    /// Player X coordinate.
    pub x: f64,
    /// Player Y coordinate.
    pub y: f64,
    /// Player Z coordinate.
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
        let x = read_finite_f64(&mut r)?;
        let y = read_finite_f64(&mut r)?;
        let z = read_finite_f64(&mut r)?;
        let yaw = read_finite_f32(&mut r)?;
        let pitch = read_finite_f32(&mut r)?;
        let on_ground = r.read_bool()?;
        finish(&r)?;
        Ok(Self {
            x,
            y,
            z,
            yaw,
            pitch,
            on_ground,
        })
    }
}

/// Serverbound Set Player Rotation (Play C2S `0x1C`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SetPlayerRotationC2S {
    /// Player yaw in degrees.
    pub yaw: f32,
    /// Player pitch in degrees.
    pub pitch: f32,
    /// Whether the player is on the ground.
    pub on_ground: bool,
}

impl Packet for SetPlayerRotationC2S {
    const ID: i32 = 0x1C;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_f32(self.yaw);
        w.write_f32(self.pitch);
        w.write_bool(self.on_ground);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let yaw = read_finite_f32(&mut r)?;
        let pitch = read_finite_f32(&mut r)?;
        let on_ground = r.read_bool()?;
        finish(&r)?;
        Ok(Self {
            yaw,
            pitch,
            on_ground,
        })
    }
}

/// Serverbound Set Held Item (Play C2S `0x2F`): selects hotbar slot `0..=8`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetHeldItemC2S {
    /// Selected hotbar slot (`0..=8`).
    pub slot: i16,
}

impl Packet for SetHeldItemC2S {
    const ID: i32 = 0x2F;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_i16(self.slot);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let slot = r.read_i16()?;
        if !(0..=8).contains(&slot) {
            return Err(ProtoError::InvalidData);
        }
        finish(&r)?;
        Ok(Self { slot })
    }
}

/// Serverbound Chat Message (Play C2S `0x06`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessageC2S {
    /// Chat text (at most 256 characters).
    pub message: String,
    /// Client-claimed UNIX timestamp in milliseconds.
    pub timestamp: i64,
    /// Cryptographic salt for signature verification.
    pub salt: i64,
    /// Optional 256-byte RSA chat signature.
    pub signature: Option<[u8; 256]>,
    /// Last-seen message offset count.
    pub message_count: i32,
    /// 20-bit last-seen acknowledgment bitset.
    pub acknowledged: [u8; 3],
}

impl Packet for ChatMessageC2S {
    const ID: i32 = 0x06;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_string(&self.message);
        w.write_i64(self.timestamp);
        w.write_i64(self.salt);
        match &self.signature {
            Some(sig) => {
                w.write_bool(true);
                w.write_raw(sig);
            }
            None => w.write_bool(false),
        }
        w.write_varint(self.message_count);
        w.write_raw(&self.acknowledged);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let message = r.read_string_with_max(MAX_CHAT_MESSAGE_CHARS * 4)?;
        if message.chars().count() > MAX_CHAT_MESSAGE_CHARS {
            return Err(ProtoError::TooLarge);
        }
        let timestamp = r.read_i64()?;
        let salt = r.read_i64()?;
        let signature = if r.read_bool()? {
            Some(read_fixed_bytes::<256>(&mut r)?)
        } else {
            None
        };
        let message_count = r.read_varint()?;
        let acknowledged = read_fixed_bytes::<3>(&mut r)?;
        finish(&r)?;
        Ok(Self {
            message,
            timestamp,
            salt,
            signature,
            message_count,
            acknowledged,
        })
    }
}

/// Clientbound Set Health (Play S2C `0x5D`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SetHealthS2C {
    /// Player health (`<= 0` means dead).
    pub health: f32,
    /// Food level (`>= 0`, `0..=20` in vanilla).
    pub food: i32,
    /// Food saturation level.
    pub saturation: f32,
}

impl Packet for SetHealthS2C {
    const ID: i32 = 0x5D;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_f32(self.health);
        w.write_varint(self.food);
        w.write_f32(self.saturation);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let health = read_finite_f32(&mut r)?;
        let food = read_non_neg_varint(&mut r)?;
        let saturation = read_finite_f32(&mut r)?;
        finish(&r)?;
        Ok(Self {
            health,
            food,
            saturation,
        })
    }
}

/// Clientbound Set Experience (Play S2C `0x5C`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SetExperienceS2C {
    /// Progress bar fill (`0.0..=1.0`).
    pub experience_bar: f32,
    /// Current XP level (`>= 0`).
    pub level: i32,
    /// Total accumulated XP (`>= 0`).
    pub total_experience: i32,
}

impl Packet for SetExperienceS2C {
    const ID: i32 = 0x5C;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_f32(self.experience_bar);
        w.write_varint(self.level);
        w.write_varint(self.total_experience);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let experience_bar = read_finite_f32(&mut r)?;
        if !(0.0..=1.0).contains(&experience_bar) {
            return Err(ProtoError::InvalidData);
        }
        let level = read_non_neg_varint(&mut r)?;
        let total_experience = read_non_neg_varint(&mut r)?;
        finish(&r)?;
        Ok(Self {
            experience_bar,
            level,
            total_experience,
        })
    }
}

/// Clientbound Update Time (Play S2C `0x64`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpdateTimeS2C {
    /// Total ticks since world creation.
    pub world_age: i64,
    /// Time of day in ticks (negative freezes daylight cycle).
    pub time_of_day: i64,
}

impl Packet for UpdateTimeS2C {
    const ID: i32 = 0x64;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_i64(self.world_age);
        w.write_i64(self.time_of_day);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let world_age = r.read_i64()?;
        let time_of_day = r.read_i64()?;
        finish(&r)?;
        Ok(Self {
            world_age,
            time_of_day,
        })
    }
}
