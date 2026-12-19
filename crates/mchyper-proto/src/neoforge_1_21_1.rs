//! Real NeoForge 1.21.1 Configuration-phase custom-payload handshake
//! codecs, verified against NeoForge 21.1.267 bytecode: the
//! `c:version` / `c:register` common-networking payloads and the
//! `neoforge:*` modded-network negotiation, known-data-map, config
//! file, and frozen-registry-sync payloads.
//!
//! Each payload is the raw body carried inside a
//! [`CustomPayloadPacket`] on its channel. [`Self::encode`] /
//! [`Self::decode`] (inherent methods on each payload type) produce and
//! strictly parse that body, and `to_custom_payload` wraps it with its
//! channel string. All decoding fails closed: truncation, negative
//! counts, invalid ordinals/identifiers/booleans, and trailing bytes
//! are errors.
//!
//! Wire layouts (counts and ordinals are VarInts, strings are
//! VarInt-length-prefixed UTF-8, booleans are single 0/1 bytes):
//! - `c:version`: VarInt count + VarInt versions.
//! - `c:register`: VarInt version + UTF-8 protocol string
//!   (`"configuration"` or `"play"`) + VarInt count + channel strings.
//! - `neoforge:register`: VarInt map count; each entry is a VarInt
//!   protocol ordinal (`0=handshaking, 1=play, 2=status, 3=login,
//!   4=configuration`), a VarInt component count, then each component:
//!   resource-location string (id), UTF-8 version string,
//!   `Optional<PacketFlow>` (bool present + VarInt ordinal
//!   `0=serverbound, 1=clientbound` when present), bool (optional).
//!   The empty server query is `[0x00]`.
//! - `neoforge:network`: VarInt outer map count; each entry is a
//!   VarInt protocol ordinal, a VarInt inner map count, then each
//!   entry: resource-location map key string plus a network channel
//!   (resource-location id string + UTF-8 chosen-version string).
//! - `neoforge:known_registry_data_maps` (and its reply): VarInt
//!   registry map count; each entry is a resource-location registry
//!   string, a VarInt list count, then each item (resource-location
//!   id string + UTF-8 mandatory flag). Empty is `[0x00]`.
//! - `neoforge:config_file`: file-name string + VarInt-length byte array.
//! - `neoforge:frozen_registry_sync_start`: VarInt count + registry
//!   identifier strings; empty is `[0x00]`.
//! - `neoforge:frozen_registry`: registry identifier string + VarInt id
//!   count + `(VarInt numeric_id, resource-location name)` pairs +
//!   VarInt alias count + `(resource-location from, resource-location
//!   to)` pairs.
//! - `neoforge:frozen_registry_sync_completed`: empty (0 bytes).

use std::collections::{BTreeMap, BTreeSet};

use crate::ProtoError;
use crate::codec::{WireReader, WireWriter};
use crate::plugin_channel::CustomPayloadPacket;

/// Common-networking version negotiation channel.
pub const CHANNEL_COMMON_REGISTER: &str = "c:register";
/// Common-networking version channel.
pub const CHANNEL_COMMON_VERSION: &str = "c:version";
/// NeoForge modded-network query channel (C2S/S2C).
pub const CHANNEL_NEOFORGE_REGISTER: &str = "neoforge:register";
/// NeoForge modded-network query channel (legacy constant name).
pub const CHANNEL_NEOFORGE_MODDED_NETWORK_QUERY: &str = CHANNEL_NEOFORGE_REGISTER;
/// NeoForge modded-network setup channel (S2C).
pub const CHANNEL_NEOFORGE_NETWORK: &str = "neoforge:network";
/// NeoForge modded-network setup channel (legacy constant name).
pub const CHANNEL_NEOFORGE_MODDED_NETWORK_SETUP: &str = CHANNEL_NEOFORGE_NETWORK;
/// NeoForge known registry data maps channel (S2C).
pub const CHANNEL_NEOFORGE_KNOWN_DATA_MAPS: &str = "neoforge:known_registry_data_maps";
/// NeoForge known registry data maps reply channel (C2S).
pub const CHANNEL_NEOFORGE_KNOWN_DATA_MAPS_REPLY: &str = "neoforge:known_registry_data_maps_reply";
/// NeoForge config file channel (S2C).
pub const CHANNEL_NEOFORGE_CONFIG_FILE: &str = "neoforge:config_file";
/// NeoForge frozen registry payload channel (S2C).
pub const CHANNEL_NEOFORGE_FROZEN_REGISTRY: &str = "neoforge:frozen_registry";
/// NeoForge frozen registry sync start channel (S2C).
pub const CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_START: &str = "neoforge:frozen_registry_sync_start";
/// NeoForge frozen registry sync completed channel (S2C/C2S).
pub const CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_COMPLETED: &str =
    "neoforge:frozen_registry_sync_completed";
/// NeoForge sync tiers channel (S2C).
pub const CHANNEL_NEOFORGE_SYNC_TIERS: &str = "neoforge:sync_tiers";

/// Protocol string carried by `c:register` for the configuration phase.
pub const COMMON_PROTOCOL_CONFIGURATION: &str = "configuration";
/// Protocol string carried by `c:register` for the play phase.
pub const COMMON_PROTOCOL_PLAY: &str = "play";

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

/// Whether `value` is a valid Minecraft 1.21.1 `ResourceLocation` `ns:path`
/// with a non-empty namespace, a single colon, and valid ASCII identifier
/// characters. An empty path (`"ns:"`) is valid in Minecraft 1.21.1 because
/// `ResourceLocation.isValidPath("")` returns `true`.
fn is_namespaced(value: &str) -> bool {
    let Some((namespace, path)) = value.split_once(':') else {
        return false;
    };
    if namespace.is_empty() || path.contains(':') {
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

/// Connection protocol carried as a VarInt ordinal in the modded
/// network query / setup maps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ConnectionProtocol {
    /// Ordinal 0.
    Handshaking = 0,
    /// Ordinal 1.
    Play = 1,
    /// Ordinal 2.
    Status = 2,
    /// Ordinal 3.
    Login = 3,
    /// Ordinal 4.
    Configuration = 4,
}

impl ConnectionProtocol {
    /// All protocols in ordinal order.
    pub const ALL: [Self; 5] = [
        Self::Handshaking,
        Self::Play,
        Self::Status,
        Self::Login,
        Self::Configuration,
    ];

    /// Wire ordinal of this protocol.
    pub const fn ordinal(self) -> i32 {
        self as i32
    }

    /// Protocol for a wire ordinal; rejects anything outside `0..=4`.
    pub fn from_ordinal(ordinal: i32) -> Result<Self, ProtoError> {
        match ordinal {
            0 => Ok(Self::Handshaking),
            1 => Ok(Self::Play),
            2 => Ok(Self::Status),
            3 => Ok(Self::Login),
            4 => Ok(Self::Configuration),
            _ => Err(ProtoError::InvalidData),
        }
    }

    /// `ConnectionProtocol.id()` string (`"configuration"`, `"play"`, ...).
    pub const fn id(self) -> &'static str {
        match self {
            Self::Handshaking => "handshaking",
            Self::Play => "play",
            Self::Status => "status",
            Self::Login => "login",
            Self::Configuration => "configuration",
        }
    }
}

