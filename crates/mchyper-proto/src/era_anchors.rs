//! Full `1.7.10`–`26.x` protocol era classifier and endpoint wire codecs.
//!
//! Closes both ends of MC Hyper's multi-era protocol span:
//! - [`ProtocolEra`]: deterministic classifier mapping any Minecraft Netty
//!   protocol version (`5` = 1.7.10 through `>= 770` = 26.x modern) to exact
//!   wire-level structural traits.
//! - **Minecraft 1.7.10 (protocol `5`, Forge FML):** handshake with `\0FML\0`
//!   detection, `modinfo` status JSON, login without compression (`Set
//!   Compression` did not exist in protocol 5), `JoinGame` with `i8`
//!   dimension, `SpawnPosition` with three separate `i32` coordinates,
//!   32-bit `KeepAlive`, and 1.7.10 chat packets.
//! - **Minecraft 26.x modern (`>= 770`, default anchor `PROTOCOL_26_X = 775`):**
//!   handshake, echoed-protocol status JSON (`enforcesSecureChat: false`),
//!   login start/success with 16-byte UUID and properties VarInt, and
//!   Configuration `ClientInfo` (`0x00`) including `particle_status`.
//!
//! Every decode is strict and fail-closed: truncation, invalid UTF-8, invalid
//! booleans, negative counts, overlong VarInts, and trailing bytes return
//! [`ProtoError`].

use crate::ProtoError;
use crate::codec::{WireReader, WireWriter};
pub use crate::legacy_1_12_2::{FML_HANDSHAKE_MARKER, ForgeModInfoEntry};
use crate::packets::Packet;

/// Wire protocol number for Minecraft 1.7.10.
pub const PROTOCOL_1_7_10: i32 = 5;

/// Wire protocol number for Minecraft 1.8.9.
pub const PROTOCOL_1_8_9: i32 = 47;

/// Wire protocol number for Minecraft 1.12.2.
pub const PROTOCOL_1_12_2: i32 = 340;

/// Wire protocol number for Minecraft 1.16.5.
pub const PROTOCOL_1_16_5: i32 = 754;

/// Wire protocol number for Minecraft 1.18.2.
pub const PROTOCOL_1_18_2: i32 = 758;

/// Wire protocol number for Minecraft 1.19.2.
pub const PROTOCOL_1_19_2: i32 = 760;

/// Wire protocol number for Minecraft 1.20.1.
pub const PROTOCOL_1_20_1: i32 = 763;

/// Wire protocol number for Minecraft 1.21.1.
pub const PROTOCOL_1_21_1: i32 = 767;

/// Wire protocol number for Minecraft 1.21.4.
pub const PROTOCOL_1_21_4: i32 = 769;

/// Minimum wire protocol number classified as Minecraft 26.x modern.
pub const PROTOCOL_26_X_MIN: i32 = 770;

/// Default modern anchor wire protocol number for Minecraft 26.x.
pub const PROTOCOL_26_X: i32 = 775;

fn finish(reader: &WireReader<'_>) -> Result<(), ProtoError> {
    reader.ensure_done()
}

