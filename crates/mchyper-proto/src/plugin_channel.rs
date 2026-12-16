//! Mod and plugin custom-channel codec plus handshake-host marker
//! parsing.
//!
//! Custom payloads are `VarInt-length-prefixed channel string || raw
//! payload bytes`. Channel registration payloads (`minecraft:register`
//! / `REGISTER`) are a NUL-byte-delimited list of channel names.
//! Handshake hosts may carry NUL-separated loader/proxy markers
//! appended to the real host (Forge FML, BungeeCord forwarding);
//! [`parse_handshake_host`] separates them out.
//!
//! All decoding fails closed: empty channels, oversized frames,
//! truncated input, and non-UTF-8 channel names are errors.

use crate::ProtoError;
use crate::codec::{WireReader, WireWriter};

/// Maximum total bytes accepted for a register-channel payload.
pub const MAX_REGISTER_CHANNEL_BYTES: usize = 32_767;

/// Which loader/plugin ecosystem a custom channel belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChannelEcosystem {
    /// Vanilla Minecraft channels (e.g. `minecraft:brand`) and any
    /// channel with no recognised loader/plugin marker.
    Vanilla,
    /// Legacy Forge FML1 (1.7.10-1.12.2): `FML|HS`, `FML`, `FORGE`.
    ForgeFml1,
    /// Forge FML2/3 (1.16.5-1.20.1): `fml:handshake`, `fml:loginwrapper`,
    /// `forge:*`.
    ForgeFml2,
    /// NeoForge (1.21.1+): `neoforge:register`, `c:register`.
    NeoForge,
    /// Fabric: `fabric:registry/sync`, `fabric-networking-api-v1`.
    Fabric,
    /// Bukkit/Spigot/Paper/Bungee/Velocity plugin messaging:
    /// `minecraft:register`, `REGISTER`, `bungeecord:main`.
    BukkitPaper,
}

/// Classifies a custom-payload channel name into its ecosystem.
///
/// Matching is structural (prefix/exact channel names only). Specific
/// loader/plugin channels are recognised before the vanilla fallback,
/// so `minecraft:register` is BukkitPaper rather than Vanilla.
pub fn classify_channel(channel: &str) -> ChannelEcosystem {
    let lower = channel.to_ascii_lowercase();
    // Legacy Forge FML1 uses upper-case pipe channels.
    if channel == "FML|HS" || channel.starts_with("FML|") || channel == "FML" || channel == "FORGE"
    {
        return ChannelEcosystem::ForgeFml1;
    }
    if channel == "REGISTER" || channel == "UNREGISTER" {
        return ChannelEcosystem::BukkitPaper;
    }
    if lower.starts_with("bungeecord:") || lower == "bungeecord" {
        return ChannelEcosystem::BukkitPaper;
    }
    if lower == "minecraft:register" || lower == "minecraft:unregister" {
        return ChannelEcosystem::BukkitPaper;
    }
    if lower.starts_with("neoforge:") || lower == "c:register" || lower == "c:unregister" {
        return ChannelEcosystem::NeoForge;
    }
    if lower.starts_with("fabric:") || lower.contains("fabric") {
        return ChannelEcosystem::Fabric;
    }
    if lower.starts_with("fml:") || lower.starts_with("forge:") {
        return ChannelEcosystem::ForgeFml2;
    }
    ChannelEcosystem::Vanilla
}

/// One custom-payload message: a channel name plus opaque payload bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomPayloadPacket {
    /// Channel identifier, e.g. `minecraft:register` or `fml:handshake`.
    pub channel: String,
    /// Raw payload bytes after the channel string.
    pub data: Vec<u8>,
}

impl CustomPayloadPacket {
    /// Creates a packet from a channel name and raw payload.
    pub fn new(channel: impl Into<String>, data: Vec<u8>) -> Self {
        Self {
            channel: channel.into(),
            data,
        }
    }

