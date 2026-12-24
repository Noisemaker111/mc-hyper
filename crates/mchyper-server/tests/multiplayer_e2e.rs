//! Two-player concurrent live TCP proofs: Player A and Player B are
//! connected simultaneously over independent sockets, keep-alives are
//! answered on both, and a block placed by either player is broadcast
//! live (`BlockUpdate` 0x09) to BOTH clients. Covered uncompressed
//! (via `HeadlessClient`) and over threshold-compressed streaming
//! connections (`start_with_streaming`, threshold 256).

use std::io::Write as _;
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use mchyper_core::BlockPos;
use mchyper_proto::codec::{
    BlockPos as WireBlockPos, DEFAULT_MAX_PACKET_BYTES, encode_compressed_frame, encode_frame,
    read_compressed_frame_from, read_frame_from,
};
use mchyper_proto::loopback::HeadlessClient;
use mchyper_proto::packets::{
    AcknowledgeFinishConfiguration, BlockUpdate, ChunkDataPacket, ClientInformation,
    FinishConfiguration, Handshake, KeepAliveClientbound, KeepAliveServerbound, LoginAcknowledged,
    LoginStart, LoginSuccess, Packet, PlayLogin, ProtocolVersion, SetBlockAction, SetCenterChunk,
    SetCompression, SynchronizePlayerPosition,
};
use mchyper_server::layouts_1_21_1;
use mchyper_server::server::{HyperServer, ServerConfig, StreamConfig};
use mchyper_server::world_store::WorldStore;

const THRESHOLD: i32 = 256;
const STONE_POS: (i32, i32, i32) = (10, 64, -5);
const COBBLE_POS: (i32, i32, i32) = (-4, 70, 22);

fn temp_world_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!(
        "mchyper-multiplayer-e2e-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(dir.join("region")).expect("create temp region dir");
    dir
}

fn wait_until<F>(what: &str, mut condition: F)
where
    F: FnMut() -> bool,
{
    // 15s safety bound: parallel cargo builds on the build host can starve
    // server threads well past tighter wall-clock budgets.
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        if condition() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for {what}");
}

fn block_state_by_name(name: &str) -> i32 {
    layouts_1_21_1::DEFAULT_BLOCK_STATES
        .iter()
        .find(|&&(block_name, _)| block_name == name)
        .map_or_else(
            || panic!("{name} missing from DEFAULT_BLOCK_STATES"),
            |&(_, id)| i32::try_from(id).expect("block state id fits i32"),
        )
}

fn client_info() -> ClientInformation {
    ClientInformation {
        locale: "en_US".to_string(),
        view_distance: 10,
        chat_mode: 0,
        chat_colors: true,
        skin_parts: 0x7F,
        main_hand: 1,
    }
}

fn wire(pos: (i32, i32, i32)) -> WireBlockPos {
    WireBlockPos::new(pos.0, pos.1, pos.2)
}

