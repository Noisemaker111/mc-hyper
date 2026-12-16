//! Multi-version protocol adapter: maps canonical packet kinds onto the
//! exact wire packet ids of each supported Minecraft protocol version.
//!
//! The mapping is bijective per (version, connection state, direction):
//! every canonical kind has one id per version, and that id resolves back
//! to exactly that kind. For 1.21.1 (767) the ids match the typed packets
//! in [`crate::packets`] (`LoginSuccess`, `PlayLogin`,
//! `KeepAliveClientbound`, `KeepAliveServerbound`, `ChunkDataPacket`,
//! `BlockUpdate`, `SynchronizePlayerPosition`, `SetPlayerPosition`,
//! `PlayDisconnect`).
//!
//! `PlayerMoveC2S` is the canonical position-only movement packet
//! (`SetPlayerPosition` in `packets.rs`), so it maps to each version's
//! position-only serverbound packet rather than its position-and-look
//! variant.

use crate::packets::ConnectionState;

/// A supported Minecraft wire protocol version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SupportedProtocol {
    /// Java 1.7.10, protocol 5.
    V1_7_10,
    /// Java 1.12.2, protocol 340.
    V1_12_2,
    /// Java 1.16.5, protocol 754.
    V1_16_5,
    /// Java 1.18.2, protocol 758.
    V1_18_2,
    /// Java 1.19.2, protocol 760.
    V1_19_2,
    /// Java 1.20.1, protocol 763.
    V1_20_1,
    /// Java 1.21.1, protocol 767.
    V1_21_1,
    /// Java 1.21.4, protocol 769.
    V1_21_4,
    /// Java 26.1, protocol 770.
    V26_1,
}

fn escape_json_string(value: &str, out: &mut String) {
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0' => out.push_str("\\u0000"),
            c if c.is_control() => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
}

impl SupportedProtocol {
    /// Every supported protocol, oldest first.
    pub const ALL: [Self; 9] = [
        Self::V1_7_10,
        Self::V1_12_2,
        Self::V1_16_5,
        Self::V1_18_2,
        Self::V1_19_2,
        Self::V1_20_1,
        Self::V1_21_1,
        Self::V1_21_4,
        Self::V26_1,
    ];

    /// Resolves a wire protocol number to a supported version, if any.
    pub fn from_wire_version(v: i32) -> Option<Self> {
        match v {
            5 => Some(Self::V1_7_10),
            340 => Some(Self::V1_12_2),
            754 => Some(Self::V1_16_5),
            758 => Some(Self::V1_18_2),
            760 => Some(Self::V1_19_2),
            763 => Some(Self::V1_20_1),
            767 => Some(Self::V1_21_1),
            769 => Some(Self::V1_21_4),
            770 => Some(Self::V26_1),
            _ => None,
        }
    }

    /// The wire protocol number for this version.
    pub const fn wire_version(self) -> i32 {
        match self {
            Self::V1_7_10 => 5,
            Self::V1_12_2 => 340,
            Self::V1_16_5 => 754,
            Self::V1_18_2 => 758,
            Self::V1_19_2 => 760,
            Self::V1_20_1 => 763,
            Self::V1_21_1 => 767,
            Self::V1_21_4 => 769,
            Self::V26_1 => 770,
        }
    }