    /// Ecosystem this packet's channel belongs to.
    pub fn ecosystem(&self) -> ChannelEcosystem {
        classify_channel(&self.channel)
    }

    /// Encodes as VarInt-length-prefixed channel string + raw payload.
    pub fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        w.write_string(&self.channel);
        w.write_raw(&self.data);
        w.into_bytes()
    }

    /// Decodes a packet produced by [`Self::encode`]. The payload is
    /// every remaining byte after the channel string. Fails closed on
    /// truncation, invalid UTF-8, oversized or empty channel names.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let channel = r.read_string()?;
        if channel.is_empty() {
            return Err(ProtoError::InvalidData);
        }
        let data = bytes[r.position()..].to_vec();
        Ok(Self { channel, data })
    }
}

/// Encodes a channel registration list as NUL-delimited names (the
/// `minecraft:register` / `REGISTER` payload body), with no trailing
/// NUL. An empty slice encodes to empty bytes.
pub fn encode_register_channels(channels: &[&str]) -> Vec<u8> {
    channels.join("\0").into_bytes()
}

/// Decodes a NUL-delimited registration payload produced by
/// [`encode_register_channels`]. A single trailing NUL terminator (as
/// sent by some Bukkit/Velocity implementations) is tolerated.
///
/// Fails closed with [`ProtoError::InvalidData`] on empty input or an
/// empty channel entry, [`ProtoError::TooLarge`] when the payload
/// exceeds [`MAX_REGISTER_CHANNEL_BYTES`], and
/// [`ProtoError::InvalidUtf8`] on non-UTF-8 bytes.
pub fn decode_register_channels(data: &[u8]) -> Result<Vec<String>, ProtoError> {
    if data.len() > MAX_REGISTER_CHANNEL_BYTES {
        return Err(ProtoError::TooLarge);
    }
    if data.is_empty() {
        return Err(ProtoError::InvalidData);
    }
    let body = if data.last() == Some(&0) {
        &data[..data.len() - 1]
    } else {
        data
    };
    if body.is_empty() {
        return Err(ProtoError::InvalidData);
    }
    let text = std::str::from_utf8(body).map_err(|_| ProtoError::InvalidUtf8)?;
    let mut out = Vec::new();
    for part in text.split('\0') {
        if part.is_empty() {
            return Err(ProtoError::InvalidData);
        }
        out.push(part.to_owned());
    }
    if out.is_empty() {
        return Err(ProtoError::InvalidData);
    }
    Ok(out)
}

/// Loader/proxy marker embedded in a handshake host string after a
/// NUL byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HandshakeMarker {
    /// No marker; the host is a plain address.
    None,
    /// Legacy Forge FML1 marker `\0FML\0` (1.7.10-1.12.2).
    ForgeFml1,
    /// Forge FML2 marker `\0FML2\0` (1.16-1.20).
    ForgeFml2,
    /// Forge FML3 marker `\0FML3\0` (1.16-1.20).
    ForgeFml3,
    /// BungeeCord/Velocity IP-forwarding fields appended after the host.
    BungeeCord,
}

impl HandshakeMarker {
    /// Maps one NUL-separated host segment to a marker, if it is one.
    pub fn from_segment(segment: &str) -> Option<Self> {
        match segment {
            "FML" => Some(Self::ForgeFml1),
            "FML2" => Some(Self::ForgeFml2),
            "FML3" => Some(Self::ForgeFml3),
            _ => {
                if segment.eq_ignore_ascii_case("bungeecord")
                    || segment.eq_ignore_ascii_case("bungeecord:main")
                {
                    Some(Self::BungeeCord)
                } else {
                    None
                }
            }
        }
    }

    /// Whether this marker denotes a Forge/FML handshake.
    pub const fn is_forge(self) -> bool {
        matches!(self, Self::ForgeFml1 | Self::ForgeFml2 | Self::ForgeFml3)
    }

    /// Whether this marker denotes proxy IP forwarding.
    pub const fn is_bungeecord(self) -> bool {
        matches!(self, Self::BungeeCord)
    }
}

