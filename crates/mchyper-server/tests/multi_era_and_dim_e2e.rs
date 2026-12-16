//! Live multi-era auto-detect (`1.12.2` protocol 340 Forge FML + `1.21.1`
//! protocol 767) and live `/dim <target>` cross-dimension portal travel over TCP.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use mchyper_mmt::content_registry::PackContentRegistry;
use mchyper_proto::codec::{
    DEFAULT_MAX_PACKET_BYTES, RawFrame, encode_compressed_frame, encode_frame,
    read_compressed_frame_from, read_frame_from,
};
use mchyper_proto::gameplay_1_21_1::SetPlayerPositionC2S;
use mchyper_proto::legacy_1_12_2::{
    ChatMessage112C2S, ChatMessage112S2C, Handshake112, JoinGame112S2C, KeepAlive112C2S,
    KeepAlive112S2C, LoginStart112C2S, LoginSuccess112S2C, PROTOCOL_1_12_2, PlayerPosLook112S2C,
    RespawnS2C, SetCompression112S2C, SpawnPosition112S2C,
};
use mchyper_proto::packets::{
    AcknowledgeFinishConfiguration, ChunkDataPacket, FinishConfiguration, Handshake,
    LoginAcknowledged, LoginStart, LoginSuccess, Packet, PingRequest, PongResponse,
    ProtocolVersion, SetCenterChunk, SetCompression, StatusRequest, StatusResponse,
    SynchronizePlayerPosition,
};
use mchyper_proto::vanilla_1_21_1::{
    ChatCommandC2S, ChunkBatchFinishedS2C, ChunkBatchReceivedC2S, ChunkBatchStartS2C,
    ConfirmTeleportationC2S, GameEventS2C, PlayKeepAliveC2S, PlayKeepAliveS2C, RegistryDataS2C,
    SelectKnownPacksC2S, SelectKnownPacksS2C, SetDefaultSpawnPositionS2C, SetHeldItemS2C,
    SystemChatMessageS2C, UpdateTagsS2C, VanillaPlayLoginS2C,
};
use mchyper_server::vanilla_session::{VanillaSessionConfig, VanillaSessionServer};

struct WireClient {
    stream: TcpStream,
    threshold: Option<i32>,
}

impl WireClient {
    fn connect(addr: SocketAddr) -> Self {
        let stream = TcpStream::connect(addr).expect("connect to VanillaSessionServer");
        stream
            .set_read_timeout(Some(Duration::from_secs(15)))
            .expect("set read timeout");
        stream
            .set_write_timeout(Some(Duration::from_secs(15)))
            .expect("set write timeout");
        stream.set_nodelay(true).expect("set nodelay");
        Self {
            stream,
            threshold: None,
        }
    }

    fn send<P: Packet>(&mut self, packet: &P) {
        let frame = match self.threshold {
            Some(thr) => {
                encode_compressed_frame(P::ID, &packet.encode(), thr).expect("encode compressed")
            }
            None => encode_frame(P::ID, &packet.encode()),
        };
        self.stream.write_all(&frame).expect("write packet");
        self.stream.flush().expect("flush packet");
    }

    fn read_raw(&mut self) -> RawFrame {
        match self.threshold {
            Some(thr) => {
                read_compressed_frame_from(&mut self.stream, thr, DEFAULT_MAX_PACKET_BYTES)
                    .expect("read compressed frame")
            }
            None => {
                read_frame_from(&mut self.stream, DEFAULT_MAX_PACKET_BYTES).expect("read frame")
            }
        }
    }

    fn read_typed<P: Packet>(&mut self) -> P {
        let frame = self.read_raw();
        assert_eq!(frame.packet_id, P::ID, "packet id mismatch");
        P::decode(&frame.payload).expect("decode typed packet")
    }
}

#[derive(Debug, PartialEq)]
enum JsonVal {
    Object(BTreeMap<String, JsonVal>),
    Array(Vec<JsonVal>),
    Str(String),
    Num(i64),
    Bool(bool),
    Null,
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn parse(input: &'a str) -> Result<JsonVal, String> {
        let mut parser = Self {
            bytes: input.as_bytes(),
            pos: 0,
        };
        let value = parser.parse_value()?;
        parser.skip_ws();
        if parser.pos != parser.bytes.len() {
            return Err("trailing JSON bytes".to_owned());
        }
        Ok(value)
    }

