//! Phase 32 Wave 32D end-to-end proofs:
//! 1. Live 20-TPS `EntityWorldSim` (F9 spatial grid + F10 exponential backoff)
//!    inside `VanillaSessionServer` boxing 20 trapped mobs in a stone pen,
//!    verifying F10 skips (`total_f10_skips > 0`, `total_moves == 0`) via
//!    `/entities`, breaking the pen wall over real 1.21.1 TCP `PlayerActionC2S`
//!    to wake all mobs immediately, and verifying `total_moves > 0` + updated
//!    `/entities` + `/profiler` telemetry.
//! 2. Multi-era `/entities` command across 1.12.2 (`ChatMessage112C2S`) and
//!    1.20.1 (`ChatCommand763C2S`), plus `UseItemOnC2S` TCP block placement
//!    updating `EntityWorldSim::set_obstacle(..., true)`.

use std::io::Write as _;
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use mchyper_proto::codec::{
    BlockPos as WireBlockPos, DEFAULT_MAX_PACKET_BYTES, RawFrame, encode_compressed_frame,
    encode_frame, read_compressed_frame_from, read_frame_from,
};
use mchyper_proto::interaction_1_21_1::HAND_MAIN;
use mchyper_proto::legacy_1_12_2::{
    ChatMessage112C2S, ChatMessage112S2C, Handshake112, JoinGame112S2C, KeepAlive112C2S,
    KeepAlive112S2C, LoginStart112C2S, LoginSuccess112S2C, PROTOCOL_1_12_2, PlayerPosLook112S2C,
    SetCompression112S2C, SpawnPosition112S2C,
};
use mchyper_proto::packets::{
    AcknowledgeFinishConfiguration, BlockUpdate, ChunkDataPacket, FinishConfiguration, Handshake,
    LoginAcknowledged, LoginStart, LoginSuccess, Packet, ProtocolVersion, SetCenterChunk,
    SetCompression, SynchronizePlayerPosition,
};
use mchyper_proto::vanilla_1_21_1::{
    AcknowledgeBlockChangeS2C, ChatCommandC2S, ChunkBatchFinishedS2C, ChunkBatchStartS2C,
    GameEventS2C, PlayKeepAliveS2C, PlayerActionC2S, RegistryDataS2C, SelectKnownPacksC2S,
    SelectKnownPacksS2C, SetDefaultSpawnPositionS2C, SetHeldItemS2C, SystemChatMessageS2C,
    UpdateTagsS2C, UseItemOnC2S, VanillaPlayLoginS2C,
};
use mchyper_proto::wire_1_20_1::{
    ChatCommand763C2S, FML3_HANDSHAKE_MARKER, Handshake763, KeepAlive763C2S, KeepAlive763S2C,
    LoginPlay763S2C, LoginStart763C2S, LoginSuccess763S2C, PROTOCOL_1_20_1, SetCompression763S2C,
    SetDefaultSpawnPosition763S2C, SynchronizePlayerPosition763S2C, SystemChat763S2C,
};
use mchyper_server::vanilla_session::{VanillaSessionConfig, VanillaSessionServer};
use mchyper_world::entity_sim::EntityKind;

struct WireClient {
    stream: TcpStream,
    threshold: Option<i32>,
}

impl WireClient {
    fn connect(addr: SocketAddr) -> Self {
        let stream = TcpStream::connect(addr).expect("connect TCP client");
        stream
            .set_read_timeout(Some(Duration::from_secs(15)))
            .expect("read timeout");
        stream
            .set_write_timeout(Some(Duration::from_secs(15)))
            .expect("write timeout");
        stream.set_nodelay(true).expect("set nodelay");
        Self {
            stream,
            threshold: None,
        }
    }

    fn connect_1_21_1(addr: SocketAddr, chunk_count: usize, username: &str, uuid: [u8; 16]) -> Self {
        let mut client = Self::connect(addr);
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
        client.threshold = Some(compression.threshold);
        let _login_success: LoginSuccess = client.read_typed();
        client.send(&LoginAcknowledged);

        let packs: SelectKnownPacksS2C = client.read_typed();
        client.send(&SelectKnownPacksC2S { packs: packs.packs });
        for _ in 0..11 {
            let _: RegistryDataS2C = client.read_typed();
        }
        let _: UpdateTagsS2C = client.read_typed();
        let _: FinishConfiguration = client.read_typed();
        client.send(&AcknowledgeFinishConfiguration);

        let _: VanillaPlayLoginS2C = client.read_typed();
        let _: SetDefaultSpawnPositionS2C = client.read_typed();
        let _: SetHeldItemS2C = client.read_typed();
        let _: GameEventS2C = client.read_typed();
        let _: SetCenterChunk = client.read_typed();
        let _: ChunkBatchStartS2C = client.read_typed();
        for _ in 0..chunk_count {
            let _: ChunkDataPacket = client.read_typed();
        }
        let _: ChunkBatchFinishedS2C = client.read_typed();
        let _: SynchronizePlayerPosition = client.read_typed();
        let _: PlayKeepAliveS2C = client.read_typed();
        client
    }

