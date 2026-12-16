//! Wire codecs for Legacy Minecraft 1.12.2 (protocol 340, including
//! Forge FML handshake detection and `modinfo` Status JSON) plus the
//! Minecraft 1.21.1 (protocol 767) `RespawnS2C` (`0x47`) packet for live
//! cross-dimension travel.
//!
//! Every decode is strict and fail-closed: truncation, invalid UTF-8,
//! invalid booleans, non-finite floats, overlong VarInts, and trailing
//! bytes return [`ProtoError`] rather than panicking or silently
//! discarding data.

use crate::ProtoError;
use crate::codec::{BlockPos, WireReader, WireWriter};
use crate::packets::Packet;

/// Protocol number for Minecraft 1.12.2.
pub const PROTOCOL_1_12_2: i32 = 340;

/// Forge FML handshake marker appended by 1.12.2 Forge clients to
/// `Handshake.server_address`.
pub const FML_HANDSHAKE_MARKER: &str = "\0FML\0";

/// Play S2C packet ID for `Respawn` in Minecraft 1.21.1 (protocol 767).
pub const PLAY_RESPAWN_S2C_ID: i32 = 0x47;

/// Wire block position type shared across 1.12.2 and 1.21.1 codecs.
pub type WireBlockPos = BlockPos;

fn finish(reader: &WireReader<'_>) -> Result<(), ProtoError> {
    reader.ensure_done()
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

/// Packs a block position using Minecraft 1.12.2's 64-bit layout:
/// `((x & 0x3FFFFFF) << 38) | ((y & 0xFFF) << 26) | (z & 0x3FFFFFF)`.
///
/// Note: 1.14+ moved `y` to the low 12 bits; 1.12.2 places `y` at bits
/// `26..38` and `z` at bits `0..26`.
pub const fn pack_position_1_12_2(pos: WireBlockPos) -> i64 {
    (((pos.x & 0x3FF_FFFF) as i64) << 38)
        | (((pos.y & 0xFFF) as i64) << 26)
        | ((pos.z & 0x3FF_FFFF) as i64)
}

/// Unpacks a 64-bit 1.12.2 block position with exact two's-complement
/// sign extension for negative x, y, and z coordinates.
pub const fn unpack_position_1_12_2(value: i64) -> WireBlockPos {
    let raw_x = ((value >> 38) & 0x3FF_FFFF) as i32;
    let raw_y = ((value >> 26) & 0xFFF) as i32;
    let raw_z = (value & 0x3FF_FFFF) as i32;
    WireBlockPos {
        x: if raw_x & 0x200_0000 != 0 {
            raw_x | !0x3FF_FFFF
        } else {
            raw_x
        },
        y: if raw_y & 0x800 != 0 {
            raw_y | !0xFFF
        } else {
            raw_y
        },
        z: if raw_z & 0x200_0000 != 0 {
            raw_z | !0x3FF_FFFF
        } else {
            raw_z
        },
    }
}

/// Serverbound Handshake (Handshaking C2S `0x00`) for Minecraft 1.12.2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handshake112 {
    /// Wire protocol version (340 for 1.12.2).
    pub protocol_version: i32,
    /// Server hostname or address, optionally carrying `\0FML\0`.
    pub server_address: String,
    /// Target TCP port.
    pub server_port: u16,
    /// Next connection state (1 = Status, 2 = Login).
    pub next_state: i32,
}

impl Handshake112 {
    /// Returns `true` when the client included the 1.12.2 Forge FML
    /// handshake marker (`\0FML\0`) in `server_address`.
    pub fn is_forge_fml(&self) -> bool {
        self.server_address.contains(FML_HANDSHAKE_MARKER)
    }

    /// Returns `server_address` with any trailing `\0FML\0` marker
    /// (and suffix after it) stripped.
    pub fn clean_host(&self) -> &str {
        self.server_address
            .split_once(FML_HANDSHAKE_MARKER)
            .map_or(self.server_address.as_str(), |(host, _)| host)
    }
}

impl Packet for Handshake112 {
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

/// One entry in a Forge 1.12.2 `modinfo.modList` status payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgeModInfoEntry {
    /// Forge mod identifier (`modid`).
    pub modid: String,
    /// Mod version string.
    pub version: String,
}