fn read_protocol(r: &mut WireReader<'_>) -> Result<ConnectionProtocol, ProtoError> {
    ConnectionProtocol::from_ordinal(r.read_varint()?)
}

fn raw_hex(bytes: &[u8], offset: usize, len: usize) -> String {
    let end = offset.saturating_add(len).min(bytes.len());
    let Some(slice) = bytes.get(offset.min(bytes.len())..end) else {
        return "[]".to_owned();
    };
    let hex: Vec<String> = slice.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("[{}]", hex.join(" "))
}

fn field_error(field: &str, context: &str, offset: usize, detail: String) -> String {
    if context.is_empty() {
        format!(
            "neoforge:register decode failed at field {field} (byte offset {offset}): {detail}"
        )
    } else {
        format!(
            "neoforge:register decode failed at field {field}[{context}] (byte offset {offset}): {detail}"
        )
    }
}

fn string_snippet(value: &str) -> String {
    const MAX_CHARS: usize = 96;
    let total_chars = value.chars().count();
    let mut snippet: String = value.chars().take(MAX_CHARS).collect();
    if total_chars > MAX_CHARS {
        snippet.push_str("...");
    }
    format!("{snippet:?} (chars={total_chars}, bytes={})", value.len())
}

fn read_varint_diag(
    r: &mut WireReader<'_>,
    bytes: &[u8],
    field: &str,
    context: &str,
    offset: usize,
) -> Result<i32, String> {
    match r.read_varint() {
        Ok(value) => Ok(value),
        Err(err) => Err(field_error(
            field,
            context,
            offset,
            format!(
                "VarInt decode failed: {err:?}; raw={}",
                raw_hex(bytes, offset, 8)
            ),
        )),
    }
}

fn read_count_diag(
    r: &mut WireReader<'_>,
    bytes: &[u8],
    field: &str,
    context: &str,
    offset: usize,
) -> Result<usize, String> {
    let value = read_varint_diag(r, bytes, field, context, offset)?;
    if value < 0 {
        return Err(field_error(
            field,
            context,
            offset,
            format!(
                "negative count {value}; raw={}",
                raw_hex(bytes, offset, 8)
            ),
        ));
    }
    Ok(value.cast_unsigned() as usize)
}

fn read_string_diag(
    r: &mut WireReader<'_>,
    bytes: &[u8],
    field: &str,
    context: &str,
    offset: usize,
) -> Result<String, String> {
    match r.read_string() {
        Ok(value) => Ok(value),
        Err(err) => Err(field_error(
            field,
            context,
            offset,
            format!(
                "string decode failed: {err:?}; raw={}",
                raw_hex(bytes, offset, 8)
            ),
        )),
    }
}

fn read_bool_diag(
    r: &mut WireReader<'_>,
    bytes: &[u8],
    field: &str,
    context: &str,
    offset: usize,
) -> Result<bool, String> {
    let byte = match r.read_u8() {
        Ok(byte) => byte,
        Err(err) => {
            return Err(field_error(
                field,
                context,
                offset,
                format!("boolean decode failed: {err:?}"),
            ));
        }
    };
    match byte {
        0 => Ok(false),
        1 => Ok(true),
        other => Err(field_error(
            field,
            context,
            offset,
            format!(
                "invalid boolean byte {other} (expected 0 or 1); raw={}",
                raw_hex(bytes, offset, 4)
            ),
        )),
    }
}

fn read_component_diag(
    r: &mut WireReader<'_>,
    bytes: &[u8],
    context: &str,
) -> Result<ModdedNetworkComponent, String> {
    let id_offset = r.position();
    let id = read_string_diag(r, bytes, "id", context, id_offset)?;
    if !is_namespaced(&id) {
        return Err(field_error(
            "id",
            context,
            id_offset,
            format!(
                "invalid resource location {}; raw={}",
                string_snippet(&id),
                raw_hex(bytes, id_offset, 8)
            ),
        ));
    }
    let version_offset = r.position();
    let version = read_string_diag(r, bytes, "version", context, version_offset)?;
    let flow_present_offset = r.position();
    let flow_present = read_bool_diag(
        r,
        bytes,
        "flow_present",
        context,
        flow_present_offset,
    )?;
    let flow = if flow_present {
        let flow_offset = r.position();
        let raw_flow = read_varint_diag(r, bytes, "flow_ordinal", context, flow_offset)?;
        match PacketFlow::from_ordinal(raw_flow) {
            Ok(flow) => Some(flow),
            Err(_) => {
                return Err(field_error(
                    "flow_ordinal",
                    context,
                    flow_offset,
                    format!(
                        "invalid PacketFlow ordinal {raw_flow} (expected 0=serverbound or 1=clientbound); raw={}",
                        raw_hex(bytes, flow_offset, 8)
                    ),
                ));
            }
        }
    } else {
        None
    };
    let optional_offset = r.position();
    let optional = read_bool_diag(r, bytes, "optional", context, optional_offset)?;
    Ok(ModdedNetworkComponent {
        id,
        version,
        flow,
        optional,
    })
}

/// Packet direction carried as an optional VarInt ordinal in a
/// modded-network component.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PacketFlow {
    /// Ordinal 0.
    Serverbound = 0,
    /// Ordinal 1.
    Clientbound = 1,
}

impl PacketFlow {
    /// Wire ordinal of this flow.
    pub const fn ordinal(self) -> i32 {
        self as i32
    }

    /// Flow for a wire ordinal; rejects anything outside `0..=1`.
    pub fn from_ordinal(ordinal: i32) -> Result<Self, ProtoError> {
        match ordinal {
            0 => Ok(Self::Serverbound),
            1 => Ok(Self::Clientbound),
            _ => Err(ProtoError::InvalidData),
        }
    }
}

/// `c:version` payload: the supported common-networking versions.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CommonVersionPayload {
    /// Supported common-networking versions (default `[1]`).
    pub versions: Vec<i32>,
}

impl Default for CommonVersionPayload {
    fn default() -> Self {
        Self { versions: vec![1] }
    }
}

impl CommonVersionPayload {
    /// Channel this payload travels on.
    pub const CHANNEL: &'static str = CHANNEL_COMMON_VERSION;

    /// Encodes the raw payload body (no channel string, no frame).
    pub fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        write_count(&mut w, self.versions.len());
        for version in &self.versions {
            w.write_varint(*version);
        }
        w.into_bytes()
    }

    /// Decodes a raw payload body produced by [`Self::encode`],
    /// rejecting truncation, negative counts, and trailing bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let count = read_count(&mut r)?;
        let mut versions = Vec::new();
        for _ in 0..count {
            versions.push(r.read_varint()?);
        }
        finish(&r)?;
        Ok(Self { versions })
    }

    /// Wraps the payload as a custom payload on [`Self::CHANNEL`].
    pub fn to_custom_payload(&self) -> CustomPayloadPacket {
        CustomPayloadPacket::new(Self::CHANNEL, self.encode())
    }

    /// Channel this payload travels on.
    pub fn channel(&self) -> &'static str {
        Self::CHANNEL
    }
}