fn read_non_neg_varint(r: &mut WireReader<'_>) -> Result<i32, ProtoError> {
    let value = r.read_varint()?;
    if value < 0 {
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

/// Deterministic protocol era across the `1.7.10`–`26.x` Minecraft span.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProtocolEra {
    /// Minecraft 1.7.10 era (protocol `5`).
    V1_7_10,
    /// Minecraft 1.8.9 era (protocol `47`).
    V1_8_9,
    /// Minecraft 1.12.2 era (protocol `340`).
    V1_12_2,
    /// Minecraft 1.16.5 era (protocol `754`).
    V1_16_5,
    /// Minecraft 1.18.2 era (protocol `758`).
    V1_18_2,
    /// Minecraft 1.19.2 era (protocol `760`).
    V1_19_2,
    /// Minecraft 1.20.1 era (protocol `763`).
    V1_20_1,
    /// Minecraft 1.21.1 era (protocol `767`, Configuration phase & anonymous NBT).
    V1_21_1,
    /// Minecraft 1.21.4 era (protocol `769`).
    V1_21_4,
    /// Minecraft 26.x modern era (protocol `>= 770`, anchor `775`).
    V26x,
}

impl ProtocolEra {
    /// All ten protocol era anchors in chronological order.
    pub const ALL: [Self; 10] = [
        Self::V1_7_10,
        Self::V1_8_9,
        Self::V1_12_2,
        Self::V1_16_5,
        Self::V1_18_2,
        Self::V1_19_2,
        Self::V1_20_1,
        Self::V1_21_1,
        Self::V1_21_4,
        Self::V26x,
    ];

    /// Classifies any Netty-era Minecraft wire protocol number (`>= 5`) into
    /// its canonical [`ProtocolEra`]. Fails closed with [`ProtoError::InvalidData`]
    /// for pre-1.7.10 or negative protocol numbers (`< 5`).
    pub const fn from_protocol(protocol: i32) -> Result<Self, ProtoError> {
        match protocol {
            i32::MIN..=4 => Err(ProtoError::InvalidData),
            5..=46 => Ok(Self::V1_7_10),
            47..=339 => Ok(Self::V1_8_9),
            340..=734 => Ok(Self::V1_12_2),
            735..=757 => Ok(Self::V1_16_5),
            758..=759 => Ok(Self::V1_18_2),
            760..=762 => Ok(Self::V1_19_2),
            763 => Ok(Self::V1_20_1),
            764..=768 => Ok(Self::V1_21_1),
            769 => Ok(Self::V1_21_4),
            770..=i32::MAX => Ok(Self::V26x),
        }
    }

    /// Representative wire protocol number for this era anchor.
    pub const fn anchor_protocol(self) -> i32 {
        match self {
            Self::V1_7_10 => PROTOCOL_1_7_10,
            Self::V1_8_9 => PROTOCOL_1_8_9,
            Self::V1_12_2 => PROTOCOL_1_12_2,
            Self::V1_16_5 => PROTOCOL_1_16_5,
            Self::V1_18_2 => PROTOCOL_1_18_2,
            Self::V1_19_2 => PROTOCOL_1_19_2,
            Self::V1_20_1 => PROTOCOL_1_20_1,
            Self::V1_21_1 => PROTOCOL_1_21_1,
            Self::V1_21_4 => PROTOCOL_1_21_4,
            Self::V26x => PROTOCOL_26_X,
        }
    }

    /// Canonical human-readable name for this era (`"1.7.10"`..`"26.x"`).
    pub const fn canonical_name(self) -> &'static str {
        match self {
            Self::V1_7_10 => "1.7.10",
            Self::V1_8_9 => "1.8.9",
            Self::V1_12_2 => "1.12.2",
            Self::V1_16_5 => "1.16.5",
            Self::V1_18_2 => "1.18.2",
            Self::V1_19_2 => "1.19.2",
            Self::V1_20_1 => "1.20.1",
            Self::V1_21_1 => "1.21.1",
            Self::V1_21_4 => "1.21.4",
            Self::V26x => "26.x",
        }
    }

    /// Whether this era includes the Login -> Configuration -> Play phase
    /// (introduced in 1.20.2 / protocol `764`).
    pub const fn has_configuration_phase(self) -> bool {
        matches!(self, Self::V1_21_1 | Self::V1_21_4 | Self::V26x)
    }

    /// Whether `LoginSuccess` encodes the UUID as a dashed UTF-8 string
    /// (`1.7.10`–`1.15.2`) instead of a 16-byte binary UUID (`1.16+`).
    pub const fn uses_dashed_login_uuid(self) -> bool {
        matches!(self, Self::V1_7_10 | Self::V1_8_9 | Self::V1_12_2)
    }

    /// Whether network NBT omits the empty root tag name (`0x0A ... 0x00`),
    /// introduced alongside the Configuration phase in 1.20.2.
    pub const fn uses_anonymous_network_nbt(self) -> bool {
        matches!(self, Self::V1_21_1 | Self::V1_21_4 | Self::V26x)
    }

    /// Whether chunk packets use the legacy 1.7.10 primary/add section
    /// bitmask + block/metadata byte arrays (true only for `1.7.10`).
    pub const fn uses_legacy_1_7_10_chunk_bitmask(self) -> bool {
        matches!(self, Self::V1_7_10)
    }

    /// Whether Login `Set Compression` (`0x03`) exists in this era (`false`
    /// for `1.7.10` protocol `5`; `true` from `1.8` / protocol `47` onward).
    pub const fn has_compression_packet(self) -> bool {
        !matches!(self, Self::V1_7_10)
    }
}