    /// Human-readable version name, e.g. `1.21.1`.
    pub const fn version_name(self) -> &'static str {
        match self {
            Self::V1_7_10 => "1.7.10",
            Self::V1_12_2 => "1.12.2",
            Self::V1_16_5 => "1.16.5",
            Self::V1_18_2 => "1.18.2",
            Self::V1_19_2 => "1.19.2",
            Self::V1_20_1 => "1.20.1",
            Self::V1_21_1 => "1.21.1",
            Self::V1_21_4 => "1.21.4",
            Self::V26_1 => "26.1",
        }
    }

    /// Whether this era has the Configuration phase (introduced in
    /// 1.20.2): `true` for 1.21.1, 1.21.4 and 26.1; `false` for
    /// 1.7.10 through 1.20.1.
    pub const fn uses_configuration_phase(self) -> bool {
        match self {
            Self::V1_21_1 | Self::V1_21_4 | Self::V26_1 => true,
            Self::V1_7_10
            | Self::V1_12_2
            | Self::V1_16_5
            | Self::V1_18_2
            | Self::V1_19_2
            | Self::V1_20_1 => false,
        }
    }

    /// Builds the server-list status JSON for this version.
    ///
    /// Includes the vanilla `version` / `players` / `description`
    /// fields plus mod-loader compatibility payloads understood across
    /// eras: legacy Forge `modinfo` (1.7.10/1.12.2 FML) and modern
    /// FML `forgeData` / NeoForge `neoforgeData` (1.16.5+ / 1.21.1+),
    /// so old and new clients can both read the mod count. The MOTD
    /// and version name are JSON-escaped.
    pub fn status_json(
        self,
        motd: &str,
        online: i32,
        max_players: i32,
        mod_count: usize,
    ) -> String {
        let mut motd_esc = String::new();
        escape_json_string(motd, &mut motd_esc);
        let mut mod_list = String::new();
        let mut forge_mods = String::new();
        for i in 0..mod_count {
            if i > 0 {
                mod_list.push(',');
                forge_mods.push(',');
            }
            mod_list.push_str(&format!("{{\"modid\":\"mod{i}\",\"version\":\"1.0.0\"}}"));
            forge_mods.push_str(&format!("{{\"modId\":\"mod{i}\",\"modmarker\":\"1.0.0\"}}"));
        }
        let legacy_modinfo = format!(
            "\"modinfo\":{{\"type\":\"FML\",\"modCount\":{mod_count},\"modList\":[{mod_list}]}}"
        );
        let modern_forge = format!(
            "\"forgeData\":{{\"channels\":[],\"mods\":[{forge_mods}],\"fmlNetworkVersion\":3}}"
        );
        let neoforge = format!(
            "\"neoforgeData\":{{\"channels\":[],\"mods\":[{forge_mods}],\"neoforgeVersion\":1,\"fmlNetworkVersion\":4}}"
        );
        format!(
            "{{\"version\":{{\"name\":\"{}\",\"protocol\":{}}},\"players\":{{\"online\":{},\"max\":{},\"sample\":[]}},\"description\":{{\"text\":\"{}\"}},\"modCount\":{},\"favicon\":\"\",\"enforcesSecureChat\":false,{legacy_modinfo},{modern_forge},{neoforge}}}",
            self.version_name(),
            self.wire_version(),
            online,
            max_players,
            motd_esc,
            mod_count,
        )
    }
}

/// A version-agnostic packet kind understood by the canonical server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CanonicalPacketKind {
    /// Clientbound login success (Login state).
    LoginSuccess,
    /// Clientbound join-game / login-play (Play state).
    PlayLogin,
    /// Server -> client keep-alive (Play state).
    KeepAliveS2C,
    /// Client -> server keep-alive reply (Play state).
    KeepAliveC2S,
    /// Clientbound chunk data (Play state).
    ChunkData,
    /// Clientbound single-block update (Play state).
    BlockUpdate,
    /// Clientbound player position sync / teleport (Play state).
    PlayerPositionS2C,
    /// Client -> server position-only movement (Play state).
    PlayerMoveC2S,
    /// Clientbound play disconnect (Play state).
    PlayDisconnect,
}

impl CanonicalPacketKind {
    /// Every canonical kind.
    pub const ALL: [Self; 9] = [
        Self::LoginSuccess,
        Self::PlayLogin,
        Self::KeepAliveS2C,
        Self::KeepAliveC2S,
        Self::ChunkData,
        Self::BlockUpdate,
        Self::PlayerPositionS2C,
        Self::PlayerMoveC2S,
        Self::PlayDisconnect,
    ];