/// `c:register` payload: a common-networking version, the protocol id
/// (`"configuration"` or `"play"`), plus the channel identifiers being
/// registered for that protocol.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CommonRegisterPayload {
    /// Common-networking version being registered.
    pub version: i32,
    /// Protocol id string: `"configuration"` or `"play"`.
    pub protocol: String,
    /// Channel identifiers (`ns:path` strings).
    pub channels: Vec<String>,
}

impl CommonRegisterPayload {
    /// Channel this payload travels on.
    pub const CHANNEL: &'static str = CHANNEL_COMMON_REGISTER;

    /// A registration for the configuration protocol.
    pub fn configuration(channels: Vec<String>) -> Self {
        Self {
            version: 1,
            protocol: COMMON_PROTOCOL_CONFIGURATION.to_owned(),
            channels,
        }
    }

    /// A registration for the play protocol.
    pub fn play(channels: Vec<String>) -> Self {
        Self {
            version: 1,
            protocol: COMMON_PROTOCOL_PLAY.to_owned(),
            channels,
        }
    }

    /// Encodes the raw payload body (no channel string, no frame).
    pub fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_varint(self.version);
        w.write_string(&self.protocol);
        write_count(&mut w, self.channels.len());
        for channel in &self.channels {
            w.write_string(channel);
        }
        w.into_bytes()
    }

    /// Decodes a raw payload body produced by [`Self::encode`],
    /// rejecting truncation, negative counts, unknown protocol ids,
    /// empty or invalid channel identifiers, and trailing bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let version = r.read_varint()?;
        let protocol = r.read_string()?;
        if protocol != COMMON_PROTOCOL_CONFIGURATION && protocol != COMMON_PROTOCOL_PLAY {
            return Err(ProtoError::InvalidData);
        }
        let count = read_count(&mut r)?;
        let mut channels = Vec::new();
        for _ in 0..count {
            channels.push(read_namespaced(&mut r)?);
        }
        finish(&r)?;
        Ok(Self {
            version,
            protocol,
            channels,
        })
    }

    /// Wraps the payload as a custom payload on [`Self::CHANNEL`].
    pub fn to_custom_payload(&self) -> CustomPayloadPacket {
        CustomPayloadPacket::new(Self::CHANNEL, self.encode())
    }

    /// Channel this payload travels on.
    pub fn channel(&self) -> &'static str {
        Self::CHANNEL
    }
}

/// One component of a modded-network query: a channel identifier, the
/// version it was registered with, its optional packet flow, and
/// whether it is optional.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ModdedNetworkComponent {
    /// Channel identifier (`ns:path`).
    pub id: String,
    /// Registered version string.
    pub version: String,
    /// Packet flow, when the sender bound this component to one direction.
    pub flow: Option<PacketFlow>,
    /// Whether this component is optional.
    pub optional: bool,
}

impl ModdedNetworkComponent {
    /// Creates a component.
    pub fn new(
        id: impl Into<String>,
        version: impl Into<String>,
        flow: Option<PacketFlow>,
        optional: bool,
    ) -> Self {
        Self {
            id: id.into(),
            version: version.into(),
            flow,
            optional,
        }
    }

    /// Encodes the raw component (id string + version string +
    /// optional-flow bool/ordinal + optional bool).
    pub fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        self.write_to(&mut w);
        w.into_bytes()
    }

    /// Decodes a raw component produced by [`Self::encode`], rejecting
    /// truncation, invalid identifiers, invalid booleans/ordinals, and
    /// trailing bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let component = Self::read_from(&mut r)?;
        finish(&r)?;
        Ok(component)
    }

    fn read_from(r: &mut WireReader<'_>) -> Result<Self, ProtoError> {
        let id = read_namespaced(r)?;
        let version = r.read_string()?;
        let flow = if r.read_bool()? {
            Some(PacketFlow::from_ordinal(r.read_varint()?)?)
        } else {
            None
        };
        let optional = r.read_bool()?;
        Ok(Self {
            id,
            version,
            flow,
            optional,
        })
    }

    fn write_to(&self, w: &mut WireWriter) {
        w.write_string(&self.id);
        w.write_string(&self.version);
        match self.flow {
            Some(flow) => {
                w.write_bool(true);
                w.write_varint(flow.ordinal());
            }
            None => w.write_bool(false),
        }
        w.write_bool(self.optional);
    }
}

/// `neoforge:register` payload: `Map<ConnectionProtocol,
/// Set<ModdedNetworkComponent>>` offered by one side. The empty map
/// (`[0x00]`) is the server query that triggers a NeoForge client to
/// reply with its own registrations.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct ModdedNetworkQueryPayload {
    /// Protocol -> offered components, in wire order.
    pub by_protocol: Vec<(ConnectionProtocol, Vec<ModdedNetworkComponent>)>,
}

impl ModdedNetworkQueryPayload {
    /// Channel this payload travels on.
    pub const CHANNEL: &'static str = CHANNEL_NEOFORGE_REGISTER;

    /// The empty query map.
    pub fn empty() -> Self {
        Self {
            by_protocol: Vec::new(),
        }
    }

    /// Builds a query from configuration and play component lists.
    pub fn from_configuration_and_play(
        configuration_components: Vec<ModdedNetworkComponent>,
        play_components: Vec<ModdedNetworkComponent>,
    ) -> Self {
        Self {
            by_protocol: vec![
                (ConnectionProtocol::Configuration, configuration_components),
                (ConnectionProtocol::Play, play_components),
            ],
        }
    }

    /// The empty S2C query packet (`neoforge:register`, body `[0x00]`)
    /// that makes a real NeoForge client answer with its registrations.
    pub fn empty_query_packet() -> CustomPayloadPacket {
        Self::empty().to_custom_payload()
    }

    /// Alias for [`Self::empty_query_packet`].
    pub fn empty_s2c_packet() -> CustomPayloadPacket {
        Self::empty_query_packet()
    }

    /// Components offered for `protocol` (empty when absent).
    pub fn components_for(&self, protocol: ConnectionProtocol) -> &[ModdedNetworkComponent] {
        self.by_protocol
            .iter()
            .find(|(proto, _)| *proto == protocol)
            .map_or(&[], |(_, components)| components.as_slice())
    }

    /// Components offered for the configuration protocol.
    pub fn configuration_components(&self) -> &[ModdedNetworkComponent] {
        self.components_for(ConnectionProtocol::Configuration)
    }

    /// Components offered for the play protocol.
    pub fn play_components(&self) -> &[ModdedNetworkComponent] {
        self.components_for(ConnectionProtocol::Play)
    }

    /// Whether `id` is offered under `protocol`.
    pub fn offers(&self, protocol: ConnectionProtocol, id: &str) -> bool {
        self.components_for(protocol)
            .iter()
            .any(|component| component.id == id)
    }

