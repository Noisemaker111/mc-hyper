//! Typed packets for the vanilla 1.21.1 (protocol 767) connection
//! lifecycle: Handshaking -> Status or Login -> Configuration -> Play.
//!
//! Each packet's [`Packet::encode`] returns its payload bytes only (no
//! packet id, no frame length); use [`crate::codec::encode_frame`] with
//! the packet's `ID` to frame it, and [`Packet::decode`] on a frame's
//! payload to parse it back. Decoding is strict: truncation and trailing
//! bytes are errors.

use crate::ProtoError;
use crate::codec::{BlockPos, WireReader, WireWriter};

/// Connection lifecycle states, in transition order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConnectionState {
    /// Before the handshake packet chooses Status or Login.
    Handshaking,
    /// Server-list ping/pong.
    Status,
    /// Authentication/login exchange.
    Login,
    /// Client settings + registries, before gameplay.
    Configuration,
    /// Gameplay.
    Play,
}

/// Wire protocol version. Newtypes around the protocol number so new
/// versions slot in without reshaping packets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProtocolVersion(pub i32);

impl ProtocolVersion {
    /// Minecraft 1.21.1.
    pub const V1_21_1: Self = Self(767);

    /// Creates a version from its protocol number.
    pub const fn new(protocol: i32) -> Self {
        Self(protocol)
    }

    /// The raw protocol number.
    pub const fn get(self) -> i32 {
        self.0
    }
}

impl Default for ProtocolVersion {
    fn default() -> Self {
        Self::V1_21_1
    }
}

/// Common packet behaviour: payload-only encode/decode with a fixed id.
pub trait Packet: Sized {
    /// The vanilla packet id for this packet.
    const ID: i32;

    /// Encodes the payload (no frame length, no packet id).
    fn encode(&self) -> Vec<u8>;

    /// Decodes a payload produced by [`Packet::encode`], rejecting
    /// truncation and trailing bytes.
    fn decode(bytes: &[u8]) -> Result<Self, ProtoError>;
}

fn finish(reader: &WireReader<'_>) -> Result<(), ProtoError> {
    reader.ensure_done()
}

/// Serverbound handshake (0x00): protocol, address, port, next state
/// (1 = Status, 2 = Login).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handshake {
    /// Negotiated wire protocol number.
    pub protocol_version: i32,
    /// Address the client connected to.
    pub server_addr: String,
    /// Port the client connected to.
    pub server_port: u16,
    /// Next state after handshake (1 = Status, 2 = Login).
    pub next_state: i32,
}

impl Packet for Handshake {
    const ID: i32 = 0x00;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_varint(self.protocol_version);
        w.write_string(&self.server_addr);
        w.write_u16(self.server_port);
        w.write_varint(self.next_state);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            protocol_version: r.read_varint()?,
            server_addr: r.read_string()?,
            server_port: r.read_u16()?,
            next_state: r.read_varint()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Serverbound status request (0x00), empty payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusRequest;

impl Packet for StatusRequest {
    const ID: i32 = 0x00;

    fn encode(&self) -> Vec<u8> {
        Vec::new()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        WireReader::new(bytes).ensure_done()?;
        Ok(Self)
    }
}

/// Clientbound status response (0x00): the server-list JSON document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusResponse {
    /// The JSON status document.
    pub json: String,
}

