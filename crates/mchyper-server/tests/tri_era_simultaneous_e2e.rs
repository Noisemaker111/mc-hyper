//! Live tri-era auto-detect (`1.12.2` protocol 340 + `1.20.1` protocol 763
//! Forge FML3 + `1.21.1` protocol 767) simultaneously on `VanillaSessionServer`.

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
use mchyper_proto::legacy_1_12_2::{
    ChatMessage112C2S, ChatMessage112S2C, Handshake112, JoinGame112S2C, KeepAlive112C2S,
    KeepAlive112S2C, LoginStart112C2S, LoginSuccess112S2C, PROTOCOL_1_12_2, PlayerPosLook112S2C,
    SetCompression112S2C, SpawnPosition112S2C,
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
use mchyper_proto::wire_1_20_1::{
    ChatCommand763C2S, FML3_HANDSHAKE_MARKER, Handshake763, KeepAlive763C2S, KeepAlive763S2C,
    LoginPlay763S2C, LoginStart763C2S, LoginSuccess763S2C, PROTOCOL_1_20_1, SetCompression763S2C,
    SetDefaultSpawnPosition763S2C, SynchronizePlayerPosition763S2C, SystemChat763S2C,
    validate_named_nbt,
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

    let join: JoinGame112S2C = client.read_typed();
    assert!(join.entity_id > 0);
    assert_eq!(join.dimension, 0);

    let _spawn: SpawnPosition112S2C = client.read_typed();
    let _pos_look: PlayerPosLook112S2C = client.read_typed();
    let keep_alive: KeepAlive112S2C = client.read_typed();
    client.send(&KeepAlive112C2S { id: keep_alive.id });

    client
}

fn join_1_20_1_fml3_client(addr: SocketAddr, username: &str) -> WireClient {
    let mut client = WireClient::connect(addr);
    client.send(&Handshake763 {
        protocol_version: PROTOCOL_1_20_1,
        server_address: format!("127.0.0.1{FML3_HANDSHAKE_MARKER}"),
        server_port: addr.port(),
        next_state: 2,
    });
    client.send(&LoginStart763C2S {
        username: username.to_owned(),
        player_uuid: None,
    });

    let comp: SetCompression763S2C = client.read_typed();
    assert_eq!(comp.threshold, 256);
    client.threshold = Some(comp.threshold);

    let login_ok: LoginSuccess763S2C = client.read_typed();
    assert_eq!(login_ok.username, username);
    assert_eq!(login_ok.properties_count, 0);
    assert_ne!(login_ok.uuid, [0u8; 16]);

    // 1.20.1 skips Configuration and enters Play directly.
    let login_play: LoginPlay763S2C = client.read_typed();
    assert!(login_play.entity_id > 0);
    assert_eq!(login_play.dimension_name, "minecraft:overworld");
    assert!(
        validate_named_nbt(&login_play.registry_codec_nbt).is_ok(),
        "LoginPlay763 registry_codec_nbt must be valid named root NBT"
    );

    let spawn: SetDefaultSpawnPosition763S2C = client.read_typed();
    assert_eq!(spawn.location.y, 80);

    let pos_look: SynchronizePlayerPosition763S2C = client.read_typed();
    assert_eq!(pos_look.teleport_id, 1);

    let keep_alive: KeepAlive763S2C = client.read_typed();
    client.send(&KeepAlive763C2S { id: keep_alive.id });

    client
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

#[test]
fn live_1_20_1_fml3_status_and_play_e2e() {
    let registry = PackContentRegistry {
        blocks: vec![
            "minecraft:stone".to_owned(),
            "create:cogwheel".to_owned(),
            "mekanism:metallurgic_infuser".to_owned(),
        ],
        items: vec!["ae2:certus_quartz_crystal".to_owned()],
        ..PackContentRegistry::default()
    };

    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig {
        motd: "MC Hyper Tri-Era".to_owned(),
        content_registry: Some(Arc::new(registry)),
        ..VanillaSessionConfig::default()
    })
    .expect("start VanillaSessionServer");
    let addr = server.addr();

    // 1. Status ping over 1.20.1 (protocol 763) + \0FML3\0.
    {
        let mut status_client = WireClient::connect(addr);
        status_client.send(&Handshake763 {
            protocol_version: PROTOCOL_1_20_1,
            server_address: format!("127.0.0.1{FML3_HANDSHAKE_MARKER}"),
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
        assert_eq!(version.get("name"), Some(&JsonVal::Str("1.20.1".to_owned())));
        assert_eq!(version.get("protocol"), Some(&JsonVal::Num(763)));

        let Some(JsonVal::Object(forge_data)) = root.get("forgeData") else {
            panic!("missing forgeData object");
        };
        assert_eq!(forge_data.get("fmlNetworkVersion"), Some(&JsonVal::Num(3)));
        let Some(JsonVal::Array(mods)) = forge_data.get("mods") else {
            panic!("missing forgeData.mods array");
        };
        let mod_ids: BTreeSet<String> = mods
            .iter()
            .filter_map(|entry| {
                let JsonVal::Object(obj) = entry else {
                    return None;
                };
                match obj.get("modId") {
                    Some(JsonVal::Str(id)) => Some(id.clone()),
                    _ => None,
                }
            })
            .collect();
        assert_eq!(
            mod_ids,
            BTreeSet::from([
                "ae2".to_owned(),
                "create".to_owned(),
                "mekanism".to_owned(),
            ]),
            "forgeData.mods must derive non-minecraft namespaces from content_registry"
        );

        status_client.send(&PingRequest {
            payload: 0x0102_0304_0506_0708,
        });
        let pong: PongResponse = status_client.read_typed();
        assert_eq!(pong.payload, 0x0102_0304_0506_0708);
    }

    // 2. Login + Play over 1.20.1 (protocol 763) + \0FML3\0.
    let mut play_client = join_1_20_1_fml3_client(addr, "Forge763Player");
    play_client.send(&ChatCommand763C2S {
        command: "tps".to_owned(),
        timestamp: 1_700_000_000_000,
        salt: 42,
    });
    let reply: SystemChat763S2C = play_client.read_typed();
    assert!(!reply.overlay);
    assert!(
        reply.json_content.contains("MC Hyper /tps"),
        "1.20.1 /tps reply must contain 'MC Hyper /tps', got: {}",
        reply.json_content
    );

    wait_until("1.20.1 counters", || {
        server.joins_1_20_1() == 1
            && server.fml3_handshakes() >= 2
            && server.keep_alives_acked() >= 1
    });
    assert_eq!(server.joins_1_20_1(), 1);
    assert!(server.fml3_handshakes() >= 2);
}

#[test]
fn tri_era_1_12_2_and_1_20_1_and_1_21_1_simultaneous_same_port() {
    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig::default())
        .expect("start tri-era VanillaSessionServer");
    let addr = server.addr();
    let chunk_count = server.chunk_packets().len();

    let mut client_1_12_2 = join_1_12_2_fml_client(addr, "LegacyAlex");
    let mut client_1_20_1 = join_1_20_1_fml3_client(addr, "Forge1201Riley");
    let mut client_1_21_1 =
        join_1_21_1_desktop_client(addr, chunk_count, "ModernSteve", [11u8; 16]);

    wait_until("all three era players online", || {
        server.online_players() == 3
    });

    client_1_12_2.send(&ChatMessage112C2S {
        message: "/tps".to_owned(),
    });
    client_1_20_1.send(&ChatCommand763C2S {
        command: "tps".to_owned(),
        timestamp: 1_700_000_000_123,
        salt: 99,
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

    let reply_1_20_1: SystemChat763S2C = client_1_20_1.read_typed();
    assert!(
        reply_1_20_1.json_content.contains("MC Hyper /tps"),
        "1.20.1 /tps failed: {}",
        reply_1_20_1.json_content
    );

    let reply_1_21_1: SystemChatMessageS2C = client_1_21_1.read_typed();
    let reply_1_21_1_text = String::from_utf8_lossy(&reply_1_21_1.content_nbt);
    assert!(
        reply_1_21_1_text.contains("MC Hyper /tps"),
        "1.21.1 /tps failed: {reply_1_21_1_text}"
    );

    assert_eq!(server.legacy_1_12_2_joins(), 1);
    assert_eq!(server.joins_1_20_1(), 1);
    assert_eq!(server.fml_handshakes(), 1);
    assert_eq!(server.fml3_handshakes(), 1);
    assert_eq!(server.online_players(), 3);
    assert!(server.chat_commands() >= 3);
}