/// Builds a strict Minecraft 1.12.2 Status Response JSON payload
/// (`version.protocol = 340`, `modinfo.type = "FML"`).
pub fn build_1_12_2_status_json(
    motd: &str,
    max_players: i32,
    online_players: i32,
    mods: &[ForgeModInfoEntry],
) -> String {
    let mut motd_esc = String::with_capacity(motd.len());
    escape_json_string(motd, &mut motd_esc);

    let mut mod_list = String::new();
    for (idx, entry) in mods.iter().enumerate() {
        if idx > 0 {
            mod_list.push(',');
        }
        let mut modid_esc = String::with_capacity(entry.modid.len());
        escape_json_string(&entry.modid, &mut modid_esc);
        let mut ver_esc = String::with_capacity(entry.version.len());
        escape_json_string(&entry.version, &mut ver_esc);
        mod_list.push_str(&format!(
            "{{\"modid\":\"{modid_esc}\",\"version\":\"{ver_esc}\"}}"
        ));
    }

    format!(
        "{{\"version\":{{\"name\":\"1.12.2\",\"protocol\":{PROTOCOL_1_12_2}}},\"players\":{{\"max\":{max_players},\"online\":{online_players},\"sample\":[]}},\"description\":{{\"text\":\"{motd_esc}\"}},\"modinfo\":{{\"type\":\"FML\",\"modList\":[{mod_list}]}}}}"
    )
}

/// Serverbound Login Start (Login C2S `0x00`) for Minecraft 1.12.2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginStart112C2S {
    /// Player username.
    pub username: String,
}

