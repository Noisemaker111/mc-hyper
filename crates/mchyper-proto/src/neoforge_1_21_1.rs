//! Real NeoForge 1.21.1 Configuration-phase custom-payload handshake
//! codecs: the `c:version` / `c:register` common-networking payloads and
//! the `neoforge:*` modded-network negotiation, known-data-map, config
//! file, and frozen-registry-sync payloads.
//!
//! Each payload is the raw body carried inside a
//! [`CustomPayloadPacket`] on its channel. [`Self::encode`] /
//! [`Self::decode`] (inherent methods on each payload type) produce and
//! strictly parse that body, and `to_custom_payload` wraps it with its
//! channel string. All decoding fails closed: truncation, negative
//! counts, invalid identifiers, invalid booleans, and trailing bytes
//! are errors.
//!
//! Wire layouts (counts and versions are VarInts, strings are
//! VarInt-length-prefixed UTF-8, booleans are single 0/1 bytes):
//! - `c:version`: VarInt count + VarInt versions.
//! - `c:register`: VarInt version + VarInt count + channel strings.
//! - `neoforge:modded_network_query`: VarInt count + components
//!   (configuration), VarInt count + components (play); a component is
//!   id string + version string + optional bool.
//! - `neoforge:modded_network_setup`: VarInt protocol version, VarInt
//!   count + `(channel, version)` string pairs (configuration), VarInt
//!   count + pairs (play).
//! - `neoforge:known_registry_data_maps` (and its reply): VarInt count
//!   + `(registry, id)` string pairs.
//! - `neoforge:config_file`: file-name string + VarInt-length byte array.
//! - `neoforge:frozen_registry_sync_start`: VarInt count + registry
//!   identifier strings.
//! - `neoforge:frozen_registry_sync_completed`: empty (0-byte) marker.

use crate::ProtoError;
use crate::codec::{WireReader, WireWriter};
use crate::plugin_channel::CustomPayloadPacket;

/// Common-networking version negotiation channel.
pub const CHANNEL_COMMON_REGISTER: &str = "c:register";
/// Common-networking version channel.
pub const CHANNEL_COMMON_VERSION: &str = "c:version";
/// NeoForge modded-network query channel (C2S/S2C).
pub const CHANNEL_NEOFORGE_MODDED_NETWORK_QUERY: &str = "neoforge:modded_network_query";
/// NeoForge modded-network setup channel (S2C).
pub const CHANNEL_NEOFORGE_MODDED_NETWORK_SETUP: &str = "neoforge:modded_network_setup";
/// NeoForge known registry data maps channel (S2C).
pub const CHANNEL_NEOFORGE_KNOWN_DATA_MAPS: &str = "neoforge:known_registry_data_maps";
/// NeoForge known registry data maps reply channel (C2S).
pub const CHANNEL_NEOFORGE_KNOWN_DATA_MAPS_REPLY: &str =
    "neoforge:known_registry_data_maps_reply";
/// NeoForge config file channel (S2C).
pub const CHANNEL_NEOFORGE_CONFIG_FILE: &str = "neoforge:config_file";
/// NeoForge frozen registry sync start channel (S2C).
pub const CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_START: &str =
    "neoforge:frozen_registry_sync_start";
/// NeoForge frozen registry sync completed channel (S2C/C2S).
pub const CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_COMPLETED: &str =
    "neoforge:frozen_registry_sync_completed";
/// NeoForge sync tiers channel (S2C).
pub const CHANNEL_NEOFORGE_SYNC_TIERS: &str = "neoforge:sync_tiers";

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

/// `c:register` payload: a common-networking version plus the channel
/// identifiers being registered.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CommonRegisterPayload {
    /// Common-networking version being registered.
    pub version: i32,
    /// Channel identifiers (`ns:path` strings).
    pub channels: Vec<String>,
}

impl CommonRegisterPayload {
    /// Channel this payload travels on.
    pub const CHANNEL: &'static str = CHANNEL_COMMON_REGISTER;