impl Packet for StatusResponse {
    const ID: i32 = 0x00;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_string(&self.json);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            json: r.read_string()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Serverbound status ping (0x01): an opaque i64 echoed back as pong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PingRequest {
    /// Opaque payload echoed in the pong.
    pub payload: i64,
}

impl Packet for PingRequest {
    const ID: i32 = 0x01;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_i64(self.payload);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            payload: r.read_i64()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Clientbound status pong (0x01): the ping payload echoed verbatim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PongResponse {
    /// The ping payload, echoed.
    pub payload: i64,
}

impl Packet for PongResponse {
    const ID: i32 = 0x01;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_i64(self.payload);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            payload: r.read_i64()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Serverbound login start (0x00): claimed name and UUID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginStart {
    /// Player name.
    pub name: String,
    /// Player UUID (16 big-endian bytes).
    pub uuid: [u8; 16],
}

impl Packet for LoginStart {
    const ID: i32 = 0x00;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_string(&self.name);
        w.write_uuid(&self.uuid);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            name: r.read_string()?,
            uuid: r.read_uuid()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Clientbound login success (0x02): accepted UUID and username.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginSuccess {
    /// Accepted player UUID.
    pub uuid: [u8; 16],
    /// Accepted username.
    pub username: String,
}

impl Packet for LoginSuccess {
    const ID: i32 = 0x02;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_uuid(&self.uuid);
        w.write_string(&self.username);
        w.write_varint(0);
        w.write_bool(false);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let uuid = r.read_uuid()?;
        let username = r.read_string()?;
        let properties_count = r.read_varint()?;
        if properties_count < 0 {
            return Err(ProtoError::InvalidData);
        }
        for _ in 0..properties_count {
            let _name = r.read_string()?;
            let _value = r.read_string()?;
            let is_signed = r.read_bool()?;
            if is_signed {
                let _signature = r.read_string()?;
            }
        }
        let _strict_error_handling = r.read_bool()?;
        finish(&r)?;
        Ok(Self { uuid, username })
    }
}

/// Serverbound login acknowledged (0x03), empty payload: moves the
/// connection into Configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoginAcknowledged;

impl Packet for LoginAcknowledged {
    const ID: i32 = 0x03;

    fn encode(&self) -> Vec<u8> {
        Vec::new()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        WireReader::new(bytes).ensure_done()?;
        Ok(Self)
    }
}

/// Serverbound client information (Configuration 0x00): locale and
/// gameplay display preferences.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientInformation {
    /// Client locale, e.g. `en_US`.
    pub locale: String,
    /// View distance in chunks.
    pub view_distance: u8,
    /// Chat visibility mode.
    pub chat_mode: i32,
    /// Whether chat colors are enabled.
    pub chat_colors: bool,
    /// Shown skin parts bitmask.
    pub skin_parts: u8,
    /// Main hand (0 = left, 1 = right).
    pub main_hand: i32,
}

impl Packet for ClientInformation {
    const ID: i32 = 0x00;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_string(&self.locale);
        w.write_u8(self.view_distance);
        w.write_varint(self.chat_mode);
        w.write_bool(self.chat_colors);
        w.write_u8(self.skin_parts);
        w.write_varint(self.main_hand);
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
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Clientbound finish configuration (Configuration 0x03), empty payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FinishConfiguration;

impl Packet for FinishConfiguration {
    const ID: i32 = 0x03;

    fn encode(&self) -> Vec<u8> {
        Vec::new()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        WireReader::new(bytes).ensure_done()?;
        Ok(Self)
    }
}

/// Serverbound acknowledge finish configuration (Configuration 0x03),
/// empty payload: moves the connection into Play.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AcknowledgeFinishConfiguration;

impl Packet for AcknowledgeFinishConfiguration {
    const ID: i32 = 0x03;