#[test]
fn two_players_live_block_broadcast_uncompressed() {
    let started = Instant::now();
    let world_dir = temp_world_dir("plain");
    let stone = block_state_by_name("minecraft:stone");
    let cobble = block_state_by_name("minecraft:cobblestone");
    assert_eq!(stone, 1, "stone default state id");
    assert_eq!(cobble, 14, "cobblestone default state id");

    let server = HyperServer::start(ServerConfig {
        bind_addr: "127.0.0.1:0".to_string(),
        world_dir: Some(world_dir.clone()),
        ..ServerConfig::default()
    })
    .expect("start multiplayer server");
    let addr = server.addr();

    // Player A and Player B connected SIMULTANEOUSLY over two
    // independent TCP sockets, keep-alive answered on both.
    let mut player_a = HeadlessClient::connect(addr).expect("connect Player A");
    let login_a = player_a
        .connect_play("Builder_A", [17u8; 16], client_info())
        .expect("Player A connect_play");
    let ka_a = player_a
        .expect_keep_alive_and_reply()
        .expect("Player A keep-alive");

    let mut player_b = HeadlessClient::connect(addr).expect("connect Player B");
    let login_b = player_b
        .connect_play("Observer_B", [18u8; 16], client_info())
        .expect("Player B connect_play");
    let ka_b = player_b
        .expect_keep_alive_and_reply()
        .expect("Player B keep-alive");
    assert_ne!(ka_a, 0);
    assert_ne!(ka_b, 0);

    wait_until("both players spawned", || {
        let snap = server.state_snapshot();
        snap.players.len() == 2 && snap.live_entities == 2
    });
    let snap = server.state_snapshot();
    assert_eq!(snap.players.len(), 2);
    assert_eq!(snap.live_entities, 2);
    assert_ne!(
        login_a.entity_id, login_b.entity_id,
        "players must have distinct wire entity ids"
    );
    let snap_a = server
        .player_snapshot("Builder_A")
        .expect("Player A snapshot");
    let snap_b = server
        .player_snapshot("Observer_B")
        .expect("Player B snapshot");
    assert_eq!(snap_a.wire_entity_id, login_a.entity_id);
    assert_eq!(snap_b.wire_entity_id, login_b.entity_id);
    assert_ne!(snap_a.wire_entity_id, snap_b.wire_entity_id);
    // Keep-alive acks are applied on each connection thread, so poll
    // briefly rather than asserting the instant the client replies.
    wait_until("both keep-alives acked", || {
        server
            .player_snapshot("Builder_A")
            .is_some_and(|p| p.keep_alive_acked)
            && server
                .player_snapshot("Observer_B")
                .is_some_and(|p| p.keep_alive_acked)
    });
    let snap_a = server
        .player_snapshot("Builder_A")
        .expect("Player A snapshot");
    let snap_b = server
        .player_snapshot("Observer_B")
        .expect("Player B snapshot");
    assert!(
        snap_a.keep_alive_acked && snap_b.keep_alive_acked,
        "both keep-alives must be acked: A={} B={}",
        snap_a.keep_alive_acked,
        snap_b.keep_alive_acked
    );

    // Player A moves, then places stone; BOTH clients receive it live.
    player_a
        .move_to(12.5, 65.0, -8.25, true)
        .expect("Player A move");
    wait_until("Player A position applied", || {
        server
            .player_snapshot("Builder_A")
            .is_some_and(|p| p.position == [12.5, 65.0, -8.25] && p.on_ground)
    });

    player_a
        .request_block_update(wire(STONE_POS), stone)
        .expect("Player A place stone");
    let echoed_a = player_a
        .expect_block_update()
        .expect("Player A block update");
    let echoed_b = player_b
        .expect_block_update()
        .expect("Player B block update");
    for echoed in [echoed_a, echoed_b] {
        assert_eq!(echoed.pos, wire(STONE_POS));
        assert_eq!(echoed.block_state_id, 1);
    }
    assert_eq!(
        server.get_block(BlockPos::new(10, 64, -5)),
        Some(stone),
        "stone must be recorded in the world overlay"
    );

    // Player B places cobblestone; BOTH clients receive that live too.
    player_b
        .request_block_update(wire(COBBLE_POS), cobble)
        .expect("Player B place cobblestone");
    let echoed_b2 = player_b
        .expect_block_update()
        .expect("Player B block update");
    let echoed_a2 = player_a
        .expect_block_update()
        .expect("Player A block update");
    for echoed in [echoed_a2, echoed_b2] {
        assert_eq!(echoed.pos, wire(COBBLE_POS));
        assert_eq!(echoed.block_state_id, 14);
    }
    assert_eq!(
        server.get_block(BlockPos::new(-4, 70, 22)),
        Some(cobble),
        "cobblestone must be recorded in the world overlay"
    );

    // 2 placements x 2 recipients each = 4 broadcast deliveries.
    // Invariant (race fix): the counter is incremented BEFORE any
    // BlockUpdate bytes flush, so a client that already received its
    // packet can never observe a stale lower count here.
    assert_eq!(server.broadcast_count(), 4);
    assert_eq!(server.state_snapshot().total_broadcasts_sent, 4);

    // Player A disconnects cleanly; Player B stays alive and Player A
    // is despawned from the entity table.
    player_a.disconnect();
    wait_until("Player A despawned, Player B alive", || {
        let snap = server.state_snapshot();
        snap.players.len() == 1
            && snap.live_entities == 1
            && server.player_snapshot("Builder_A").is_none()
            && server.player_snapshot("Observer_B").is_some()
    });
    player_b.disconnect();
    wait_until("all players despawned", || {
        let snap = server.state_snapshot();
        snap.players.is_empty() && snap.live_entities == 0
    });

    let receipt = server.save_world().expect("save world");
    assert_eq!(receipt.overrides, 2);
    let broadcasts = server.broadcast_count();
    server.shutdown();

    // Both blocks persisted through save -> reopen.
    let store = WorldStore::open(&world_dir).expect("reopen world store");
    assert_eq!(store.get_block(BlockPos::new(10, 64, -5)), Some(stone));
    assert_eq!(store.get_block(BlockPos::new(-4, 70, 22)), Some(cobble));

    let elapsed = started.elapsed();
    eprintln!(
        "two_players_live_block_broadcast_uncompressed: players=2 broadcasts={broadcasts} \
         stone=({},{} ,{}) state=1 cobble=({},{} ,{}) state=14 elapsed={elapsed:?} elapsed_ms={}",
        STONE_POS.0,
        STONE_POS.1,
        STONE_POS.2,
        COBBLE_POS.0,
        COBBLE_POS.1,
        COBBLE_POS.2,
        elapsed.as_millis(),
    );
    assert!(
        elapsed < Duration::from_secs(30),
        "uncompressed multiplayer E2E too slow: elapsed_ms={}",
        elapsed.as_millis()
    );
    let removed = std::fs::remove_dir_all(&world_dir);
    assert!(removed.is_ok(), "cleanup temp world failed");
}