    /// Encodes the raw payload body (no channel string, no frame).
    pub fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_varint(self.version);
        write_count(&mut w, self.channels.len());
        for channel in &self.channels {
            w.write_string(channel);
        }
        w.into_bytes()
    }

    /// Decodes a raw payload body produced by [`Self::encode`],
    /// rejecting truncation, negative counts, empty or invalid channel
    /// identifiers, and trailing bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let version = r.read_varint()?;
        let count = read_count(&mut r)?;
        let mut channels = Vec::new();
        for _ in 0..count {
            channels.push(read_namespaced(&mut r)?);
        }
        finish(&r)?;
        Ok(Self { version, channels })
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
/// version it was registered with, and whether it is optional.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ModdedNetworkComponent {
    /// Channel identifier (`ns:path`).
    pub id: String,
    /// Registered version string.
    pub version: String,
    /// Whether this component is optional.
    pub optional: bool,
}

impl ModdedNetworkComponent {
    /// Encodes the raw component (id string + version string + bool).
    pub fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_string(&self.id);
        w.write_string(&self.version);
        w.write_bool(self.optional);
        w.into_bytes()
    }

    /// Decodes a raw component produced by [`Self::encode`], rejecting
    /// truncation, invalid identifiers, invalid booleans, and trailing
    /// bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let component = Self::read_from(&mut r)?;
        finish(&r)?;
        Ok(component)
    }

    fn read_from(r: &mut WireReader<'_>) -> Result<Self, ProtoError> {
        let id = read_namespaced(r)?;
        let version = r.read_string()?;
        let optional = r.read_bool()?;
        Ok(Self {
            id,
            version,
            optional,
        })
    }

    fn write_to(&self, w: &mut WireWriter) {
        w.write_string(&self.id);
        w.write_string(&self.version);
        w.write_bool(self.optional);
    }
}

/// `neoforge:modded_network_query` payload: the sender's configuration
/// and play network components.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct ModdedNetworkQueryPayload {
    /// Components offered for the configuration protocol.
    pub configuration_components: Vec<ModdedNetworkComponent>,
    /// Components offered for the play protocol.
    pub play_components: Vec<ModdedNetworkComponent>,
}

impl ModdedNetworkQueryPayload {
    /// Channel this payload travels on.
    pub const CHANNEL: &'static str = CHANNEL_NEOFORGE_MODDED_NETWORK_QUERY;

    /// Encodes the raw payload body (no channel string, no frame).
    pub fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        write_count(&mut w, self.configuration_components.len());
        for component in &self.configuration_components {
            component.write_to(&mut w);
        }
        write_count(&mut w, self.play_components.len());
        for component in &self.play_components {
            component.write_to(&mut w);
        }
        w.into_bytes()
    }

    /// Decodes a raw payload body produced by [`Self::encode`],
    /// rejecting truncation, negative counts, invalid identifiers,
    /// invalid booleans, and trailing bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let configuration_count = read_count(&mut r)?;
        let mut configuration_components = Vec::new();
        for _ in 0..configuration_count {
            configuration_components.push(ModdedNetworkComponent::read_from(&mut r)?);
        }
        let play_count = read_count(&mut r)?;
        let mut play_components = Vec::new();
        for _ in 0..play_count {
            play_components.push(ModdedNetworkComponent::read_from(&mut r)?);
        }
        finish(&r)?;
        Ok(Self {
            configuration_components,
            play_components,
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

/// `neoforge:modded_network_setup` payload: the negotiated protocol
/// version and the `(channel, version)` pairs negotiated for the
/// configuration and play protocols.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct ModdedNetworkSetupPayload {
    /// Negotiated protocol version.
    pub protocol_version: i32,
    /// `(channel, version)` pairs negotiated for configuration.
    pub configuration_channels: Vec<(String, String)>,
    /// `(channel, version)` pairs negotiated for play.
    pub play_channels: Vec<(String, String)>,
}

impl ModdedNetworkSetupPayload {
    /// Channel this payload travels on.
    pub const CHANNEL: &'static str = CHANNEL_NEOFORGE_MODDED_NETWORK_SETUP;

    /// Encodes the raw payload body (no channel string, no frame).
    pub fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_varint(self.protocol_version);
        write_count(&mut w, self.configuration_channels.len());
        for (channel, version) in &self.configuration_channels {
            w.write_string(channel);
            w.write_string(version);
        }
        write_count(&mut w, self.play_channels.len());
        for (channel, version) in &self.play_channels {
            w.write_string(channel);
            w.write_string(version);
        }
        w.into_bytes()
    }

    /// Decodes a raw payload body produced by [`Self::encode`],
    /// rejecting truncation, negative counts, invalid channel
    /// identifiers, and trailing bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let protocol_version = r.read_varint()?;
        let configuration_channels = Self::read_pairs(&mut r)?;
        let play_channels = Self::read_pairs(&mut r)?;
        finish(&r)?;
        Ok(Self {
            protocol_version,
            configuration_channels,
            play_channels,
        })
    }

    fn read_pairs(r: &mut WireReader<'_>) -> Result<Vec<(String, String)>, ProtoError> {
        let count = read_count(r)?;
        let mut pairs = Vec::new();
        for _ in 0..count {
            let channel = read_namespaced(r)?;
            let version = r.read_string()?;
            pairs.push((channel, version));
        }
        Ok(pairs)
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

/// One known-data-map key: a registry identifier and a data-map
/// identifier within it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KnownDataMapKey {
    /// Registry identifier (`ns:path`).
    pub registry: String,
    /// Data-map identifier (`ns:path`).
    pub id: String,
}