    /// Every offered channel id, in wire order.
    pub fn offered_ids(&self) -> Vec<String> {
        self.by_protocol
            .iter()
            .flat_map(|(_, components)| components.iter().map(|c| c.id.clone()))
            .collect()
    }

    /// Encodes the raw payload body (no channel string, no frame).
    pub fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        write_count(&mut w, self.by_protocol.len());
        for (protocol, components) in &self.by_protocol {
            w.write_varint(protocol.ordinal());
            write_count(&mut w, components.len());
            for component in components {
                component.write_to(&mut w);
            }
        }
        w.into_bytes()
    }

    /// Decodes a raw payload body produced by [`Self::encode`],
    /// rejecting truncation, negative counts, unknown protocol
    /// ordinals, invalid identifiers, invalid booleans/flow ordinals,
    /// duplicate protocols, and trailing bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let map_count = read_count(&mut r)?;
        let mut by_protocol: Vec<(ConnectionProtocol, Vec<ModdedNetworkComponent>)> = Vec::new();
        for _ in 0..map_count {
            let protocol = read_protocol(&mut r)?;
            if by_protocol.iter().any(|(seen, _)| *seen == protocol) {
                return Err(ProtoError::InvalidData);
            }
            let count = read_count(&mut r)?;
            let mut components = Vec::new();
            for _ in 0..count {
                components.push(ModdedNetworkComponent::read_from(&mut r)?);
            }
            by_protocol.push((protocol, components));
        }
        finish(&r)?;
        Ok(Self { by_protocol })
    }

    /// Decodes a raw `neoforge:register` body like [`Self::decode`], but
    /// on failure returns a diagnostic naming the exact failing field
    /// (`map_count`, `protocol`, `component_count`, `id`, `version`,
    /// `flow_present`, `flow_ordinal`, `optional`, or `trailing`), the
    /// byte offset in the payload, and the offending value or a string
    /// snippet. Never changes accept/reject behaviour.
    pub fn decode_with_diagnostic(bytes: &[u8]) -> Result<Self, String> {
        let mut r = WireReader::new(bytes);
        let map_count_offset = r.position();
        let map_count =
            read_count_diag(&mut r, bytes, "map_count", "", map_count_offset)?;
        let mut by_protocol: Vec<(ConnectionProtocol, Vec<ModdedNetworkComponent>)> = Vec::new();
        for map_index in 0..map_count {
            let protocol_offset = r.position();
            let protocol_context = format!("#{map_index}");
            let raw_protocol =
                read_varint_diag(&mut r, bytes, "protocol", &protocol_context, protocol_offset)?;
            let protocol = match ConnectionProtocol::from_ordinal(raw_protocol) {
                Ok(protocol) => protocol,
                Err(_) => {
                    return Err(field_error(
                        "protocol",
                        &protocol_context,
                        protocol_offset,
                        format!(
                            "invalid ConnectionProtocol ordinal {raw_protocol} (expected 0..=4); raw={}",
                            raw_hex(bytes, protocol_offset, 8)
                        ),
                    ));
                }
            };
            if by_protocol.iter().any(|(seen, _)| *seen == protocol) {
                return Err(field_error(
                    "protocol",
                    &protocol_context,
                    protocol_offset,
                    format!(
                        "duplicate protocol {} (ordinal {raw_protocol})",
                        protocol.id()
                    ),
                ));
            }
            let count_offset = r.position();
            let count_context = format!("#{map_index},protocol={}", protocol.id());
            let count = read_count_diag(
                &mut r,
                bytes,
                "component_count",
                &count_context,
                count_offset,
            )?;
            let mut components = Vec::new();
            for component_index in 0..count {
                let context = format!(
                    "#{map_index}.#{component_index},protocol={}",
                    protocol.id()
                );
                components.push(read_component_diag(&mut r, bytes, &context)?);
            }
            by_protocol.push((protocol, components));
        }
        if !r.is_empty() {
            let offset = r.position();
            let remaining = r.remaining();
            return Err(field_error(
                "trailing",
                "",
                offset,
                format!(
                    "{remaining} trailing byte(s); first={}",
                    raw_hex(bytes, offset, remaining.min(16))
                ),
            ));
        }
        Ok(Self { by_protocol })
    }

    /// Wraps the payload as a custom payload on [`Self::CHANNEL`].
    pub fn to_custom_payload(&self) -> CustomPayloadPacket {
        CustomPayloadPacket::new(Self::CHANNEL, self.encode())
    }

    /// Channel this payload travels on.
    pub fn channel(&self) -> &'static str {
        Self::CHANNEL
    }
}

/// One negotiated network channel: the map key plus the channel's own
/// id and the chosen version (the id appears twice on the wire, as in
/// NeoForge's `NetworkChannel` codec).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NetworkChannel {
    /// Channel identifier (`ns:path`), repeated as the map value id.
    pub id: String,
    /// Negotiated (chosen) version string.
    pub chosen_version: String,
}

impl NetworkChannel {
    /// Creates a channel with `id` negotiated at `chosen_version`.
    pub fn new(id: impl Into<String>, chosen_version: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            chosen_version: chosen_version.into(),
        }
    }
}

/// One entry of a [`ModdedNetworkPayload`] inner map.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NetworkChannelEntry {
    /// Map key (`ns:path`).
    pub channel: String,
    /// Negotiated channel value.
    pub network_channel: NetworkChannel,
}

impl NetworkChannelEntry {
    /// Creates an entry whose key and channel id are `channel`.
    pub fn new(channel: impl Into<String>, chosen_version: impl Into<String>) -> Self {
        let channel = channel.into();
        Self {
            network_channel: NetworkChannel::new(channel.clone(), chosen_version),
            channel,
        }
    }
}

/// `neoforge:network` payload: `Map<ConnectionProtocol,
/// Map<ResourceLocation, NetworkChannel>>` negotiated setup. A client
/// must receive this before any modded `neoforge:*` payload.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct ModdedNetworkPayload {
    /// Protocol -> negotiated channel entries, in wire order.
    pub by_protocol: Vec<(ConnectionProtocol, Vec<NetworkChannelEntry>)>,
}

/// Legacy name for [`ModdedNetworkPayload`] (its channel is
/// `neoforge:network`, not `neoforge:modded_network_setup`).
pub type ModdedNetworkSetupPayload = ModdedNetworkPayload;

impl ModdedNetworkPayload {
    /// Channel this payload travels on.
    pub const CHANNEL: &'static str = CHANNEL_NEOFORGE_NETWORK;

    /// Builds a setup from configuration and play `(channel, version)`
    /// pairs.
    pub fn from_configuration_and_play(
        configuration_channels: &[(String, String)],
        play_channels: &[(String, String)],
    ) -> Self {
        let entries = |pairs: &[(String, String)]| {
            pairs
                .iter()
                .map(|(channel, version)| {
                    NetworkChannelEntry::new(channel.clone(), version.clone())
                })
                .collect::<Vec<_>>()
        };
        Self {
            by_protocol: vec![
                (
                    ConnectionProtocol::Configuration,
                    entries(configuration_channels),
                ),
                (ConnectionProtocol::Play, entries(play_channels)),
            ],
        }
    }