// ---------------------------------------------------------------------------
// Minecraft 1.7.10 (Protocol 5, Forge FML) Wire Codecs
// ---------------------------------------------------------------------------

/// Serverbound Handshake (Handshaking C2S `0x00`) for Minecraft 1.7.10.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handshake1710 {
    /// Wire protocol version (`5` for 1.7.10).
    pub protocol_version: i32,
    /// Server hostname or address, optionally carrying `\0FML\0`.
    pub server_address: String,
    /// Target TCP port.
    pub server_port: u16,
    /// Next connection state (`1` = Status, `2` = Login).
    pub next_state: i32,
}

impl Handshake1710 {
    /// Returns `true` when the client included the 1.7.10 Forge FML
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

impl Packet for Handshake1710 {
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

/// Builds a strict Minecraft 1.7.10 Status Response JSON payload
/// (`version.name = "1.7.10"`, `version.protocol = 5`, `modinfo.type = "FML"`).
pub fn build_1_7_10_status_json(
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
        "{{\"version\":{{\"name\":\"1.7.10\",\"protocol\":{PROTOCOL_1_7_10}}},\"players\":{{\"max\":{max_players},\"online\":{online_players},\"sample\":[]}},\"description\":{{\"text\":\"{motd_esc}\"}},\"modinfo\":{{\"type\":\"FML\",\"modList\":[{mod_list}]}}}}"
    )
}

/// Serverbound Login Start (Login C2S `0x00`) for Minecraft 1.7.10.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginStart1710C2S {
    /// Player username.
    pub username: String,
}

impl Packet for LoginStart1710C2S {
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

/// Clientbound Login Success (Login S2C `0x02`) for Minecraft 1.7.10.
///
/// Protocol `5` encodes the player UUID as a dashed UTF-8 string and has **no**
/// `Set Compression` packet — Play starts immediately after `LoginSuccess`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginSuccess1710S2C {
    /// Dashed UUID string (e.g. `"00000000-0000-0000-0000-000000000000"`).
    pub uuid_dashed: String,
    /// Player username.
    pub username: String,
}

impl LoginSuccess1710S2C {
    /// Protocol 5 (`1.7.10`) has no `Set Compression` packet (`false`).
    pub const SUPPORTS_SET_COMPRESSION: bool = false;

    /// Returns `false` because protocol 5 (`1.7.10`) has no compression packet.
    pub const fn supports_compression() -> bool {
        Self::SUPPORTS_SET_COMPRESSION
    }
}

impl Packet for LoginSuccess1710S2C {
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

/// Clientbound Join Game (Play S2C `0x01`) for Minecraft 1.7.10.
///
/// Unlike 1.12.2 (`dimension: i32`, `reduced_debug_info: bool`), 1.7.10 encodes
/// `dimension` as a signed `i8` byte and has no `reduced_debug_info` field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinGame1710S2C {
    /// Player entity ID.
    pub entity_id: i32,
    /// Game mode (`0` survival, `1` creative, `2` adventure; `0x08` hardcore bit).
    pub gamemode: u8,
    /// Signed 8-bit dimension (`-1` Nether, `0` Overworld, `1` End).
    pub dimension: i8,
    /// Difficulty (`0` peaceful..`3` hard).
    pub difficulty: u8,
    /// Tab-list max players (`u8`).
    pub max_players: u8,
    /// World generator name (e.g. `"default"`, `"flat"`, `"BIOMESOP"`).
    pub level_type: String,
}