    fn connect_1_12_2(addr: SocketAddr, username: &str) -> Self {
        let mut client = Self::connect(addr);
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
        client.threshold = Some(comp.threshold);
        let _: LoginSuccess112S2C = client.read_typed();
        let _: JoinGame112S2C = client.read_typed();
        let _: SpawnPosition112S2C = client.read_typed();
        let _: PlayerPosLook112S2C = client.read_typed();
        let ka: KeepAlive112S2C = client.read_typed();
        client.send(&KeepAlive112C2S { id: ka.id });
        client
    }

    fn connect_1_20_1(addr: SocketAddr, username: &str) -> Self {
        let mut client = Self::connect(addr);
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
        client.threshold = Some(comp.threshold);
        let _: LoginSuccess763S2C = client.read_typed();
        let _: LoginPlay763S2C = client.read_typed();
        let _: SetDefaultSpawnPosition763S2C = client.read_typed();
        let _: SynchronizePlayerPosition763S2C = client.read_typed();
        let ka: KeepAlive763S2C = client.read_typed();
        client.send(&KeepAlive763C2S { id: ka.id });
        client
    }

    fn send<P: Packet>(&mut self, packet: &P) {
        let frame = match self.threshold {
            Some(thr) => {
                encode_compressed_frame(P::ID, &packet.encode(), thr).expect("encode compressed")
            }
            None => encode_frame(P::ID, &packet.encode()),
        };
        self.stream.write_all(&frame).expect("send packet");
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

    fn read_until_packet<P: Packet>(&mut self, what: &str) -> P {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            let frame = self.read_raw();
            if frame.packet_id == P::ID {
                return P::decode(&frame.payload).unwrap_or_else(|e| {
                    panic!("decode {what} (id=0x{:02x}): {e:?}", P::ID);
                });
            }
        }
        panic!("timed out waiting for {what}");
    }

    fn read_typed<P: Packet>(&mut self) -> P {
        self.read_until_packet::<P>(std::any::type_name::<P>())
    }

    fn send_command_1_21_1(&mut self, command: &str) -> String {
        self.send(&ChatCommandC2S {
            command: command.to_owned(),
        });
        let chat: SystemChatMessageS2C = self.read_until_packet("SystemChatMessageS2C");
        String::from_utf8_lossy(&chat.content_nbt).into_owned()
    }
}

fn wait_until(what: &str, timeout: Duration, mut cond: impl FnMut() -> bool) {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if cond() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out waiting for {what}");
}