    /// Negotiates a setup from a client's
    /// [`ModdedNetworkQueryPayload`]: every offered component is
    /// accepted at its offered version (all optional and common
    /// NeoForge channels included), echoed per protocol. Channels the
    /// client did not offer are never added.
    pub fn from_query(query: &ModdedNetworkQueryPayload) -> Self {
        Self {
            by_protocol: query
                .by_protocol
                .iter()
                .map(|(protocol, components)| {
                    (
                        *protocol,
                        components
                            .iter()
                            .map(|component| {
                                NetworkChannelEntry::new(
                                    component.id.clone(),
                                    component.version.clone(),
                                )
                            })
                            .collect(),
                    )
                })
                .collect(),
        }
    }

    /// Alias for [`Self::from_query`].
    pub fn negotiate(query: &ModdedNetworkQueryPayload) -> Self {
        Self::from_query(query)
    }

    /// Channel entries negotiated for `protocol` (empty when absent).
    pub fn entries_for(&self, protocol: ConnectionProtocol) -> &[NetworkChannelEntry] {
        self.by_protocol
            .iter()
            .find(|(proto, _)| *proto == protocol)
            .map_or(&[], |(_, entries)| entries.as_slice())
    }

    /// Negotiated channel ids for `protocol`, in wire order.
    pub fn channel_ids(&self, protocol: ConnectionProtocol) -> Vec<String> {
        self.entries_for(protocol)
            .iter()
            .map(|entry| entry.channel.clone())
            .collect()
    }

    /// Whether `id` was negotiated under `protocol`.
    pub fn offers(&self, protocol: ConnectionProtocol, id: &str) -> bool {
        self.entries_for(protocol)
            .iter()
            .any(|entry| entry.channel == id)
    }

    /// Encodes the raw payload body (no channel string, no frame).
    pub fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        write_count(&mut w, self.by_protocol.len());
        for (protocol, entries) in &self.by_protocol {
            w.write_varint(protocol.ordinal());
            write_count(&mut w, entries.len());
            for entry in entries {
                w.write_string(&entry.channel);
                w.write_string(&entry.network_channel.id);
                w.write_string(&entry.network_channel.chosen_version);
            }
        }
        w.into_bytes()
    }

    /// Decodes a raw payload body produced by [`Self::encode`],
    /// rejecting truncation, negative counts, unknown protocol
    /// ordinals, invalid identifiers, duplicate protocols, and
    /// trailing bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let outer_count = read_count(&mut r)?;
        let mut by_protocol: Vec<(ConnectionProtocol, Vec<NetworkChannelEntry>)> = Vec::new();
        for _ in 0..outer_count {
            let protocol = read_protocol(&mut r)?;
            if by_protocol.iter().any(|(seen, _)| *seen == protocol) {
                return Err(ProtoError::InvalidData);
            }
            let inner_count = read_count(&mut r)?;
            let mut entries = Vec::new();
            for _ in 0..inner_count {
                let channel = read_namespaced(&mut r)?;
                let id = read_namespaced(&mut r)?;
                let chosen_version = r.read_string()?;
                entries.push(NetworkChannelEntry {
                    channel,
                    network_channel: NetworkChannel { id, chosen_version },
                });
            }
            by_protocol.push((protocol, entries));
        }
        finish(&r)?;
        Ok(Self { by_protocol })
    }

    /// Wraps the payload as a custom payload on [`Self::CHANNEL`].
    pub fn to_custom_payload(&self) -> CustomPayloadPacket {
        CustomPayloadPacket::new(Self::CHANNEL, self.encode())
    }

    /// Channel this payload travels on.
    pub fn channel(&self) -> &'static str {
        Self::CHANNEL
    }
}

/// One known-data-map key: a registry identifier, a data-map
/// identifier within it, and the mandatory flag.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KnownDataMapKey {
    /// Registry identifier (`ns:path`).
    pub registry: String,
    /// Data-map identifier (`ns:path`).
    pub id: String,
    /// Whether the receiver must support this map.
    pub mandatory: bool,
}

impl KnownDataMapKey {
    /// Encodes the raw item (id string + mandatory flag); the
    /// registry is carried by the enclosing map entry.
    pub fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_string(&self.id);
        w.write_bool(self.mandatory);
        w.into_bytes()
    }

    /// Decodes a raw item produced by [`Self::encode`] with an empty
    /// registry (the registry only exists on the enclosing map entry).
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let id = read_namespaced(&mut r)?;
        let mandatory = r.read_bool()?;
        finish(&r)?;
        Ok(Self {
            registry: String::new(),
            id,
            mandatory,
        })
    }
}

/// `neoforge:known_registry_data_maps` advertisement:
/// `Map<ResourceKey<Registry>, List<KnownDataMap>>` of the data maps
/// the sender already knows. The empty map (`[0x00]`) means no custom
/// data maps.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct KnownRegistryDataMapsPayload {
    /// Known data-map keys, grouped by registry on the wire.
    pub data_maps: Vec<KnownDataMapKey>,
}

impl KnownRegistryDataMapsPayload {
    /// Channel this payload travels on (S2C).
    pub const CHANNEL: &'static str = CHANNEL_NEOFORGE_KNOWN_DATA_MAPS;
    /// Reply channel (C2S) carrying the same body shape.
    pub const REPLY_CHANNEL: &'static str = CHANNEL_NEOFORGE_KNOWN_DATA_MAPS_REPLY;

    /// Whether no data maps are known (empty map, `[0x00]`).
    pub fn is_empty(&self) -> bool {
        self.data_maps.is_empty()
    }

    /// Encodes the raw payload body (no channel string, no frame),
    /// grouping consecutive keys by registry in first-seen order.
    pub fn encode(&self) -> Vec<u8> {
        // Group by registry, preserving first-seen registry order and
        // item order within each registry.
        let mut registries: Vec<String> = Vec::new();
        let mut grouped: Vec<Vec<&KnownDataMapKey>> = Vec::new();
        for key in &self.data_maps {
            match registries.iter().position(|seen| seen == &key.registry) {
                Some(index) => grouped[index].push(key),
                None => {
                    registries.push(key.registry.clone());
                    grouped.push(vec![key]);
                }
            }
        }
        let mut w = WireWriter::new();
        write_count(&mut w, registries.len());
        for (registry, items) in registries.iter().zip(grouped.iter()) {
            w.write_string(registry);
            write_count(&mut w, items.len());
            for item in items {
                w.write_string(&item.id);
                w.write_bool(item.mandatory);
            }
        }
        w.into_bytes()
    }