impl Packet for JoinGame1710S2C {
    const ID: i32 = 0x01;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_i32(self.entity_id);
        w.write_u8(self.gamemode);
        w.write_u8(self.dimension.cast_unsigned());
        w.write_u8(self.difficulty);
        w.write_u8(self.max_players);
        w.write_string(&self.level_type);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            entity_id: r.read_i32()?,
            gamemode: r.read_u8()?,
            dimension: r.read_u8()?.cast_signed(),
            difficulty: r.read_u8()?,
            max_players: r.read_u8()?,
            level_type: r.read_string()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Clientbound Spawn Position (Play S2C `0x05`) for Minecraft 1.7.10.
///
/// Protocol `5` sends three separate big-endian `i32` coordinates `(x, y, z)`,
/// not the 64-bit packed `BlockPos` introduced in 1.8.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpawnPosition1710S2C {
    /// Spawn X coordinate.
    pub x: i32,
    /// Spawn Y coordinate.
    pub y: i32,
    /// Spawn Z coordinate.
    pub z: i32,
}

impl Packet for SpawnPosition1710S2C {
    const ID: i32 = 0x05;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_i32(self.x);
        w.write_i32(self.y);
        w.write_i32(self.z);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            x: r.read_i32()?,
            y: r.read_i32()?,
            z: r.read_i32()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Play Keep Alive (`0x00` in both S2C and C2S directions) for Minecraft 1.7.10.
///
/// Protocol `5` uses a 32-bit big-endian `i32` identifier (not VarInt or `i64`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeepAlive1710 {
    /// 32-bit keep-alive identifier.
    pub id: i32,
}

impl Packet for KeepAlive1710 {
    const ID: i32 = 0x00;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_i32(self.id);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self { id: r.read_i32()? };
        finish(&r)?;
        Ok(packet)
    }
}

/// Clientbound Chat Message (Play S2C `0x02`) for Minecraft 1.7.10.
///
/// Protocol `5` carries only the JSON text component string (the `position`
/// byte was added in 1.8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessage1710S2C {
    /// JSON text component payload.
    pub json_data: String,
}

impl Packet for ChatMessage1710S2C {
    const ID: i32 = 0x02;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_string(&self.json_data);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            json_data: r.read_string()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Serverbound Chat Message (Play C2S `0x01`) for Minecraft 1.7.10.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessage1710C2S {
    /// Raw chat message or slash command text.
    pub message: String,
}

impl Packet for ChatMessage1710C2S {
    const ID: i32 = 0x01;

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

// ---------------------------------------------------------------------------
// Minecraft 26.x Modern (PROTOCOL_26_X = 775 / >= 770) Wire Codecs
// ---------------------------------------------------------------------------

/// Serverbound Handshake (Handshaking C2S `0x00`) for Minecraft 26.x (`>= 770`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handshake26x {
    /// Negotiated wire protocol number (`>= 770`, default anchor `775`).
    pub protocol_version: i32,
    /// Server hostname or address, optionally carrying proxy/FML markers.
    pub server_address: String,
    /// Target TCP port.
    pub server_port: u16,
    /// Next connection state (`1` = Status, `2` = Login, `3` = Transfer).
    pub next_state: i32,
}

impl Handshake26x {
    /// Returns `true` when `protocol_version` falls in the 26.x modern era (`>= 770`).
    pub const fn is_26_x(&self) -> bool {
        self.protocol_version >= PROTOCOL_26_X_MIN
    }