/// A handshake host with any embedded marker fields separated out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedHandshakeHost {
    /// The real host, before the first NUL byte.
    pub clean_host: String,
    /// Marker found in the host, or [`HandshakeMarker::None`].
    pub marker: HandshakeMarker,
    /// Fields after the host/marker (Forge version fields, or the
    /// BungeeCord ip/uuid/properties fields).
    pub extra_fields: Vec<String>,
}

impl ParsedHandshakeHost {
    /// Whether the host carried a Forge/FML marker.
    pub fn is_forge(&self) -> bool {
        self.marker.is_forge()
    }

    /// Whether the host carried BungeeCord forwarding fields.
    pub fn is_bungeecord(&self) -> bool {
        self.marker.is_bungeecord()
    }
}

fn looks_like_uuid(segment: &str) -> bool {
    let compact_len_ok = segment.len() == 32 && segment.bytes().all(|b| b.is_ascii_hexdigit());
    let dashed_len_ok =
        segment.len() == 36 && segment.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
    compact_len_ok || dashed_len_ok
}

fn looks_like_forwarding_ip(segment: &str) -> bool {
    use std::net::IpAddr;
    segment.parse::<IpAddr>().is_ok()
}

/// Parses a `Handshake.server_addr` value into a clean host plus any
/// embedded marker.
///
/// Recognises `\0FML\0` (FML1), `\0FML2\0` / `\0FML3\0` (FML2/3), and
/// BungeeCord forwarding (`host\0<ip>\0<uuid>\0<properties-json>`).
/// A plain host with no NUL yields [`HandshakeMarker::None`] and no
/// extra fields. Unknown NUL-separated suffixes are preserved in
/// `extra_fields` with marker `None` rather than discarded.
pub fn parse_handshake_host(raw: &str) -> ParsedHandshakeHost {
    let segments: Vec<&str> = raw.split('\0').collect();
    if segments.len() == 1 {
        return ParsedHandshakeHost {
            clean_host: raw.to_owned(),
            marker: HandshakeMarker::None,
            extra_fields: Vec::new(),
        };
    }
    // Marker-first form (empty host segment before the marker).
    if segments[0].is_empty()
        && let Some(marker) = HandshakeMarker::from_segment(segments[1])
    {
        return ParsedHandshakeHost {
            clean_host: segments.get(2).map_or("", |s| *s).to_owned(),
            marker,
            extra_fields: segments.iter().skip(3).map(|s| (*s).to_owned()).collect(),
        };
    }
    let clean_host = segments[0].to_owned();
    let marker_segment = segments[1];
    if let Some(marker) = HandshakeMarker::from_segment(marker_segment) {
        // For FML markers, fields after the marker are extras; a
        // trailing empty segment (from a final NUL) carries nothing.
        let mut extra: Vec<String> = segments.iter().skip(2).map(|s| (*s).to_owned()).collect();
        if marker != HandshakeMarker::BungeeCord {
            if extra.last().is_some_and(|s| s.is_empty()) {
                extra.pop();
            }
            return ParsedHandshakeHost {
                clean_host,
                marker,
                extra_fields: extra,
            };
        }
    }
    // BungeeCord/Velocity forwarding: host \0 ip \0 uuid [\0 properties]
    let is_bungee = looks_like_forwarding_ip(marker_segment)
        || (segments.len() >= 4
            && looks_like_uuid(segments[2])
            && (looks_like_forwarding_ip(marker_segment)
                || marker_segment.contains('.')
                || marker_segment.contains(':')));
    if is_bungee {
        return ParsedHandshakeHost {
            clean_host,
            marker: HandshakeMarker::BungeeCord,
            extra_fields: segments.iter().skip(1).map(|s| (*s).to_owned()).collect(),
        };
    }
    ParsedHandshakeHost {
        clean_host,
        marker: HandshakeMarker::None,
        extra_fields: segments.iter().skip(1).map(|s| (*s).to_owned()).collect(),
    }
}