    /// Decodes a raw payload body produced by [`Self::encode`],
    /// rejecting truncation, negative counts, invalid identifiers,
    /// duplicate registries, and trailing bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let registry_count = read_count(&mut r)?;
        let mut data_maps = Vec::new();
        let mut seen_registries: Vec<String> = Vec::new();
        for _ in 0..registry_count {
            let registry = read_namespaced(&mut r)?;
            if seen_registries.contains(&registry) {
                return Err(ProtoError::InvalidData);
            }
            seen_registries.push(registry.clone());
            let count = read_count(&mut r)?;
            for _ in 0..count {
                let id = read_namespaced(&mut r)?;
                let mandatory = r.read_bool()?;
                data_maps.push(KnownDataMapKey {
                    registry: registry.clone(),
                    id,
                    mandatory,
                });
            }
        }
        finish(&r)?;
        Ok(Self { data_maps })
    }

    /// Wraps the payload as a custom payload on [`Self::CHANNEL`].
    pub fn to_custom_payload(&self) -> CustomPayloadPacket {
        CustomPayloadPacket::new(Self::CHANNEL, self.encode())
    }

    /// Wraps the payload as a custom payload on the reply channel.
    pub fn to_custom_payload_reply(&self) -> CustomPayloadPacket {
        KnownRegistryDataMapsReplyPayload::mirror(self).to_custom_payload()
    }

    /// Channel this payload travels on.
    pub fn channel(&self) -> &'static str {
        Self::CHANNEL
    }
}

/// Reply groups contain only resource locations. Mandatory flags are server-only.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct KnownRegistryDataMapsReplyPayload {
    /// Registry and its accepted data maps in wire order.
    pub data_maps: Vec<(String, Vec<String>)>,
}

impl KnownRegistryDataMapsReplyPayload {
    /// Channel this payload travels on (C2S).
    pub const CHANNEL: &'static str = CHANNEL_NEOFORGE_KNOWN_DATA_MAPS_REPLY;

    /// Encodes the raw payload body (no channel string, no frame).
    pub fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        write_count(&mut w, self.data_maps.len());
        for (registry, names) in &self.data_maps {
            w.write_string(registry);
            write_count(&mut w, names.len());
            for name in names {
                w.write_string(name);
            }
        }
        w.into_bytes()
    }

    /// Decode registry keys and accepted map ids, preserving empty collections.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let mut seen = BTreeSet::new();
        let mut data_maps = Vec::new();
        for _ in 0..read_count(&mut r)? {
            let registry = read_namespaced(&mut r)?;
            if !seen.insert(registry.clone()) { return Err(ProtoError::InvalidData); }
            let mut names = Vec::new();
            for _ in 0..read_count(&mut r)? { names.push(read_namespaced(&mut r)?); }
            data_maps.push((registry, names));
        }
        finish(&r)?;
        Ok(Self { data_maps })
    }

    /// Wraps the payload as a custom payload on [`Self::CHANNEL`].
    pub fn to_custom_payload(&self) -> CustomPayloadPacket {
        CustomPayloadPacket::new(Self::CHANNEL, self.encode())
    }

    /// Builds a reply mirroring a received known-data-maps payload.
    pub fn mirror(payload: &KnownRegistryDataMapsPayload) -> Self {
        let mut reply = Self::default();
        for key in &payload.data_maps {
            if let Some((_, names)) = reply.data_maps.iter_mut().find(|(r, _)| *r == key.registry) {
                names.push(key.id.clone());
            } else {
                reply.data_maps.push((key.registry.clone(), vec![key.id.clone()]));
            }
        }
        reply
    }

    /// Channel this payload travels on.
    pub fn channel(&self) -> &'static str {
        Self::CHANNEL
    }
}

impl From<&KnownRegistryDataMapsPayload> for KnownRegistryDataMapsReplyPayload {
    fn from(payload: &KnownRegistryDataMapsPayload) -> Self {
        Self::mirror(payload)
    }
}

impl From<KnownRegistryDataMapsPayload> for KnownRegistryDataMapsReplyPayload {
    fn from(payload: KnownRegistryDataMapsPayload) -> Self {
        Self::mirror(&payload)
    }
}

/// `neoforge:config_file` payload: a synced config file name and its
/// full contents.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct ConfigFilePayload {
    /// Config file name.
    pub file_name: String,
    /// Full config file contents.
    pub contents: Vec<u8>,
}

impl ConfigFilePayload {
    /// Channel this payload travels on.
    pub const CHANNEL: &'static str = CHANNEL_NEOFORGE_CONFIG_FILE;

    /// Encodes the raw payload body (no channel string, no frame).
    pub fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_string(&self.file_name);
        w.write_byte_slice(&self.contents);
        w.into_bytes()
    }

    /// Decodes a raw payload body produced by [`Self::encode`],
    /// rejecting truncation, negative lengths, and trailing bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let file_name = r.read_string()?;
        let contents = r.read_byte_slice()?;
        finish(&r)?;
        Ok(Self {
            file_name,
            contents,
        })
    }

    /// Wraps the payload as a custom payload on [`Self::CHANNEL`].
    pub fn to_custom_payload(&self) -> CustomPayloadPacket {
        CustomPayloadPacket::new(Self::CHANNEL, self.encode())
    }

    /// Channel this payload travels on.
    pub fn channel(&self) -> &'static str {
        Self::CHANNEL
    }
}

/// `neoforge:frozen_registry` payload: one registry's frozen contents
/// (numeric id -> resource-location entries plus alias remappings).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct FrozenRegistryPayload {
    /// Registry identifier (`ns:path`).
    pub registry_name: String,
    /// `(numeric_id, resource_location)` entries, in wire order.
    pub ids: Vec<(i32, String)>,
    /// `(from, to)` alias remappings, in wire order.
    pub aliases: Vec<(String, String)>,
}

impl FrozenRegistryPayload {
    /// Channel this payload travels on.
    pub const CHANNEL: &'static str = CHANNEL_NEOFORGE_FROZEN_REGISTRY;

    fn validate(&self) -> Result<(), ProtoError> {
        if !is_namespaced(&self.registry_name) {
            return Err(ProtoError::InvalidData);
        }
        let mut seen_ids = BTreeSet::new();
        for (id, name) in &self.ids {
            if *id < 0 || !is_namespaced(name) || !seen_ids.insert(*id) {
                return Err(ProtoError::InvalidData);
            }
        }
        let mut seen_aliases = BTreeSet::new();
        for (from, to) in &self.aliases {
            if !is_namespaced(from) || !is_namespaced(to) || !seen_aliases.insert(from.as_str()) {
                return Err(ProtoError::InvalidData);
            }
        }
        Ok(())
    }

    /// Validates and encodes the raw payload body (no channel string, no
    /// frame), rejecting invalid identifiers, negative or duplicate
    /// numeric ids, and duplicate alias keys.
    pub fn try_encode(&self) -> Result<Vec<u8>, ProtoError> {
        self.validate()?;
        let mut w = WireWriter::new();
        w.write_string(&self.registry_name);
        write_count(&mut w, self.ids.len());
        for (id, name) in &self.ids {
            w.write_varint(*id);
            w.write_string(name);
        }
        write_count(&mut w, self.aliases.len());
        for (from, to) in &self.aliases {
            w.write_string(from);
            w.write_string(to);
        }
        Ok(w.into_bytes())
    }