    fn skip_ws(&mut self) {
        while let Some(&b) = self.bytes.get(self.pos) {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn parse_value(&mut self) -> Result<JsonVal, String> {
        self.skip_ws();
        let Some(&b) = self.bytes.get(self.pos) else {
            return Err("unexpected end of JSON".to_owned());
        };
        match b {
            b'{' => self.parse_object(),
            b'[' => self.parse_array(),
            b'"' => self.parse_string().map(JsonVal::Str),
            b't' => self.expect_bytes(b"true").map(|()| JsonVal::Bool(true)),
            b'f' => self.expect_bytes(b"false").map(|()| JsonVal::Bool(false)),
            b'n' => self.expect_bytes(b"null").map(|()| JsonVal::Null),
            b'-' | b'0'..=b'9' => self.parse_number().map(JsonVal::Num),
            other => Err(format!("unexpected JSON byte: {other:#x}")),
        }
    }

    fn expect_bytes(&mut self, expected: &[u8]) -> Result<(), String> {
        if self.bytes.get(self.pos..self.pos + expected.len()) == Some(expected) {
            self.pos += expected.len();
            Ok(())
        } else {
            Err("unexpected literal".to_owned())
        }
    }

    fn parse_object(&mut self) -> Result<JsonVal, String> {
        self.pos += 1;
        let mut map = BTreeMap::new();
        self.skip_ws();
        if self.bytes.get(self.pos) == Some(&b'}') {
            self.pos += 1;
            return Ok(JsonVal::Object(map));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.bytes.get(self.pos) != Some(&b':') {
                return Err("expected ':'".to_owned());
            }
            self.pos += 1;
            let value = self.parse_value()?;
            map.insert(key, value);
            self.skip_ws();
            match self.bytes.get(self.pos) {
                Some(&b',') => self.pos += 1,
                Some(&b'}') => {
                    self.pos += 1;
                    return Ok(JsonVal::Object(map));
                }
                _ => return Err("expected ',' or '}'".to_owned()),
            }
        }
    }

    fn parse_array(&mut self) -> Result<JsonVal, String> {
        self.pos += 1;
        let mut items = Vec::new();
        self.skip_ws();
        if self.bytes.get(self.pos) == Some(&b']') {
            self.pos += 1;
            return Ok(JsonVal::Array(items));
        }
        loop {
            items.push(self.parse_value()?);
            self.skip_ws();
            match self.bytes.get(self.pos) {
                Some(&b',') => self.pos += 1,
                Some(&b']') => {
                    self.pos += 1;
                    return Ok(JsonVal::Array(items));
                }
                _ => return Err("expected ',' or ']'".to_owned()),
            }
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        if self.bytes.get(self.pos) != Some(&b'"') {
            return Err("expected '\"'".to_owned());
        }
        self.pos += 1;
        let mut out = String::new();
        while let Some(&b) = self.bytes.get(self.pos) {
            self.pos += 1;
            if b == b'"' {
                return Ok(out);
            }
            if b == b'\\' {
                let Some(&esc) = self.bytes.get(self.pos) else {
                    return Err("unterminated escape".to_owned());
                };
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\x08'),
                    b'f' => out.push('\x0C'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let hex = self
                            .bytes
                            .get(self.pos..self.pos + 4)
                            .ok_or_else(|| "truncated \\u escape".to_owned())?;
                        let hex_str =
                            std::str::from_utf8(hex).map_err(|_| "invalid hex".to_owned())?;
                        let code = u32::from_str_radix(hex_str, 16)
                            .map_err(|_| "invalid \\u hex".to_owned())?;
                        let ch =
                            char::from_u32(code).ok_or_else(|| "invalid unicode".to_owned())?;
                        out.push(ch);
                        self.pos += 4;
                    }
                    _ => return Err("unknown escape".to_owned()),
                }
            } else {
                let start = self.pos - 1;
                while let Some(&next) = self.bytes.get(self.pos) {
                    if next == b'"' || next == b'\\' {
                        break;
                    }
                    self.pos += 1;
                }
                let slice = std::str::from_utf8(&self.bytes[start..self.pos])
                    .map_err(|_| "invalid utf8 in string".to_owned())?;
                out.push_str(slice);
            }
        }
        Err("unterminated string".to_owned())
    }

    fn parse_number(&mut self) -> Result<i64, String> {
        let start = self.pos;
        if self.bytes.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        while let Some(&b) = self.bytes.get(self.pos) {
            if b.is_ascii_digit() {
                self.pos += 1;
            } else {
                break;
            }
        }
        let text = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| "invalid number".to_owned())?;
        text.parse::<i64>().map_err(|_| "invalid integer".to_owned())
    }
}

fn is_valid_dashed_uuid(uuid: &str) -> bool {
    let bytes = uuid.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    for (idx, &b) in bytes.iter().enumerate() {
        if matches!(idx, 8 | 13 | 18 | 23) {
            if b != b'-' {
                return false;
            }
        } else if !b.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

fn wait_until<F>(what: &str, mut condition: F)
where
    F: FnMut() -> bool,
{
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        if condition() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for {what}");
}

fn chat_text_1_21_1(packet: &SystemChatMessageS2C) -> String {
    String::from_utf8_lossy(&packet.content_nbt).into_owned()
}

fn join_1_21_1_desktop_client(
    addr: SocketAddr,
    chunk_count: usize,
    username: &str,
    uuid: [u8; 16],
) -> WireClient {
    let mut client = WireClient::connect(addr);
    client.send(&Handshake {
        protocol_version: ProtocolVersion::V1_21_1.get(),
        server_addr: "127.0.0.1".to_owned(),
        server_port: addr.port(),
        next_state: 2,
    });
    client.send(&LoginStart {
        name: username.to_owned(),
        uuid,
    });
    let compression: SetCompression = client.read_typed();
    assert_eq!(compression.threshold, 256);
    client.threshold = Some(compression.threshold);

    let login_success: LoginSuccess = client.read_typed();
    assert_eq!(login_success.username, username);
    client.send(&LoginAcknowledged);

    let _known_packs_s2c: SelectKnownPacksS2C = client.read_typed();
    client.send(&SelectKnownPacksC2S { packs: Vec::new() });

    for _ in 0..11 {
        let _reg: RegistryDataS2C = client.read_typed();
    }
    let _tags: UpdateTagsS2C = client.read_typed();
    let _finish: FinishConfiguration = client.read_typed();
    client.send(&AcknowledgeFinishConfiguration);

    let _play_login: VanillaPlayLoginS2C = client.read_typed();
    let _spawn_pos: SetDefaultSpawnPositionS2C = client.read_typed();
    let _held: SetHeldItemS2C = client.read_typed();
    let _game_event: GameEventS2C = client.read_typed();
    let _center: SetCenterChunk = client.read_typed();
    let _batch_start: ChunkBatchStartS2C = client.read_typed();
    for _ in 0..chunk_count {
        let _chunk: ChunkDataPacket = client.read_typed();
    }
    let batch_end: ChunkBatchFinishedS2C = client.read_typed();
    assert_eq!(
        batch_end.batch_size,
        i32::try_from(chunk_count).unwrap_or(i32::MAX)
    );
    let sync: SynchronizePlayerPosition = client.read_typed();
    let keep_alive: PlayKeepAliveS2C = client.read_typed();

    client.send(&ConfirmTeleportationC2S {
        teleport_id: sync.teleport_id,
    });
    client.send(&ChunkBatchReceivedC2S {
        chunks_per_tick: 16.0,
    });
    client.send(&PlayKeepAliveC2S {
        keep_alive_id: keep_alive.keep_alive_id,
    });

    client
}

fn join_1_12_2_fml_client(addr: SocketAddr, username: &str) -> WireClient {
    let mut client = WireClient::connect(addr);
    client.send(&Handshake112 {
        protocol_version: PROTOCOL_1_12_2,
        server_address: "127.0.0.1\0FML\0".to_owned(),
        server_port: addr.port(),
        next_state: 2,
    });
    client.send(&LoginStart112C2S {
        username: username.to_owned(),
    });

    let comp: SetCompression112S2C = client.read_typed();
    assert_eq!(comp.threshold, 256);
    client.threshold = Some(comp.threshold);

    let login_ok: LoginSuccess112S2C = client.read_typed();
    assert_eq!(login_ok.username, username);
    assert!(
        is_valid_dashed_uuid(&login_ok.uuid_dashed),
        "1.12.2 LoginSuccess must emit valid dashed UUID, got: {}",
        login_ok.uuid_dashed
    );

    let join: JoinGame112S2C = client.read_typed();
    assert!(join.entity_id > 0);
    assert_eq!(join.dimension, 0);

    let _spawn: SpawnPosition112S2C = client.read_typed();
    let _pos_look: PlayerPosLook112S2C = client.read_typed();
    let keep_alive: KeepAlive112S2C = client.read_typed();

    client.send(&KeepAlive112C2S { id: keep_alive.id });
    client
}

#[test]
fn live_1_12_2_forge_fml_status_and_play_session_e2e() {
    let registry = PackContentRegistry {
        blocks: vec![
            "minecraft:stone".to_owned(),
            "alpha:ore".to_owned(),
            "beta:furnace".to_owned(),
        ],
        items: vec!["gamma:ingot".to_owned()],
        ..PackContentRegistry::default()
    };

    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig {
        motd: "MC Hyper Multi-Era".to_owned(),
        content_registry: Some(Arc::new(registry)),
        ..VanillaSessionConfig::default()
    })
    .expect("start multi-era VanillaSessionServer");
    let addr = server.addr();

    // 1. Status ping over 1.12.2 (protocol 340) + \0FML\0.
    {
        let mut status_client = WireClient::connect(addr);
        status_client.send(&Handshake112 {
            protocol_version: PROTOCOL_1_12_2,
            server_address: "127.0.0.1\0FML\0".to_owned(),
            server_port: addr.port(),
            next_state: 1,
        });
        status_client.send(&StatusRequest);
        let status: StatusResponse = status_client.read_typed();
        let parsed = JsonParser::parse(&status.json).expect("status response must be valid JSON");
        let JsonVal::Object(root) = parsed else {
            panic!("status JSON must be an object");
        };
        let Some(JsonVal::Object(version)) = root.get("version") else {
            panic!("missing version object");
        };
        assert_eq!(version.get("name"), Some(&JsonVal::Str("1.12.2".to_owned())));
        assert_eq!(version.get("protocol"), Some(&JsonVal::Num(340)));

        let Some(JsonVal::Object(modinfo)) = root.get("modinfo") else {
            panic!("missing modinfo object");
        };
        assert_eq!(modinfo.get("type"), Some(&JsonVal::Str("FML".to_owned())));
        let Some(JsonVal::Array(mod_list)) = modinfo.get("modList") else {
            panic!("missing modList array");
        };
        let modids: BTreeSet<String> = mod_list
            .iter()
            .filter_map(|entry| {
                let JsonVal::Object(obj) = entry else {
                    return None;
                };
                match obj.get("modid") {
                    Some(JsonVal::Str(id)) => Some(id.clone()),
                    _ => None,
                }
            })
            .collect();
        assert_eq!(
            modids,
            BTreeSet::from(["alpha".to_owned(), "beta".to_owned(), "gamma".to_owned()]),
            "modinfo.modList must derive non-minecraft namespaces from content_registry"
        );

        status_client.send(&PingRequest {
            payload: 0x1122_3344_5566_7788,
        });
        let pong: PongResponse = status_client.read_typed();
        assert_eq!(pong.payload, 0x1122_3344_5566_7788);
    }

    // 2. Login + Play over 1.12.2 (protocol 340) + \0FML\0.
    let mut play_client = join_1_12_2_fml_client(addr, "Forge112Player");
    play_client.send(&ChatMessage112C2S {
        message: "/tps".to_owned(),
    });
    let chat_reply: ChatMessage112S2C = play_client.read_typed();
    assert!(
        chat_reply.json_data.contains("MC Hyper /tps"),
        "1.12.2 /tps reply must contain 'MC Hyper /tps', got: {}",
        chat_reply.json_data
    );

    wait_until("1.12.2 counters", || {
        server.legacy_1_12_2_joins() == 1
            && server.fml_handshakes() >= 2
            && server.keep_alives_acked() >= 1
    });
    assert_eq!(server.legacy_1_12_2_joins(), 1);
    assert!(server.fml_handshakes() >= 2);
}

#[test]
fn live_1_21_1_dim_portal_switch_overworld_nether_end_e2e() {
    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig::default())
        .expect("start VanillaSessionServer");
    let addr = server.addr();
    let chunk_count = server.chunk_packets().len();

    let mut client = join_1_21_1_desktop_client(addr, chunk_count, "PortalTraveler", [7u8; 16]);

    // Move to (800.0, 70.0, -160.0) in the Overworld.
    client.send(&SetPlayerPositionC2S {
        x: 800.0,
        y: 70.0,
        z: -160.0,
        on_ground: true,
    });

    // Switch Overworld -> Nether (exact 8:1 -> (100.0, 70.0, -20.0)).
    client.send(&ChatCommandC2S {
        command: "dim nether".to_owned(),
    });
    let nether_respawn: RespawnS2C = client.read_typed();
    assert_eq!(nether_respawn.dimension_type, 1);
    assert_eq!(nether_respawn.dimension_name, "minecraft:the_nether");
    assert_eq!(nether_respawn.data_kept, 0x03);

    let nether_center: SetCenterChunk = client.read_typed();
    assert_eq!(nether_center.chunk_x, 100_i32.div_euclid(16));
    assert_eq!(nether_center.chunk_z, (-20_i32).div_euclid(16));

    let nether_pos: SynchronizePlayerPosition = client.read_typed();
    assert_eq!(nether_pos.x, 100.0);
    assert_eq!(nether_pos.y, 70.0);
    assert_eq!(nether_pos.z, -20.0);

    let nether_chat: SystemChatMessageS2C = client.read_typed();
    assert!(
        chat_text_1_21_1(&nether_chat)
            .contains("MC Hyper /dim: switched to minecraft:the_nether at (100, 70, -20)"),
        "unexpected nether confirmation chat: {}",
        chat_text_1_21_1(&nether_chat)
    );

    // Switch Nether -> End ((100.0, 49.0, 0.0)).
    client.send(&ChatCommandC2S {
        command: "dim end".to_owned(),
    });
    let end_respawn: RespawnS2C = client.read_typed();
    assert_eq!(end_respawn.dimension_type, 2);
    assert_eq!(end_respawn.dimension_name, "minecraft:the_end");
    assert_eq!(end_respawn.data_kept, 0x03);

    let end_center: SetCenterChunk = client.read_typed();
    assert_eq!(end_center.chunk_x, 100_i32.div_euclid(16));
    assert_eq!(end_center.chunk_z, 0);

    let end_pos: SynchronizePlayerPosition = client.read_typed();
    assert_eq!(end_pos.x, 100.0);
    assert_eq!(end_pos.y, 49.0);
    assert_eq!(end_pos.z, 0.0);

    let end_chat: SystemChatMessageS2C = client.read_typed();
    assert!(
        chat_text_1_21_1(&end_chat)
            .contains("MC Hyper /dim: switched to minecraft:the_end at (100, 49, 0)"),
        "unexpected end confirmation chat: {}",
        chat_text_1_21_1(&end_chat)
    );

    assert_eq!(server.dimension_switches(), 2);
}

#[test]
fn same_port_serves_1_12_2_and_1_21_1_clients_concurrently() {
    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig::default())
        .expect("start shared-port VanillaSessionServer");
    let addr = server.addr();
    let chunk_count = server.chunk_packets().len();