/// Minimal threshold-compressed client (mirrors the framing used by
/// the chunk-streaming proofs) driving one compressed Play session.
struct CompressedClient {
    stream: TcpStream,
    threshold: Option<i32>,
    wire_entity_id: i32,
}

impl CompressedClient {
    fn connect_play(addr: SocketAddr, username: &str, uuid: [u8; 16]) -> Self {
        let stream = TcpStream::connect(addr).expect("connect compressed client");
        stream
            .set_read_timeout(Some(Duration::from_secs(15)))
            .expect("read timeout");
        stream
            .set_write_timeout(Some(Duration::from_secs(15)))
            .expect("write timeout");
        stream.set_nodelay(true).expect("nodelay");
        let mut client = Self {
            stream,
            threshold: None,
            wire_entity_id: 0,
        };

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

        // SetCompression arrives plain; switch framing right after it.
        let (id, payload) = client.read_raw();
        assert_eq!(
            id,
            SetCompression::ID,
            "first login packet must be SetCompression"
        );
        let compression = SetCompression::decode(&payload).expect("decode SetCompression");
        assert_eq!(compression.threshold, THRESHOLD);
        client.threshold = Some(compression.threshold);

        let success: LoginSuccess = client.read_typed();
        assert_eq!(success.username, username);
        assert_eq!(success.uuid, uuid);

        client.send(&LoginAcknowledged);
        client.send(&client_info());
        let finish: FinishConfiguration = client.read_typed();
        assert_eq!(finish, FinishConfiguration);
        client.send(&AcknowledgeFinishConfiguration);

        // Streaming burst until (and answering) the keep-alive.
        let mut saw_play_login = false;
        loop {
            let (id, payload) = client.read_raw();
            if id == PlayLogin::ID {
                let login = PlayLogin::decode(&payload).expect("decode PlayLogin");
                assert_ne!(login.entity_id, 0);
                client.wire_entity_id = login.entity_id;
                saw_play_login = true;
            } else if id == SetCenterChunk::ID {
                let _center = SetCenterChunk::decode(&payload).expect("decode SetCenterChunk");
            } else if id == ChunkDataPacket::ID {
                let packet = ChunkDataPacket::decode(&payload).expect("decode ChunkDataPacket");
                assert!(!packet.section_data.is_empty());
            } else if id == SynchronizePlayerPosition::ID {
                let _sync = SynchronizePlayerPosition::decode(&payload)
                    .expect("decode SynchronizePlayerPosition");
            } else if id == KeepAliveClientbound::ID {
                let keep_alive = KeepAliveClientbound::decode(&payload).expect("decode KeepAlive");
                client.send(&KeepAliveServerbound { id: keep_alive.id });
                break;
            } else {
                panic!("unexpected packet id {id:#04X} during compressed login burst");
            }
        }
        assert!(saw_play_login, "PlayLogin must be received");
        client
    }

    fn send<P: Packet>(&mut self, packet: &P) {
        let frame = match self.threshold {
            Some(thr) => encode_compressed_frame(P::ID, &packet.encode(), thr)
                .expect("encode compressed packet"),
            None => encode_frame(P::ID, &packet.encode()),
        };
        self.stream.write_all(&frame).expect("send packet");
        self.stream.flush().expect("flush packet");
    }

    fn read_raw(&mut self) -> (i32, Vec<u8>) {
        let frame = match self.threshold {
            Some(thr) => {
                read_compressed_frame_from(&mut self.stream, thr, DEFAULT_MAX_PACKET_BYTES)
                    .expect("read compressed frame")
            }
            None => read_frame_from(&mut self.stream, DEFAULT_MAX_PACKET_BYTES)
                .expect("read plain frame"),
        };
        (frame.packet_id, frame.payload)
    }

    fn read_typed<P: Packet>(&mut self) -> P {
        let (id, payload) = self.read_raw();
        assert_eq!(id, P::ID, "packet id must match expected type");
        P::decode(&payload).expect("decode packet")
    }

    fn place_block(&mut self, pos: WireBlockPos, block_state_id: i32) {
        self.send(&SetBlockAction {
            pos,
            block_state_id,
        });
    }