    fn encode(&self) -> Vec<u8> {
        Vec::new()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        WireReader::new(bytes).ensure_done()?;
        Ok(Self)
    }
}

/// Clientbound play login (0x2B): assigns the player entity and world
/// parameters on entering Play.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayLogin {
    /// Assigned entity id.
    pub entity_id: i32,
    /// Whether the world is hardcore.
    pub hardcore: bool,
    /// Dimension identifier, e.g. `minecraft:overworld`.
    pub dimension_name: String,
    /// Max players on the server.
    pub max_players: i32,
    /// View distance in chunks.
    pub view_distance: i32,
    /// Simulation distance in chunks.
    pub simulation_distance: i32,
}

impl Packet for PlayLogin {
    const ID: i32 = 0x2B;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_i32(self.entity_id);
        w.write_bool(self.hardcore);
        w.write_string(&self.dimension_name);
        w.write_varint(self.max_players);
        w.write_varint(self.view_distance);
        w.write_varint(self.simulation_distance);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            entity_id: r.read_i32()?,
            hardcore: r.read_bool()?,
            dimension_name: r.read_string()?,
            max_players: r.read_varint()?,
            view_distance: r.read_varint()?,
            simulation_distance: r.read_varint()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Clientbound keep-alive (Play 0x26): the client must echo the id back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeepAliveClientbound {
    /// Keep-alive id to echo.
    pub id: i64,
}

impl Packet for KeepAliveClientbound {
    const ID: i32 = 0x26;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_i64(self.id);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            id: r.read_i64()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Serverbound keep-alive reply (Play 0x18): echoes the clientbound id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeepAliveServerbound {
    /// Echoed keep-alive id.
    pub id: i64,
}

impl Packet for KeepAliveServerbound {
    const ID: i32 = 0x18;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_i64(self.id);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            id: r.read_i64()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Serverbound set player position (Play 0x1A).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SetPlayerPosition {
    /// Player x coordinate.
    pub x: f64,
    /// Player y coordinate.
    pub y: f64,
    /// Player z coordinate.
    pub z: f64,
    /// Whether the player is on the ground.
    pub on_ground: bool,
}

impl Packet for SetPlayerPosition {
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
        let packet = Self {
            x: r.read_f64()?,
            y: r.read_f64()?,
            z: r.read_f64()?,
            on_ground: r.read_bool()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Clientbound block update (Play 0x09): a single block changed state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockUpdate {
    /// Position of the changed block.
    pub pos: BlockPos,
    /// New block state id.
    pub block_state_id: i32,
}

impl Packet for BlockUpdate {
    const ID: i32 = 0x09;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_block_pos(self.pos);
        w.write_varint(self.block_state_id);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            pos: r.read_block_pos()?,
            block_state_id: r.read_varint()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Serverbound set-block action (Play, loopback mutation request —
/// loopback-only id 0x7F, not a vanilla packet): asks the server to set
/// a block state, which it answers with a clientbound [`BlockUpdate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetBlockAction {
    /// Position to mutate.
    pub pos: BlockPos,
    /// Requested block state id.
    pub block_state_id: i32,
}

impl Packet for SetBlockAction {
    const ID: i32 = 0x7F;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_block_pos(self.pos);
        w.write_varint(self.block_state_id);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            pos: r.read_block_pos()?,
            block_state_id: r.read_varint()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Clientbound play disconnect (0x1D): kicks the player with a reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayDisconnect {
    /// Human-readable disconnect reason.
    pub reason: String,
}

impl Packet for PlayDisconnect {
    const ID: i32 = 0x1D;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_string(&self.reason);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            reason: r.read_string()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Clientbound login set-compression (Login 0x03): switches the
/// connection to threshold compression from the next packet onward.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetCompression {
    /// Compression threshold in bytes; packets at or above it are
    /// zlib-compressed, smaller ones are sent verbatim.
    pub threshold: i32,
}

impl Packet for SetCompression {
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

/// Clientbound level chunk with light (Play 0x27, 1.21.1): one full
/// chunk column of section data plus its light masks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkDataPacket {
    /// Chunk column x coordinate.
    pub chunk_x: i32,
    /// Chunk column z coordinate.
    pub chunk_z: i32,
    /// Serialized heightmaps NBT bytes (raw anonymous network NBT,
    /// no length prefix).
    pub heightmaps_nbt: Vec<u8>,
    /// Serialized chunk-section data bytes (VarInt length-prefixed).
    pub section_data: Vec<u8>,
    /// Number of block entities carried separately from the sections.
    pub block_entity_count: i32,
    /// Sky-light section bitmask words (VarInt count + big-endian i64s).
    pub sky_light_mask: Vec<i64>,
    /// Block-light section bitmask words (VarInt count + big-endian i64s).
    pub block_light_mask: Vec<i64>,
    /// Empty sky-light section bitmask words.
    pub empty_sky_light_mask: Vec<i64>,
    /// Empty block-light section bitmask words.
    pub empty_block_light_mask: Vec<i64>,
    /// Sky-light nibble arrays for sections set in `sky_light_mask`.
    pub sky_light_arrays: Vec<Vec<u8>>,
    /// Block-light nibble arrays for sections set in `block_light_mask`.
    pub block_light_arrays: Vec<Vec<u8>>,
}

fn write_i64_vec(w: &mut WireWriter, values: &[i64]) {
    w.write_varint(i32::try_from(values.len()).unwrap_or(i32::MAX));
    for value in values {
        w.write_i64(*value);
    }
}

fn read_i64_vec(r: &mut WireReader<'_>) -> Result<Vec<i64>, ProtoError> {
    let count = r.read_varint()?;
    if count < 0 {
        return Err(ProtoError::InvalidData);
    }
    let mut out = Vec::new();
    for _ in 0..count {
        out.push(r.read_i64()?);
    }
    Ok(out)
}

fn read_byte_arrays(r: &mut WireReader<'_>) -> Result<Vec<Vec<u8>>, ProtoError> {
    let count = r.read_varint()?;
    if count < 0 {
        return Err(ProtoError::InvalidData);
    }
    let mut out = Vec::new();
    for _ in 0..count {
        out.push(r.read_byte_slice()?);
    }
    Ok(out)
}

impl Packet for ChunkDataPacket {
    const ID: i32 = 0x27;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_i32(self.chunk_x);
        w.write_i32(self.chunk_z);
        if self.heightmaps_nbt.is_empty() {
            w.write_raw(&[0x0A, 0x00]);
        } else {
            w.write_raw(&self.heightmaps_nbt);
        }
        w.write_byte_slice(&self.section_data);
        w.write_varint(self.block_entity_count);
        write_i64_vec(&mut w, &self.sky_light_mask);
        write_i64_vec(&mut w, &self.block_light_mask);
        write_i64_vec(&mut w, &self.empty_sky_light_mask);
        write_i64_vec(&mut w, &self.empty_block_light_mask);
        w.write_varint(i32::try_from(self.sky_light_arrays.len()).unwrap_or(i32::MAX));
        for array in &self.sky_light_arrays {
            w.write_byte_slice(array);
        }
        w.write_varint(i32::try_from(self.block_light_arrays.len()).unwrap_or(i32::MAX));
        for array in &self.block_light_arrays {
            w.write_byte_slice(array);
        }
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut head = WireReader::new(bytes);
        let chunk_x = head.read_i32()?;
        let chunk_z = head.read_i32()?;
        let nbt_len = crate::vanilla_1_21_1::anonymous_nbt_len(&bytes[8..])?;
        let heightmaps_nbt = bytes[8..8 + nbt_len].to_vec();
        let mut r = WireReader::new(&bytes[8 + nbt_len..]);
        let packet = Self {
            chunk_x,
            chunk_z,
            heightmaps_nbt,
            section_data: r.read_byte_slice()?,
            block_entity_count: r.read_varint()?,
            sky_light_mask: read_i64_vec(&mut r)?,
            block_light_mask: read_i64_vec(&mut r)?,
            empty_sky_light_mask: read_i64_vec(&mut r)?,
            empty_block_light_mask: read_i64_vec(&mut r)?,
            sky_light_arrays: read_byte_arrays(&mut r)?,
            block_light_arrays: read_byte_arrays(&mut r)?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Clientbound set chunk cache center (Play 0x54, 1.21.1): recenters
/// the client's chunk loading around this column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetCenterChunk {
    /// New center chunk x coordinate.
    pub chunk_x: i32,
    /// New center chunk z coordinate.
    pub chunk_z: i32,
}

impl Packet for SetCenterChunk {
    const ID: i32 = 0x54;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_varint(self.chunk_x);
        w.write_varint(self.chunk_z);
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let packet = Self {
            chunk_x: r.read_varint()?,
            chunk_z: r.read_varint()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}

/// Clientbound synchronize player position (Play 0x40, 1.21.1):
/// teleports/syncs the player to an absolute position and rotation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SynchronizePlayerPosition {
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
    /// Relative-movement flag bitmask.
    pub flags: u8,
    /// Teleport id the client echoes in its confirmation packet.
    pub teleport_id: i32,
}

impl Packet for SynchronizePlayerPosition {
    const ID: i32 = 0x40;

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
            x: r.read_f64()?,
            y: r.read_f64()?,
            z: r.read_f64()?,
            yaw: r.read_f32()?,
            pitch: r.read_f32()?,
            flags: r.read_u8()?,
            teleport_id: r.read_varint()?,
        };
        finish(&r)?;
        Ok(packet)
    }
}