fn parse_u64_field(text: &str, key: &str) -> Option<u64> {
    let start = text.find(key)? + key.len();
    let digits: String = text[start..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

#[test]
fn live_20tps_trapped_mobs_f10_backoff_then_tcp_wall_break_wakes_them() {
    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig {
        live_tick_interval_ms: Some(5),
        ..VanillaSessionConfig::default()
    })
    .expect("start VanillaSessionServer with live ticker");

    // Box 20 mobs at (2, 64, 2) inside a closed stone pen with goal outside at x=12, z=2.
    server.set_sim_obstacle(3, 64, 2, true);
    server.set_sim_obstacle(1, 64, 2, true);
    server.set_sim_obstacle(2, 64, 3, true);
    server.set_sim_obstacle(2, 64, 1, true);
    for _ in 0..20 {
        server.spawn_sim_entity(EntityKind::Villager, 2, 64, 2, 12, 2);
    }

    let start_ticks = server.live_ticks_executed();
    wait_until("live_ticks_executed >= 25", Duration::from_secs(5), || {
        server.live_ticks_executed() >= start_ticks.saturating_add(25).max(25)
    });

    let (alive, total_moves, total_f10_skips) = server.entity_sim_stats();
    assert_eq!(alive, 20, "expected 20 alive entities");
    assert_eq!(
        total_moves, 0,
        "trapped entities must not move while boxed in (skips={total_f10_skips})"
    );
    assert!(
        total_f10_skips > 0,
        "expected F10 backoff skips > 0 while trapped"
    );

    let chunk_count = server.chunk_packets().len();
    let mut client =
        WireClient::connect_1_21_1(server.addr(), chunk_count, "FarmAdmin", [31u8; 16]);

    let entities_before = client.send_command_1_21_1("entities");
    assert!(
        entities_before.contains("MC Hyper /entities: alive=20"),
        "unexpected /entities reply before break: {entities_before}"
    );
    let before_skips =
        parse_u64_field(&entities_before, "f10_skips=").expect("f10_skips= in /entities");
    assert!(
        before_skips > 0,
        "expected non-zero f10_skips= in /entities reply: {entities_before}"
    );
    assert_eq!(
        parse_u64_field(&entities_before, "moved="),
        Some(0),
        "expected moved=0 before wall break: {entities_before}"
    );

    let profiler_reply = client.send_command_1_21_1("profiler");
    assert!(
        profiler_reply.contains("entities(alive=20 "),
        "expected /profiler to include live entity stats when entities are present: {profiler_reply}"
    );

    // Break the east pen wall block (3, 64, 2) over real 1.21.1 TCP PlayerActionC2S!
    client.send(&PlayerActionC2S {
        status: 2,
        location: WireBlockPos::new(3, 64, 2),
        face: 1,
        sequence: 1,
    });
    let ack: AcknowledgeBlockChangeS2C = client.read_typed();
    assert_eq!(ack.sequence, 1);
    let update: BlockUpdate = client.read_typed();
    assert_eq!(update.pos, WireBlockPos::new(3, 64, 2));
    assert_eq!(update.block_state_id, 0);

    // Wait briefly (~80ms budget, up to 1s safe bound) for mobs to wake immediately and walk.
    wait_until("trapped mobs wake and move after TCP wall break", Duration::from_millis(800), || {
        server.entity_sim_stats().1 > 0
    });
    std::thread::sleep(Duration::from_millis(80));

    let (alive_after, moves_after, _) = server.entity_sim_stats();
    assert_eq!(alive_after, 20);
    assert!(
        moves_after > 0,
        "expected mobs to move toward goal after breaking wall"
    );

    let entities_after = client.send_command_1_21_1("entities");
    assert!(
        entities_after.contains("MC Hyper /entities: alive=20"),
        "unexpected /entities reply after break: {entities_after}"
    );
    let moved_reported =
        parse_u64_field(&entities_after, "moved=").expect("moved= in /entities after break");
    assert!(
        moved_reported > 0,
        "expected updated moved>0 in /entities after break: {entities_after}"
    );

    server.shutdown();
}

#[test]
fn entities_command_works_across_1_12_2_and_1_20_1_and_tcp_place_blocks_path() {
    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig {
        live_tick_interval_ms: Some(5),
        ..VanillaSessionConfig::default()
    })
    .expect("start VanillaSessionServer");

    // Pre-build 3 sides of a pen at (20, 64, 20), leaving east (21, 64, 20) open initially,
    // then place (21, 64, 20) via real TCP UseItemOnC2S BEFORE spawning the trapped mob.
    server.set_sim_obstacle(19, 64, 20, true);
    server.set_sim_obstacle(20, 64, 19, true);
    server.set_sim_obstacle(20, 64, 21, true);

    let chunk_count = server.chunk_packets().len();
    let mut c_1_21_1 =
        WireClient::connect_1_21_1(server.addr(), chunk_count, "Builder21", [32u8; 16]);
    let mut c_1_20_1 = WireClient::connect_1_20_1(server.addr(), "Inspector20");
    let mut c_1_12_2 = WireClient::connect_1_12_2(server.addr(), "Inspector12");

    // Place the east wall block (21, 64, 20) over TCP via UseItemOnC2S.
    c_1_21_1.send(&UseItemOnC2S {
        hand: HAND_MAIN,
        location: WireBlockPos::new(21, 64, 20),
        face: 1,
        cursor_x: 0.5,
        cursor_y: 0.5,
        cursor_z: 0.5,
        inside_block: false,
        sequence: 7,
    });
    let ack: AcknowledgeBlockChangeS2C = c_1_21_1.read_typed();
    assert_eq!(ack.sequence, 7);
    let update: BlockUpdate = c_1_21_1.read_typed();
    assert_eq!(update.pos, WireBlockPos::new(21, 64, 20));
    assert_eq!(update.block_state_id, 1);

    server.spawn_sim_entity(EntityKind::Hostile, 20, 64, 20, 30, 20);
    let start_ticks = server.live_ticks_executed();
    wait_until("20 ticks with placed wall", Duration::from_secs(5), || {
        server.live_ticks_executed() >= start_ticks + 20
    });

    let (alive, moves, skips) = server.entity_sim_stats();
    assert_eq!(alive, 1);
    assert_eq!(
        moves, 0,
        "TCP UseItemOnC2S wall placement must trap entity at (20,64,20)"
    );
    assert!(skips > 0, "trapped entity must trigger F10 skips");

    c_1_20_1.send(&ChatCommand763C2S {
        command: "entities".to_owned(),
        timestamp: 1_700_000_000_500,
        salt: 1,
    });
    let reply_20: SystemChat763S2C = c_1_20_1.read_typed();
    assert!(
        reply_20.json_content.contains("MC Hyper /entities: alive=1"),
        "1.20.1 /entities reply mismatch: {}",
        reply_20.json_content
    );

    c_1_12_2.send(&ChatMessage112C2S {
        message: "/entities".to_owned(),
    });
    let reply_12: ChatMessage112S2C = c_1_12_2.read_typed();
    assert!(
        reply_12.json_data.contains("MC Hyper /entities: alive=1"),
        "1.12.2 /entities reply mismatch: {}",
        reply_12.json_data
    );

    server.shutdown();
}