    fn expect_block_update(&mut self) -> BlockUpdate {
        self.read_typed::<BlockUpdate>()
    }

    fn disconnect(&mut self) {
        if self.stream.shutdown(Shutdown::Both).is_err() {
            // Socket will fully close on drop; server despawns on EOF.
        }
    }
}

#[test]
fn two_players_compressed_streaming_broadcast() {
    let started = Instant::now();
    let world_dir = temp_world_dir("compressed");
    let stone = block_state_by_name("minecraft:stone");
    let cobble = block_state_by_name("minecraft:cobblestone");
    assert_eq!(stone, 1);
    assert_eq!(cobble, 14);

    let stream_cfg = StreamConfig {
        compression_threshold: THRESHOLD,
        chunk_radius: 1,
    };
    let server = HyperServer::start_with_streaming(
        ServerConfig {
            bind_addr: "127.0.0.1:0".to_string(),
            world_dir: Some(world_dir.clone()),
            ..ServerConfig::default()
        },
        stream_cfg,
    )
    .expect("start compressed streaming server");
    assert_eq!(server.stream_config(), Some(stream_cfg));
    let addr = server.addr();

    // Both players live simultaneously over compressed connections.
    let mut player_a = CompressedClient::connect_play(addr, "Builder_A", [21u8; 16]);
    let mut player_b = CompressedClient::connect_play(addr, "Observer_B", [22u8; 16]);
    assert_ne!(player_a.wire_entity_id, 0);
    assert_ne!(player_b.wire_entity_id, 0);
    assert_ne!(
        player_a.wire_entity_id, player_b.wire_entity_id,
        "compressed players must have distinct wire entity ids"
    );

    wait_until("both compressed players spawned", || {
        let snap = server.state_snapshot();
        snap.players.len() == 2 && snap.live_entities == 2
    });
    wait_until("both compressed keep-alives acked", || {
        server
            .player_snapshot("Builder_A")
            .is_some_and(|p| p.keep_alive_acked && p.wire_entity_id == player_a.wire_entity_id)
            && server
                .player_snapshot("Observer_B")
                .is_some_and(|p| p.keep_alive_acked && p.wire_entity_id == player_b.wire_entity_id)
    });

    // Player A places stone over compressed framing; BOTH receive it.
    player_a.place_block(wire(STONE_POS), stone);
    for echoed in [
        player_a.expect_block_update(),
        player_b.expect_block_update(),
    ] {
        assert_eq!(echoed.pos, wire(STONE_POS));
        assert_eq!(echoed.block_state_id, 1);
    }

    // Player B places cobblestone; BOTH receive it over compression.
    player_b.place_block(wire(COBBLE_POS), cobble);
    for echoed in [
        player_b.expect_block_update(),
        player_a.expect_block_update(),
    ] {
        assert_eq!(echoed.pos, wire(COBBLE_POS));
        assert_eq!(echoed.block_state_id, 14);
    }

    assert_eq!(server.broadcast_count(), 4);
    assert_eq!(server.state_snapshot().total_broadcasts_sent, 4);
    assert_eq!(server.get_block(BlockPos::new(10, 64, -5)), Some(stone));
    assert_eq!(server.get_block(BlockPos::new(-4, 70, 22)), Some(cobble));

    player_a.disconnect();
    wait_until("compressed Player A despawned, Player B alive", || {
        let snap = server.state_snapshot();
        snap.players.len() == 1
            && snap.live_entities == 1
            && server.player_snapshot("Builder_A").is_none()
            && server.player_snapshot("Observer_B").is_some()
    });
    player_b.disconnect();
    wait_until("compressed players despawned", || {
        let snap = server.state_snapshot();
        snap.players.is_empty() && snap.live_entities == 0
    });

    let receipt = server.save_world().expect("save compressed world");
    assert_eq!(receipt.overrides, 2);
    let broadcasts = server.broadcast_count();
    server.shutdown();

    let store = WorldStore::open(&world_dir).expect("reopen compressed world store");
    assert_eq!(store.get_block(BlockPos::new(10, 64, -5)), Some(stone));
    assert_eq!(store.get_block(BlockPos::new(-4, 70, 22)), Some(cobble));

    let elapsed = started.elapsed();
    eprintln!(
        "two_players_compressed_streaming_broadcast: players=2 broadcasts={broadcasts} \
         threshold={THRESHOLD} elapsed={elapsed:?} elapsed_ms={}",
        elapsed.as_millis()
    );
    assert!(
        elapsed < Duration::from_secs(30),
        "compressed multiplayer E2E too slow: elapsed_ms={}",
        elapsed.as_millis()
    );
    let removed = std::fs::remove_dir_all(&world_dir);
    assert!(removed.is_ok(), "cleanup temp compressed world failed");
}