    /// The connection state this packet travels in, in every version.
    pub const fn connection_state(self) -> ConnectionState {
        match self {
            Self::LoginSuccess => ConnectionState::Login,
            Self::PlayLogin
            | Self::KeepAliveS2C
            | Self::KeepAliveC2S
            | Self::ChunkData
            | Self::BlockUpdate
            | Self::PlayerPositionS2C
            | Self::PlayerMoveC2S
            | Self::PlayDisconnect => ConnectionState::Play,
        }
    }

    /// Whether this packet travels server -> client (`true`) or
    /// client -> server (`false`) in every version.
    pub const fn is_clientbound(self) -> bool {
        match self {
            Self::KeepAliveC2S | Self::PlayerMoveC2S => false,
            Self::LoginSuccess
            | Self::PlayLogin
            | Self::KeepAliveS2C
            | Self::ChunkData
            | Self::BlockUpdate
            | Self::PlayerPositionS2C
            | Self::PlayDisconnect => true,
        }
    }
}

/// The exact wire packet id of `kind` under `proto`.
pub fn wire_packet_id(proto: SupportedProtocol, kind: CanonicalPacketKind) -> i32 {
    use CanonicalPacketKind as K;
    use SupportedProtocol as P;
    match (proto, kind) {
        // 1.21.1 (767): ids match `packets.rs` packet consts exactly.
        (P::V1_21_1, K::LoginSuccess) => 0x02,
        (P::V1_21_1, K::PlayLogin) => 0x2B,
        (P::V1_21_1, K::KeepAliveS2C) => 0x26,
        (P::V1_21_1, K::KeepAliveC2S) => 0x18,
        (P::V1_21_1, K::ChunkData) => 0x27,
        (P::V1_21_1, K::BlockUpdate) => 0x09,
        (P::V1_21_1, K::PlayerPositionS2C) => 0x40,
        (P::V1_21_1, K::PlayerMoveC2S) => 0x1A,
        (P::V1_21_1, K::PlayDisconnect) => 0x1D,
        // 1.20.1 (763).
        (P::V1_20_1, K::LoginSuccess) => 0x02,
        (P::V1_20_1, K::PlayLogin) => 0x28,
        (P::V1_20_1, K::KeepAliveS2C) => 0x23,
        (P::V1_20_1, K::KeepAliveC2S) => 0x12,
        (P::V1_20_1, K::ChunkData) => 0x24,
        (P::V1_20_1, K::BlockUpdate) => 0x0A,
        (P::V1_20_1, K::PlayerPositionS2C) => 0x3C,
        (P::V1_20_1, K::PlayerMoveC2S) => 0x14,
        (P::V1_20_1, K::PlayDisconnect) => 0x1A,
        // 1.12.2 (340).
        (P::V1_12_2, K::LoginSuccess) => 0x02,
        (P::V1_12_2, K::PlayLogin) => 0x23,
        (P::V1_12_2, K::KeepAliveS2C) => 0x1F,
        (P::V1_12_2, K::KeepAliveC2S) => 0x0B,
        (P::V1_12_2, K::ChunkData) => 0x20,
        (P::V1_12_2, K::BlockUpdate) => 0x0B,
        (P::V1_12_2, K::PlayerPositionS2C) => 0x2F,
        (P::V1_12_2, K::PlayerMoveC2S) => 0x0D,
        (P::V1_12_2, K::PlayDisconnect) => 0x1A,
        // 1.21.4 (769).
        (P::V1_21_4, K::LoginSuccess) => 0x03,
        (P::V1_21_4, K::PlayLogin) => 0x2B,
        (P::V1_21_4, K::KeepAliveS2C) => 0x26,
        (P::V1_21_4, K::KeepAliveC2S) => 0x18,
        (P::V1_21_4, K::ChunkData) => 0x27,
        (P::V1_21_4, K::BlockUpdate) => 0x09,
        (P::V1_21_4, K::PlayerPositionS2C) => 0x40,
        (P::V1_21_4, K::PlayerMoveC2S) => 0x1B,
        (P::V1_21_4, K::PlayDisconnect) => 0x1D,
        // 26.1 (770).
        (P::V26_1, K::LoginSuccess) => 0x03,
        (P::V26_1, K::PlayLogin) => 0x2C,
        (P::V26_1, K::KeepAliveS2C) => 0x26,
        (P::V26_1, K::KeepAliveC2S) => 0x19,
        (P::V26_1, K::ChunkData) => 0x28,
        (P::V26_1, K::BlockUpdate) => 0x0A,
        (P::V26_1, K::PlayerPositionS2C) => 0x41,
        (P::V26_1, K::PlayerMoveC2S) => 0x1B,
        (P::V26_1, K::PlayDisconnect) => 0x1E,
        // 1.19.2 (760).
        (P::V1_19_2, K::LoginSuccess) => 0x02,
        (P::V1_19_2, K::PlayLogin) => 0x27,
        (P::V1_19_2, K::KeepAliveS2C) => 0x24,
        (P::V1_19_2, K::KeepAliveC2S) => 0x10,
        (P::V1_19_2, K::ChunkData) => 0x23,
        (P::V1_19_2, K::BlockUpdate) => 0x0A,
        (P::V1_19_2, K::PlayerPositionS2C) => 0x39,
        (P::V1_19_2, K::PlayerMoveC2S) => 0x14,
        (P::V1_19_2, K::PlayDisconnect) => 0x19,
        // 1.18.2 (758).
        (P::V1_18_2, K::LoginSuccess) => 0x02,
        (P::V1_18_2, K::PlayLogin) => 0x26,
        (P::V1_18_2, K::KeepAliveS2C) => 0x24,
        (P::V1_18_2, K::KeepAliveC2S) => 0x0F,
        (P::V1_18_2, K::ChunkData) => 0x22,
        (P::V1_18_2, K::BlockUpdate) => 0x0B,
        (P::V1_18_2, K::PlayerPositionS2C) => 0x38,
        (P::V1_18_2, K::PlayerMoveC2S) => 0x13,
        (P::V1_18_2, K::PlayDisconnect) => 0x1A,
        // 1.16.5 (754).
        (P::V1_16_5, K::LoginSuccess) => 0x02,
        (P::V1_16_5, K::PlayLogin) => 0x26,
        (P::V1_16_5, K::KeepAliveS2C) => 0x21,
        (P::V1_16_5, K::KeepAliveC2S) => 0x0F,
        (P::V1_16_5, K::ChunkData) => 0x22,
        (P::V1_16_5, K::BlockUpdate) => 0x0C,
        (P::V1_16_5, K::PlayerPositionS2C) => 0x36,
        (P::V1_16_5, K::PlayerMoveC2S) => 0x12,
        (P::V1_16_5, K::PlayDisconnect) => 0x1B,
        // 1.7.10 (5).
        (P::V1_7_10, K::LoginSuccess) => 0x02,
        (P::V1_7_10, K::PlayLogin) => 0x01,
        (P::V1_7_10, K::KeepAliveS2C) => 0x00,
        (P::V1_7_10, K::KeepAliveC2S) => 0x00,
        (P::V1_7_10, K::ChunkData) => 0x21,
        (P::V1_7_10, K::BlockUpdate) => 0x23,
        (P::V1_7_10, K::PlayerPositionS2C) => 0x08,
        (P::V1_7_10, K::PlayerMoveC2S) => 0x04,
        (P::V1_7_10, K::PlayDisconnect) => 0x40,
    }
}

/// Resolves a wire packet id back to its canonical kind under `proto`,
/// requiring the expected connection state and direction. Returns `None`
/// for ids outside the canonical set or arriving in the wrong state or
/// direction.
pub fn from_wire_packet_id(
    proto: SupportedProtocol,
    state: ConnectionState,
    id: i32,
    is_clientbound: bool,
) -> Option<CanonicalPacketKind> {
    CanonicalPacketKind::ALL.into_iter().find(|&kind| {
        kind.connection_state() == state
            && kind.is_clientbound() == is_clientbound
            && wire_packet_id(proto, kind) == id
    })
}