    /// Returns `server_address` stripped of any trailing Forge/Bungee `\0...` marker.
    pub fn clean_host(&self) -> &str {
        self.server_address
            .split_once('\0')
            .map_or(self.server_address.as_str(), |(host, _)| host)
    }
}

impl Packet for Handshake26x {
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

/// Builds a strict Minecraft 26.x Status Response JSON payload echoing the
/// client's protocol number (`>= 770`) with `enforcesSecureChat: false`.
///
/// Fails closed with [`ProtoError::InvalidData`] if `client_protocol < 770`
/// or `version_name` is empty.
pub fn build_26_x_status_json(
    version_name: &str,
    client_protocol: i32,
    motd: &str,
    max_players: i32,
    online_players: i32,
) -> Result<String, ProtoError> {
    if client_protocol < PROTOCOL_26_X_MIN || version_name.is_empty() {
        return Err(ProtoError::InvalidData);
    }
    let mut name_esc = String::with_capacity(version_name.len());
    escape_json_string(version_name, &mut name_esc);
    let mut motd_esc = String::with_capacity(motd.len());
    escape_json_string(motd, &mut motd_esc);

    Ok(format!(
        "{{\"version\":{{\"name\":\"{name_esc}\",\"protocol\":{client_protocol}}},\"players\":{{\"max\":{max_players},\"online\":{online_players},\"sample\":[]}},\"description\":{{\"text\":\"{motd_esc}\"}},\"enforcesSecureChat\":false}}"
    ))
}

/// Serverbound Login Start (Login C2S `0x00`) for Minecraft 26.x (`>= 770`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginStart26xC2S {
    /// Player username.
    pub username: String,
    /// Player UUID (16 big-endian bytes).
    pub uuid: [u8; 16],
}

impl Packet for LoginStart26xC2S {
    const ID: i32 = 0x00;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_string(&self.username);
        w.write_uuid(&self.uuid);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            username: r.read_string()?,
            uuid: r.read_uuid()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Clientbound Login Success (Login S2C `0x02`) for Minecraft 26.x (`>= 770`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginSuccess26xS2C {
    /// Accepted player UUID (16 big-endian bytes).
    pub uuid: [u8; 16],
    /// Accepted player username.
    pub username: String,
    /// Number of signed profile properties (`VarInt`, non-negative).
    pub properties_count: i32,
}

impl Packet for LoginSuccess26xS2C {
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

/// Serverbound Client Information (Configuration C2S `0x00`) for Minecraft 26.x (`>= 770`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientInfo26xC2S {
    /// Client locale, e.g. `"en_us"`.
    pub locale: String,
    /// Client render distance in chunks.
    pub view_distance: u8,
    /// Chat visibility mode (`0` enabled, `1` commands only, `2` hidden).
    pub chat_mode: i32,
    /// Whether chat colors are enabled.
    pub chat_colors: bool,
    /// Displayed skin parts bitmask.
    pub skin_parts: u8,
    /// Main hand (`0` left, `1` right).
    pub main_hand: i32,
    /// Whether text filtering is enabled.
    pub text_filtering: bool,
    /// Whether the client allows appearing in server player listings.
    pub allow_server_listings: bool,
    /// Particle status level (`0` all, `1` decreased, `2` minimal).
    pub particle_status: i32,
}

impl Packet for ClientInfo26xC2S {
    const ID: i32 = 0x00;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_string(&self.locale);
        w.write_u8(self.view_distance);
        w.write_varint(self.chat_mode);
        w.write_bool(self.chat_colors);
        w.write_u8(self.skin_parts);
        w.write_varint(self.main_hand);
        w.write_bool(self.text_filtering);
        w.write_bool(self.allow_server_listings);
        w.write_varint(self.particle_status);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            locale: r.read_string()?,
            view_distance: r.read_u8()?,
            chat_mode: r.read_varint()?,
            chat_colors: r.read_bool()?,
            skin_parts: r.read_u8()?,
            main_hand: r.read_varint()?,
            text_filtering: r.read_bool()?,
            allow_server_listings: r.read_bool()?,
            particle_status: r.read_varint()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}