impl Packet for LoginStart112C2S {
    const ID: i32 = 0x00;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_string(&self.username);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            username: r.read_string()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Clientbound Set Compression (Login S2C `0x03`) for Minecraft 1.12.2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetCompression112S2C {
    /// Compression threshold in bytes (`< 0` disables compression).
    pub threshold: i32,
}

impl Packet for SetCompression112S2C {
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

/// Clientbound Login Success (Login S2C `0x02`) for Minecraft 1.12.2.
///
/// Unlike 1.16+, 1.12.2 encodes the UUID as a dashed UTF-8 string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginSuccess112S2C {
    /// Dashed UUID string (e.g. `"00000000-0000-0000-0000-000000000000"`).
    pub uuid_dashed: String,
    /// Player username.
    pub username: String,
}

impl Packet for LoginSuccess112S2C {
    const ID: i32 = 0x02;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_string(&self.uuid_dashed);
        w.write_string(&self.username);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            uuid_dashed: r.read_string()?,
            username: r.read_string()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Clientbound Join Game (Play S2C `0x23`) for Minecraft 1.12.2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinGame112S2C {
    /// Player entity ID.
    pub entity_id: i32,
    /// Game mode (`0` survival, `1` creative, `2` adventure, `3` spectator; `0x08` hardcore bit).
    pub gamemode: u8,
    /// Dimension ID (`-1` Nether, `0` Overworld, `1` End, or custom modded dimension).
    pub dimension: i32,
    /// Difficulty (`0` peaceful..`3` hard).
    pub difficulty: u8,
    /// Tab-list max players (`u8`).
    pub max_players: u8,
    /// World generator name (e.g. `"default"`, `"flat"`, `"BIOMESOP"`).
    pub level_type: String,
    /// Whether reduced debug screen info is enabled.
    pub reduced_debug_info: bool,
}

impl Packet for JoinGame112S2C {
    const ID: i32 = 0x23;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_i32(self.entity_id);
        w.write_u8(self.gamemode);
        w.write_i32(self.dimension);
        w.write_u8(self.difficulty);
        w.write_u8(self.max_players);
        w.write_string(&self.level_type);
        w.write_bool(self.reduced_debug_info);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            entity_id: r.read_i32()?,
            gamemode: r.read_u8()?,
            dimension: r.read_i32()?,
            difficulty: r.read_u8()?,
            max_players: r.read_u8()?,
            level_type: r.read_string()?,
            reduced_debug_info: r.read_bool()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Clientbound Spawn Position (Play S2C `0x46`) for Minecraft 1.12.2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpawnPosition112S2C {
    /// World spawn block coordinates encoded in 1.12.2 bit layout.
    pub location: WireBlockPos,
}

impl Packet for SpawnPosition112S2C {
    const ID: i32 = 0x46;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_i64(pack_position_1_12_2(self.location));
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            location: unpack_position_1_12_2(r.read_i64()?),
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Clientbound Player Position And Look (Play S2C `0x2F`) for Minecraft 1.12.2.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerPosLook112S2C {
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

impl Packet for PlayerPosLook112S2C {
    const ID: i32 = 0x2F;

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

/// Clientbound Keep Alive (Play S2C `0x1F`) for Minecraft 1.12.2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeepAlive112S2C {
    /// Opaque keep-alive identifier (`i64`).
    pub id: i64,
}

impl Packet for KeepAlive112S2C {
    const ID: i32 = 0x1F;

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

/// Serverbound Keep Alive (Play C2S `0x0B`) for Minecraft 1.12.2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeepAlive112C2S {
    /// Echoed keep-alive identifier (`i64`).
    pub id: i64,
}

impl Packet for KeepAlive112C2S {
    const ID: i32 = 0x0B;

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

/// Clientbound Chat Message (Play S2C `0x0F`) for Minecraft 1.12.2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessage112S2C {
    /// JSON text component payload.
    pub json_data: String,
    /// Display position (`0` chat box, `1` system message, `2` above hotbar).
    pub position: u8,
}

impl Packet for ChatMessage112S2C {
    const ID: i32 = 0x0F;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_string(&self.json_data);
        w.write_u8(self.position);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            json_data: r.read_string()?,
            position: r.read_u8()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Serverbound Chat Message (Play C2S `0x02`) for Minecraft 1.12.2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessage112C2S {
    /// Raw chat message or slash command text.
    pub message: String,
}

impl Packet for ChatMessage112C2S {
    const ID: i32 = 0x02;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_string(&self.message);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            message: r.read_string()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Clientbound Respawn (Play S2C `0x47`) for Minecraft 1.21.1 (protocol 767):
/// exact `CommonPlayerSpawnInfo` plus `data_kept` bitmask.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RespawnS2C {
    /// Dimension type registry ID (`VarInt`).
    pub dimension_type: i32,
    /// Dimension identifier (e.g. `"minecraft:the_nether"`, `"custom:mining_dim"`).
    pub dimension_name: String,
    /// First 8 bytes of SHA-256 of the world seed.
    pub hashed_seed: i64,
    /// Current game mode (`0`..=`3`).
    pub gamemode: u8,
    /// Previous game mode (`-1` if none).
    pub previous_gamemode: i8,
    /// Whether the destination is a debug world.
    pub is_debug: bool,
    /// Whether the destination is a superflat world.
    pub is_flat: bool,
    /// Optional last death dimension + block position (`has_death_location` + payload).
    pub death_location: Option<(String, WireBlockPos)>,
    /// Portal cooldown in ticks (`VarInt`).
    pub portal_cooldown: i32,
    /// Kept player state bitmask (`0x01` keep attributes, `0x02` keep metadata).
    pub data_kept: u8,
}

impl RespawnS2C {
    /// `data_kept` bit: retain player attributes across dimension change/respawn.
    pub const KEEP_ATTRIBUTES: u8 = 0x01;
    /// `data_kept` bit: retain entity metadata across dimension change/respawn.
    pub const KEEP_METADATA: u8 = 0x02;

    /// Returns `true` when `death_location` is present.
    pub const fn has_death_location(&self) -> bool {
        self.death_location.is_some()
    }
}

impl Packet for RespawnS2C {
    const ID: i32 = PLAY_RESPAWN_S2C_ID;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_varint(self.dimension_type);
        w.write_string(&self.dimension_name);
        w.write_i64(self.hashed_seed);
        w.write_u8(self.gamemode);
        w.write_u8(self.previous_gamemode.cast_unsigned());
        w.write_bool(self.is_debug);
        w.write_bool(self.is_flat);
        match &self.death_location {
            Some((death_dimension, death_pos)) => {
                w.write_bool(true);
                w.write_string(death_dimension);
                w.write_block_pos(*death_pos);
            }
            None => {
                w.write_bool(false);
            }
        }
        w.write_varint(self.portal_cooldown);
        w.write_u8(self.data_kept);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let dimension_type = r.read_varint()?;
        let dimension_name = r.read_string()?;
        let hashed_seed = r.read_i64()?;
        let gamemode = r.read_u8()?;
        let previous_gamemode = r.read_u8()?.cast_signed();
        let is_debug = r.read_bool()?;
        let is_flat = r.read_bool()?;
        let has_death_location = r.read_bool()?;
        let death_location = if has_death_location {
            let death_dimension = r.read_string()?;
            let death_pos = r.read_block_pos()?;
            Some((death_dimension, death_pos))
        } else {
            None
        };
        let portal_cooldown = r.read_varint()?;
        let data_kept = r.read_u8()?;
        finish(&r)?;
        Ok(Self {
            dimension_type,
            dimension_name,
            hashed_seed,
            gamemode,
            previous_gamemode,
            is_debug,
            is_flat,
            death_location,
            portal_cooldown,
            data_kept,
        })
    }
}