    let mut client_1_12_2 = join_1_12_2_fml_client(addr, "LegacyAlex");
    let mut client_1_21_1 =
        join_1_21_1_desktop_client(addr, chunk_count, "ModernSteve", [11u8; 16]);

    wait_until("both players online", || server.online_players() == 2);

    client_1_12_2.send(&ChatMessage112C2S {
        message: "/tps".to_owned(),
    });
    client_1_21_1.send(&ChatCommandC2S {
        command: "tps".to_owned(),
    });

    let reply_1_12_2: ChatMessage112S2C = client_1_12_2.read_typed();
    assert!(
        reply_1_12_2.json_data.contains("MC Hyper /tps"),
        "1.12.2 /tps failed: {}",
        reply_1_12_2.json_data
    );

    let reply_1_21_1: SystemChatMessageS2C = client_1_21_1.read_typed();
    assert!(
        chat_text_1_21_1(&reply_1_21_1).contains("MC Hyper /tps"),
        "1.21.1 /tps failed: {}",
        chat_text_1_21_1(&reply_1_21_1)
    );

    assert_eq!(server.legacy_1_12_2_joins(), 1);
    assert_eq!(server.fml_handshakes(), 1);
    assert_eq!(server.online_players(), 2);
    assert!(server.chat_commands() >= 2);
}