    /// Encodes the raw payload body (no channel string, no frame). An
    /// invalid payload fails closed to an empty body, which [`Self::decode`]
    /// rejects.
    pub fn encode(&self) -> Vec<u8> {
        self.try_encode().unwrap_or_default()
    }

    /// Decodes a raw payload body produced by [`Self::encode`],
    /// rejecting truncation, negative counts, negative or duplicate
    /// numeric ids, invalid identifiers, duplicate alias keys, and
    /// trailing bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let registry_name = read_namespaced(&mut r)?;
        let id_count = read_count(&mut r)?;
        let mut ids = Vec::new();
        let mut seen_ids = BTreeSet::new();
        for _ in 0..id_count {
            let id = r.read_varint()?;
            if id < 0 || !seen_ids.insert(id) {
                return Err(ProtoError::InvalidData);
            }
            let name = read_namespaced(&mut r)?;
            ids.push((id, name));
        }
        let alias_count = read_count(&mut r)?;
        let mut aliases = Vec::new();
        let mut seen_aliases = BTreeSet::new();
        for _ in 0..alias_count {
            let from = read_namespaced(&mut r)?;
            if !seen_aliases.insert(from.clone()) {
                return Err(ProtoError::InvalidData);
            }
            let to = read_namespaced(&mut r)?;
            aliases.push((from, to));
        }
        finish(&r)?;
        Ok(Self {
            registry_name,
            ids,
            aliases,
        })
    }

    /// Wraps the payload as a custom payload on [`Self::CHANNEL`].
    pub fn to_custom_payload(&self) -> CustomPayloadPacket {
        CustomPayloadPacket::new(Self::CHANNEL, self.encode())
    }

    /// Channel this payload travels on.
    pub fn channel(&self) -> &'static str {
        Self::CHANNEL
    }
}

/// `neoforge:frozen_registry_sync_start` payload: the registries whose
/// frozen contents are about to be synced.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct FrozenRegistrySyncStartPayload {
    /// Registry identifiers (`ns:path` strings) to access.
    pub to_access: Vec<String>,
}

impl FrozenRegistrySyncStartPayload {
    /// Channel this payload travels on.
    pub const CHANNEL: &'static str = CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_START;

    /// Encodes the raw payload body (no channel string, no frame).
    pub fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        write_count(&mut w, self.to_access.len());
        for registry in &self.to_access {
            w.write_string(registry);
        }
        w.into_bytes()
    }

    /// Decodes a raw payload body produced by [`Self::encode`],
    /// rejecting truncation, negative counts, invalid identifiers, and
    /// trailing bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let count = read_count(&mut r)?;
        let mut to_access = Vec::new();
        for _ in 0..count {
            to_access.push(read_namespaced(&mut r)?);
        }
        finish(&r)?;
        Ok(Self { to_access })
    }

    /// Wraps the payload as a custom payload on [`Self::CHANNEL`].
    pub fn to_custom_payload(&self) -> CustomPayloadPacket {
        CustomPayloadPacket::new(Self::CHANNEL, self.encode())
    }

    /// Channel this payload travels on.
    pub fn channel(&self) -> &'static str {
        Self::CHANNEL
    }
}

/// `neoforge:frozen_registry_sync_completed` payload: an empty
/// (0-byte) completion marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct FrozenRegistrySyncCompletedPayload;

impl FrozenRegistrySyncCompletedPayload {
    /// Channel this payload travels on.
    pub const CHANNEL: &'static str = CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_COMPLETED;

    /// Encodes the raw payload body: always empty.
    pub fn encode(&self) -> Vec<u8> {
        Vec::new()
    }

    /// Decodes a raw payload body produced by [`Self::encode`],
    /// rejecting any non-empty input (trailing bytes).
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        if bytes.is_empty() {
            Ok(Self)
        } else {
            Err(ProtoError::TrailingBytes)
        }
    }

    /// Wraps the payload as a custom payload on [`Self::CHANNEL`].
    pub fn to_custom_payload(&self) -> CustomPayloadPacket {
        CustomPayloadPacket::new(Self::CHANNEL, self.encode())
    }

    /// Channel this payload travels on.
    pub fn channel(&self) -> &'static str {
        Self::CHANNEL
    }
}

/// Whether `namespace` is a core namespace whose server config is never
/// derived from custom mod channels.
fn is_core_namespace(namespace: &str) -> bool {
    matches!(namespace, "minecraft" | "neoforge" | "c")
}

/// Unique non-core namespaces offered across every protocol in `query`,
/// sorted deterministically.
fn offered_non_core_namespaces(query: &ModdedNetworkQueryPayload) -> BTreeSet<String> {
    let mut namespaces = BTreeSet::new();
    for (_, components) in &query.by_protocol {
        for component in components {
            if let Some((namespace, _)) = component.id.split_once(':') {
                let namespace = namespace.trim();
                if !namespace.is_empty() && !is_core_namespace(namespace) {
                    namespaces.insert(namespace.to_owned());
                }
            }
        }
    }
    namespaces
}

/// Builds the ordered S2C Configuration custom-payload burst that
/// answers a client's [`ModdedNetworkQueryPayload`]:
/// `neoforge:network` first (a client disconnects if any modded
/// payload arrives before negotiation), then `c:version` and
/// `c:register` for the configuration protocol. When the client
/// offered `neoforge:frozen_registry_sync_start` in its configuration
/// components, a frozen-registry sync start + completed pair follows
/// (empty by default, retaining the client's local registry ids).
/// `neoforge:known_registry_data_maps` is omitted unless the server
/// actually advertises populated data maps (sending an empty payload
/// causes clients with mandatory mod data maps to disconnect). When
/// the client offered `neoforge:config_file`, `neoforge-server.toml`
/// plus one `<ns>-server.toml` for every unique non-core namespace
/// offered in any protocol follows, each with minimal newline
/// contents so NeoForge loads the mod's `ModConfigSpec` defaults
/// cleanly.
pub fn neoforge_1_21_1_negotiated_burst(
    query: &ModdedNetworkQueryPayload,
) -> Vec<CustomPayloadPacket> {
    neoforge_1_21_1_negotiated_burst_with_configs(query, &[], &[])
}

/// Like [`neoforge_1_21_1_negotiated_burst`], but merges explicit
/// `extra_configs` (for example real `<world>/serverconfig` and
/// `<pack>/defaultconfigs` files read from disk, keyed by file name,
/// overriding the minimal defaults) and, when `frozen_registries` is
/// non-empty and the client offered both
/// `neoforge:frozen_registry_sync_start` and
/// `neoforge:frozen_registry`, sends a populated sync start, each
/// frozen registry payload, then the completed marker.
pub fn neoforge_1_21_1_negotiated_burst_with_configs(
    query: &ModdedNetworkQueryPayload,
    extra_configs: &[ConfigFilePayload],
    frozen_registries: &[FrozenRegistryPayload],
) -> Vec<CustomPayloadPacket> {
    neoforge_1_21_1_negotiated_burst_full(query, extra_configs, frozen_registries, None)
}