impl KnownDataMapKey {
    /// Encodes the raw key (registry string + id string).
    pub fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        self.write_to(&mut w);
        w.into_bytes()
    }

    /// Decodes a raw key produced by [`Self::encode`], rejecting
    /// truncation, invalid identifiers, and trailing bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let key = Self::read_from(&mut r)?;
        finish(&r)?;
        Ok(key)
    }

    fn write_to(&self, w: &mut WireWriter) {
        w.write_string(&self.registry);
        w.write_string(&self.id);
    }

    fn read_from(r: &mut WireReader<'_>) -> Result<Self, ProtoError> {
        let registry = read_namespaced(r)?;
        let id = read_namespaced(r)?;
        Ok(Self { registry, id })
    }
}

/// `neoforge:known_registry_data_maps` payload (and the body of its
/// `neoforge:known_registry_data_maps_reply` reply): the data-map keys
/// the sender already knows.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct KnownRegistryDataMapsPayload {
    /// Known data-map keys.
    pub data_maps: Vec<KnownDataMapKey>,
}

impl KnownRegistryDataMapsPayload {
    /// Channel this payload travels on (S2C).
    pub const CHANNEL: &'static str = CHANNEL_NEOFORGE_KNOWN_DATA_MAPS;
    /// Reply channel (C2S) carrying the same body shape.
    pub const REPLY_CHANNEL: &'static str = CHANNEL_NEOFORGE_KNOWN_DATA_MAPS_REPLY;

    /// Encodes the raw payload body (no channel string, no frame).
    pub fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        write_count(&mut w, self.data_maps.len());
        for key in &self.data_maps {
            key.write_to(&mut w);
        }
        w.into_bytes()
    }

    /// Decodes a raw payload body produced by [`Self::encode`],
    /// rejecting truncation, negative counts, invalid identifiers, and
    /// trailing bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let count = read_count(&mut r)?;
        let mut data_maps = Vec::new();
        for _ in 0..count {
            data_maps.push(KnownDataMapKey::read_from(&mut r)?);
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
        CustomPayloadPacket::new(Self::REPLY_CHANNEL, self.encode())
    }

    /// Channel this payload travels on.
    pub fn channel(&self) -> &'static str {
        Self::CHANNEL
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

/// Builds the clean ordered S2C Configuration custom-payload sequence
/// for the NeoForge 1.21.1 handshake: `c:version`,
/// `neoforge:modded_network_setup`, `neoforge:known_registry_data_maps`,
/// `neoforge:frozen_registry_sync_start`, then
/// `neoforge:frozen_registry_sync_completed`.
///
/// The setup payload carries `config_channels` / `play_channels` at
/// protocol version 1; the known-data-maps and frozen-registry-sync
/// start payloads are empty in this burst.
pub fn neoforge_1_21_1_config_handshake_burst(
    config_channels: &[(String, String)],
    play_channels: &[(String, String)],
) -> Vec<CustomPayloadPacket> {
    vec![
        CommonVersionPayload::default().to_custom_payload(),
        ModdedNetworkSetupPayload {
            protocol_version: 1,
            configuration_channels: config_channels.to_vec(),
            play_channels: play_channels.to_vec(),
        }
        .to_custom_payload(),
        KnownRegistryDataMapsPayload::default().to_custom_payload(),
        FrozenRegistrySyncStartPayload::default().to_custom_payload(),
        FrozenRegistrySyncCompletedPayload.to_custom_payload(),
    ]
}
