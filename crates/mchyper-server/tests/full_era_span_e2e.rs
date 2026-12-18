//! Live 5-era simultaneous auto-detect (`1.7.10` protocol 5, `1.12.2`
//! protocol 340, `1.20.1` protocol 763, `1.21.1` protocol 767, and `26.x`
//! protocol 775) on one TCP port plus real incremental chunk lighting
//! telemetry on live block place/break.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use mchyper_proto::codec::{
    BlockPos as WireBlockPos, DEFAULT_MAX_PACKET_BYTES, RawFrame, encode_compressed_frame,
    encode_frame, read_compressed_frame_from, read_frame_from,
};
use mchyper_proto::era_anchors::{
    ChatMessage1710C2S, ChatMessage1710S2C, ClientInfo26xC2S, FML_HANDSHAKE_MARKER, Handshake26x,
    Handshake1710, JoinGame1710S2C, KeepAlive1710, LoginStart26xC2S, LoginStart1710C2S,
    LoginSuccess26xS2C, LoginSuccess1710S2C, PROTOCOL_1_7_10, PROTOCOL_26_X, SpawnPosition1710S2C,
};
use mchyper_proto::legacy_1_12_2::{
    ChatMessage112C2S, ChatMessage112S2C, Handshake112, JoinGame112S2C, KeepAlive112C2S,
    KeepAlive112S2C, LoginStart112C2S, LoginSuccess112S2C, PROTOCOL_1_12_2, PlayerPosLook112S2C,
    SetCompression112S2C, SpawnPosition112S2C,
};
use mchyper_proto::packets::{
    AcknowledgeFinishConfiguration, BlockUpdate, ChunkDataPacket, FinishConfiguration, Handshake,
    LoginAcknowledged, LoginStart, LoginSuccess, Packet, PingRequest, PongResponse,
    ProtocolVersion, SetCenterChunk, SetCompression, StatusRequest, StatusResponse,
    SynchronizePlayerPosition,
};
use mchyper_proto::vanilla_1_21_1::{
    AcknowledgeBlockChangeS2C, ChatCommandC2S, ChunkBatchFinishedS2C, ChunkBatchReceivedC2S,
    ChunkBatchStartS2C, ConfirmTeleportationC2S, GameEventS2C, PlayKeepAliveC2S, PlayKeepAliveS2C,
    PlayerActionC2S, RegistryDataS2C, SelectKnownPacksC2S, SelectKnownPacksS2C,
    SetDefaultSpawnPositionS2C, SetHeldItemS2C, SystemChatMessageS2C, UpdateTagsS2C,
    UseItemOnC2S, VanillaPlayLoginS2C,
};
use mchyper_proto::wire_1_20_1::{
    ChatCommand763C2S, FML3_HANDSHAKE_MARKER, Handshake763, KeepAlive763C2S, KeepAlive763S2C,
    LoginPlay763S2C, LoginStart763C2S, LoginSuccess763S2C, PROTOCOL_1_20_1, SetCompression763S2C,
    SetDefaultSpawnPosition763S2C, SynchronizePlayerPosition763S2C, SystemChat763S2C,
    validate_named_nbt,
};
use mchyper_server::vanilla_session::{
    BREAK_BLOCK_STATE, PLACE_BLOCK_STATE, VanillaSessionConfig, VanillaSessionServer,
};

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

    fn read_typed_skipping_recipes<P: Packet>(&mut self) -> P {
        loop {
            let frame = self.read_raw();
            if frame.packet_id == mchyper_proto::recipe_1_21_1::UpdateRecipes1211S2C::ID {
                let recipes =
                    mchyper_proto::recipe_1_21_1::UpdateRecipes1211S2C::decode(&frame.payload)
                        .expect("decode JAR-ingested UpdateRecipes1211S2C");
                assert!(!recipes.recipes.is_empty());
                continue;
            }
            assert_eq!(frame.packet_id, P::ID, "packet id mismatch");
            break P::decode(&frame.payload).expect("decode typed packet");
        }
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

fn join_1_7_10_fml_client(addr: SocketAddr, username: &str) -> WireClient {
    let mut client = WireClient::connect(addr);
    client.send(&Handshake1710 {
        protocol_version: PROTOCOL_1_7_10,
        server_address: format!("127.0.0.1{FML_HANDSHAKE_MARKER}"),
        server_port: addr.port(),
        next_state: 2,
    });
    client.send(&LoginStart1710C2S {
        username: username.to_owned(),
    });

    // Protocol 5 has no SetCompression packet; LoginSuccess arrives uncompressed.
    let login_ok: LoginSuccess1710S2C = client.read_typed();
    assert_eq!(login_ok.username, username);
    assert!(
        login_ok.uuid_dashed.contains('-'),
        "1.7.10 LoginSuccess UUID must be dashed: {}",
        login_ok.uuid_dashed
    );

    let join: JoinGame1710S2C = client.read_typed();
    assert!(join.entity_id > 0);
    assert_eq!(join.dimension, 0);

    let spawn: SpawnPosition1710S2C = client.read_typed();
    assert_eq!(spawn.y, 80);

    let keep_alive: KeepAlive1710 = client.read_typed();
    client.send(&KeepAlive1710 { id: keep_alive.id });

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

fn join_26_x_modern_client(
    addr: SocketAddr,
    protocol_version: i32,
    chunk_count: usize,
    username: &str,
    uuid: [u8; 16],
) -> WireClient {
    let mut client = WireClient::connect(addr);
    client.send(&Handshake26x {
        protocol_version,
        server_address: "127.0.0.1".to_owned(),
        server_port: addr.port(),
        next_state: 2,
    });
    client.send(&LoginStart26xC2S {
        username: username.to_owned(),
        uuid,
    });
    let compression: SetCompression = client.read_typed();
    assert_eq!(compression.threshold, 256);
    client.threshold = Some(compression.threshold);

    let login_success: LoginSuccess26xS2C = client.read_typed();
    assert_eq!(login_success.username, username);
    assert_eq!(login_success.uuid, uuid);
    assert_eq!(login_success.properties_count, 0);
    client.send(&LoginAcknowledged);

    let _known_packs_s2c: SelectKnownPacksS2C = client.read_typed();
    client.send(&ClientInfo26xC2S {
        locale: "en_us".to_owned(),
        view_distance: 12,
        chat_mode: 0,
        chat_colors: true,
        skin_parts: 0x7F,
        main_hand: 1,
        text_filtering: false,
        allow_server_listings: true,
        particle_status: 0,
    });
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
fn five_eras_1_7_10_through_26_x_simultaneous_same_port() {
    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig::default())
        .expect("start 5-era VanillaSessionServer");
    let addr = server.addr();
    let chunk_count = server.chunk_packets().len();

    // 1.7.10 Status JSON protocol 5 + ping/pong.
    {
        let mut status_1710 = WireClient::connect(addr);
        status_1710.send(&Handshake1710 {
            protocol_version: PROTOCOL_1_7_10,
            server_address: format!("127.0.0.1{FML_HANDSHAKE_MARKER}"),
            server_port: addr.port(),
            next_state: 1,
        });
        status_1710.send(&StatusRequest);
        let status: StatusResponse = status_1710.read_typed();
        let JsonVal::Object(root) = JsonParser::parse(&status.json).expect("valid 1.7.10 JSON")
        else {
            panic!("1.7.10 status must be JSON object");
        };
        let Some(JsonVal::Object(version)) = root.get("version") else {
            panic!("missing 1.7.10 version object");
        };
        assert_eq!(version.get("name"), Some(&JsonVal::Str("1.7.10".to_owned())));
        assert_eq!(version.get("protocol"), Some(&JsonVal::Num(5)));
        let Some(JsonVal::Object(modinfo)) = root.get("modinfo") else {
            panic!("missing 1.7.10 modinfo object");
        };
        assert_eq!(modinfo.get("type"), Some(&JsonVal::Str("FML".to_owned())));

        status_1710.send(&PingRequest {
            payload: 0x1710_0000_CAFE_BABEu64.cast_signed(),
        });
        let pong: PongResponse = status_1710.read_typed();
        assert_eq!(pong.payload, 0x1710_0000_CAFE_BABEu64.cast_signed());
    }

    // A modern ping discovers 1.21.1. Echoing 775 disables the Horizon adapter.
    {
        let mut status_26x = WireClient::connect(addr);
        status_26x.send(&Handshake26x {
            protocol_version: PROTOCOL_26_X,
            server_address: "127.0.0.1".to_owned(),
            server_port: addr.port(),
            next_state: 1,
        });
        status_26x.send(&StatusRequest);
        let status: StatusResponse = status_26x.read_typed();
        let JsonVal::Object(root) = JsonParser::parse(&status.json).expect("valid 26.x JSON")
        else {
            panic!("26.x status must be JSON object");
        };
        let Some(JsonVal::Object(version)) = root.get("version") else {
            panic!("missing 26.x version object");
        };
        assert_eq!(version.get("protocol"), Some(&JsonVal::Num(767)));
        assert_eq!(root.get("enforcesSecureChat"), Some(&JsonVal::Bool(false)));

        status_26x.send(&PingRequest {
            payload: 0x2601_0000_1234_5678,
        });
        let pong: PongResponse = status_26x.read_typed();
        assert_eq!(pong.payload, 0x2601_0000_1234_5678);
    }

    // Join all 5 eras simultaneously on the exact same TCP port.
    let mut client_1_7_10 = join_1_7_10_fml_client(addr, "RetroFml1710");
    let mut client_1_12_2 = join_1_12_2_fml_client(addr, "LegacyAlex");
    let mut client_1_20_1 = join_1_20_1_fml3_client(addr, "Forge1201Riley");
    let mut client_1_21_1 =
        join_1_21_1_desktop_client(addr, chunk_count, "ModernSteve", [11u8; 16]);
    let mut client_26_x =
        join_26_x_modern_client(addr, PROTOCOL_26_X, chunk_count, "Future26xAda", [26u8; 16]);

    wait_until("all five era players online", || {
        server.online_players() == 5
    });

    client_1_7_10.send(&ChatMessage1710C2S {
        message: "/tps".to_owned(),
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
    client_26_x.send(&ChatCommandC2S {
        command: "tps".to_owned(),
    });

    let reply_1_7_10: ChatMessage1710S2C = client_1_7_10.read_typed();
    assert!(
        reply_1_7_10.json_data.contains("MC Hyper /tps"),
        "1.7.10 /tps failed: {}",
        reply_1_7_10.json_data
    );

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

    let reply_1_21_1: SystemChatMessageS2C = client_1_21_1.read_typed_skipping_recipes();
    let reply_1_21_1_text = String::from_utf8_lossy(&reply_1_21_1.content_nbt);
    assert!(
        reply_1_21_1_text.contains("MC Hyper /tps"),
        "1.21.1 /tps failed: {reply_1_21_1_text}"
    );

    let reply_26_x: SystemChatMessageS2C = client_26_x.read_typed_skipping_recipes();
    let reply_26_x_text = String::from_utf8_lossy(&reply_26_x.content_nbt);
    assert!(
        reply_26_x_text.contains("MC Hyper /tps"),
        "26.x /tps failed: {reply_26_x_text}"
    );

    assert_eq!(server.joins_1_7_10(), 1);
    assert_eq!(server.legacy_1_12_2_joins(), 1);
    assert_eq!(server.joins_1_20_1(), 1);
    assert_eq!(server.joins_26_x(), 1);
    assert!(server.pings_26_x() >= 1);
    assert_eq!(server.online_players(), 5);
    assert!(server.chat_commands() >= 5);

    drop(client_1_7_10);
    drop(client_1_12_2);
    drop(client_1_20_1);
    drop(client_1_21_1);
    drop(client_26_x);
    server.shutdown();
}

#[test]
fn block_place_and_break_drives_real_incremental_lighting_telemetry() {
    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig::default())
        .expect("start VanillaSessionServer");
    let addr = server.addr();
    let chunk_count = server.chunk_packets().len();

    assert_eq!(server.lighting_updates(), 0);
    let mut client =
        join_1_21_1_desktop_client(addr, chunk_count, "LightBuilder", [44u8; 16]);

    // Target (5, 100, 5) is inside loaded spawn chunk (0, 0), above terrain surface (<= 96).
    let target = WireBlockPos::new(5, 100, 5);
    client.send(&UseItemOnC2S {
        hand: 0,
        location: target,
        face: 1,
        cursor_x: 0.5,
        cursor_y: 1.0,
        cursor_z: 0.5,
        inside_block: false,
        sequence: 10,
    });
    let ack_place: AcknowledgeBlockChangeS2C = client.read_typed();
    assert_eq!(ack_place.sequence, 10);
    let update_place: BlockUpdate = client.read_typed();
    assert_eq!(update_place.pos, target);
    assert_eq!(update_place.block_state_id, PLACE_BLOCK_STATE);

    assert_eq!(
        server.lighting_updates(),
        1,
        "placing stone in a loaded chunk must run incremental lighting"
    );

    client.send(&PlayerActionC2S {
        status: 2,
        location: target,
        face: 1,
        sequence: 11,
    });
    let ack_break: AcknowledgeBlockChangeS2C = client.read_typed();
    assert_eq!(ack_break.sequence, 11);
    let update_break: BlockUpdate = client.read_typed();
    assert_eq!(update_break.pos, target);
    assert_eq!(update_break.block_state_id, BREAK_BLOCK_STATE);

    assert!(
        server.lighting_updates() >= 2,
        "place + break in loaded chunk must drive >= 2 lighting updates, got {}",
        server.lighting_updates()
    );

    let snap = server.telemetry_snapshot(4);
    assert!(
        snap.subsystem_avg_us.lighting_us > 0,
        "telemetry snapshot must report non-zero lighting_us, got {:?}",
        snap.subsystem_avg_us
    );

    client.send(&ChatCommandC2S {
        command: "profiler".to_owned(),
    });
    let profiler_pkt: SystemChatMessageS2C = client.read_typed();
    let profiler_text = String::from_utf8_lossy(&profiler_pkt.content_nbt);
    assert!(
        profiler_text.contains("lighting_us="),
        "/profiler output must expose lighting_us: {profiler_text}"
    );
    let lighting_val: u64 = profiler_text
        .split("lighting_us=")
        .nth(1)
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|num| num.parse::<u64>().ok())
        .unwrap_or(0);
    assert!(
        lighting_val > 0,
        "/profiler lighting_us must be > 0 after live lighting updates: {profiler_text}"
    );

    drop(client);
    server.shutdown();
}