/// Full NeoForge 1.21.1 negotiated Configuration burst supporting
/// explicit config files, populated frozen registries, and optional
/// non-empty [`KnownRegistryDataMapsPayload`] advertisement.
pub fn neoforge_1_21_1_negotiated_burst_full(
    query: &ModdedNetworkQueryPayload,
    extra_configs: &[ConfigFilePayload],
    frozen_registries: &[FrozenRegistryPayload],
    known_data_maps: Option<&KnownRegistryDataMapsPayload>,
) -> Vec<CustomPayloadPacket> {
    let setup = ModdedNetworkPayload::from_query(query);
    let mut burst = vec![
        setup.to_custom_payload(),
        CommonVersionPayload::default().to_custom_payload(),
        CommonRegisterPayload::configuration(setup.channel_ids(ConnectionProtocol::Configuration))
            .to_custom_payload(),
    ];
    let offers_frozen_start = query.offers(
        ConnectionProtocol::Configuration,
        CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_START,
    );
    let offers_frozen_registry = query.offers(
        ConnectionProtocol::Configuration,
        CHANNEL_NEOFORGE_FROZEN_REGISTRY,
    );
    if offers_frozen_start {
        if !frozen_registries.is_empty() && offers_frozen_registry {
            let mut to_access = Vec::new();
            for registry in frozen_registries {
                if !to_access.contains(&registry.registry_name) {
                    to_access.push(registry.registry_name.clone());
                }
            }
            burst.push(
                FrozenRegistrySyncStartPayload { to_access }.to_custom_payload(),
            );
            for registry in frozen_registries {
                burst.push(registry.to_custom_payload());
            }
            burst.push(FrozenRegistrySyncCompletedPayload.to_custom_payload());
        } else {
            burst.push(FrozenRegistrySyncStartPayload::default().to_custom_payload());
            burst.push(FrozenRegistrySyncCompletedPayload.to_custom_payload());
        }
    }
    if let Some(data_maps) = known_data_maps
        && !data_maps.data_maps.is_empty()
        && query.offers(
            ConnectionProtocol::Configuration,
            CHANNEL_NEOFORGE_KNOWN_DATA_MAPS,
        )
    {
        burst.push(data_maps.to_custom_payload());
    }
    if query.offers(
        ConnectionProtocol::Configuration,
        CHANNEL_NEOFORGE_CONFIG_FILE,
    ) {
        let mut configs: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        configs.insert("neoforge-server.toml".to_owned(), b"\n".to_vec());
        for namespace in offered_non_core_namespaces(query) {
            configs
                .entry(format!("{namespace}-server.toml"))
                .or_insert_with(|| b"\n".to_vec());
        }
        for extra in extra_configs {
            if !extra.file_name.is_empty() {
                configs.insert(extra.file_name.clone(), extra.contents.clone());
            }
        }
        if let Some(contents) = configs.remove("neoforge-server.toml") {
            burst.push(
                ConfigFilePayload {
                    file_name: "neoforge-server.toml".to_owned(),
                    contents,
                }
                .to_custom_payload(),
            );
        }
        for (file_name, contents) in configs {
            burst.push(
                ConfigFilePayload {
                    file_name,
                    contents,
                }
                .to_custom_payload(),
            );
        }
    }
    burst
}

/// Builds the clean ordered S2C Configuration custom-payload sequence
/// for the NeoForge 1.21.1 handshake from explicit configuration/play
/// channel pairs: `neoforge:network`, `c:version`, `c:register`
/// (configuration), `neoforge:known_registry_data_maps`,
/// `neoforge:frozen_registry_sync_start`, then
/// `neoforge:frozen_registry_sync_completed`. The known-data-maps and
/// frozen-registry-sync start payloads are empty in this burst.
pub fn neoforge_1_21_1_config_handshake_burst(
    config_channels: &[(String, String)],
    play_channels: &[(String, String)],
) -> Vec<CustomPayloadPacket> {
    let setup = ModdedNetworkPayload::from_configuration_and_play(config_channels, play_channels);
    vec![
        setup.to_custom_payload(),
        CommonVersionPayload::default().to_custom_payload(),
        CommonRegisterPayload::configuration(setup.channel_ids(ConnectionProtocol::Configuration))
            .to_custom_payload(),
        KnownRegistryDataMapsPayload::default().to_custom_payload(),
        FrozenRegistrySyncStartPayload::default().to_custom_payload(),
        FrozenRegistrySyncCompletedPayload.to_custom_payload(),
    ]
}

/// Client offer rejected by a server with a known loader channel contract.
#[derive(Debug, Clone)]
pub enum SetupFailure {
    /// No handler for a required client declaration.
    Missing,
    /// The client's declared version differs from the server version.
    Version(String, String),
    /// Expected and offered direction, in stock translation argument order.
    Flow(Option<PacketFlow>, Option<PacketFlow>),
}

/// Stock encodes each reason as an anonymous network-NBT component. A list
/// containing both a mod name and a component wraps the string in a compound
/// with an empty key, as required by the homogeneous NBT list codec.
pub fn setup_failure_packet(failures: &BTreeMap<String, SetupFailure>) -> Option<CustomPayloadPacket> {
    fn string(w: &mut WireWriter, value: &str) -> Option<()> {
        let bytes = crate::wire_1_20_1::modified_utf8_bytes(value);
        w.write_u16(bytes.len().try_into().ok()?);
        w.write_raw(&bytes);
        Some(())
    }
    fn translate(w: &mut WireWriter, key: &str) -> Option<()> {
        w.write_u8(8);
        string(w, "translate")?;
        string(w, &format!("neoforge.network.negotiation.failure.{key}"))?;
        w.write_u8(0);
        Some(())
    }
    fn direction(flow: Option<PacketFlow>) -> &'static str {
        match flow {
            Some(PacketFlow::Clientbound) => "CLIENTBOUND",
            Some(PacketFlow::Serverbound) => "SERVERBOUND",
            None => "BIDIRECTIONAL",
        }
    }
    let mut w = WireWriter::new();
    w.write_varint(failures.len().try_into().ok()?);
    for (id, reason) in failures {
        w.write_string(id);
        w.write_u8(10);
        let (key, first, second) = match reason {
            SetupFailure::Missing => {
                translate(&mut w,"missing.client.server")?;
                continue;
            }
            SetupFailure::Version(client,server) => ("version.mismatch",client.as_str(),server.as_str()),
            SetupFailure::Flow(server,client) => ("flow.client.mismatch",direction(*server),direction(*client)),
        };
        w.write_u8(9);
        string(&mut w,"with")?;
        w.write_u8(10);
        w.write_i32(2);
        w.write_u8(8);
        string(&mut w,"")?;
        string(&mut w,"NeoForge")?;
        w.write_u8(0);
        w.write_u8(9);
        string(&mut w,"with")?;
        w.write_u8(8);
        w.write_i32(2);
        string(&mut w,first)?;
        string(&mut w,second)?;
        translate(&mut w,key)?;
        translate(&mut w,"mod")?;
    }
    Some(CustomPayloadPacket {channel:"neoforge:modded_network_setup_failed".into(),data:w.into_bytes()})
}
