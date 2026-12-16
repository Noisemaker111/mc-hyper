//! Live 1.21.1 TCP end-to-end proof for zero-JVM `TickTelemetry` wired
//! into `/tps`, `/profiler`, and `/spark` chat commands on `VanillaSessionServer`.

use std::io::Write as _;
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use mchyper_core::ChunkPos;
use mchyper_core::telemetry::TickSample;
use mchyper_proto::codec::{
    BlockPos as WireBlockPos, DEFAULT_MAX_PACKET_BYTES, RawFrame, encode_compressed_frame,
    encode_frame, read_compressed_frame_from, read_frame_from,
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
use mchyper_server::vanilla_session::{VanillaSessionConfig, VanillaSessionServer};

struct TelemetryClient {
    stream: TcpStream,
    threshold: Option<i32>,
}

impl TelemetryClient {
    fn connect_and_join(addr: SocketAddr, chunk_count: usize, username: &str, uuid: [u8; 16]) -> Self {
        let stream = TcpStream::connect(addr).expect("connect telemetry client");
        stream
            .set_read_timeout(Some(Duration::from_secs(15)))
            .expect("read timeout");
        stream
            .set_write_timeout(Some(Duration::from_secs(15)))
            .expect("write timeout");
        stream.set_nodelay(true).expect("set nodelay");

        let mut client = Self {
            stream,
            threshold: None,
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

    fn read_typed<P: Packet>(&mut self) -> P {
        let frame = self.read_raw();
        assert_eq!(frame.packet_id, P::ID, "packet id mismatch");
        P::decode(&frame.payload).expect("decode packet")
    }

    fn send_command(&mut self, command: &str) -> String {
        self.send(&ChatCommandC2S {
            command: command.to_owned(),
        });
        let chat: SystemChatMessageS2C = self.read_typed();
        String::from_utf8_lossy(&chat.content_nbt).into_owned()
    }
}

#[test]
fn live_tps_profiler_spark_and_degraded_tps_over_tcp() {
    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig::default())
        .expect("start vanilla session server");

    // Boot recorded an initial sample in the 100-tick ring buffer.
    let boot_snap = server.telemetry_snapshot(4);
    assert!(
        boot_snap.window_ticks >= 1,
        "boot must record initial tick sample"
    );

    // Feed 50 deterministic TickSamples with distinct subsystem timings.
    for tick in 1..=50u64 {
        server.record_tick_sample(TickSample {
            tick,
            total_us: 10_000,
            world_islands_us: 4_200,
            native_mods_us: 2_600,
            network_us: 1_800,
            lighting_us: 500,
            save_flush_us: 900,
        });
    }

    // Feed 4 base chunk hot-spots; Base 2 (8, -4) is deliberately hottest at 9_200 us.
    server.record_chunk_hotspot(ChunkPos::new(0, 0), 1_400, 4, 2);
    server.record_chunk_hotspot(ChunkPos::new(8, -4), 9_200, 64, 18);
    server.record_chunk_hotspot(ChunkPos::new(-3, 7), 3_100, 12, 5);
    server.record_chunk_hotspot(ChunkPos::new(12, 12), 650, 2, 1);

    let snap = server.telemetry_snapshot(3);
    assert_eq!(snap.top_hotspots.len(), 3);
    assert_eq!(snap.top_hotspots[0].chunk, ChunkPos::new(8, -4));
    assert_eq!(snap.top_hotspots[0].total_us, 9_200);
    assert_eq!(snap.top_hotspots[1].chunk, ChunkPos::new(-3, 7));
    assert_eq!(snap.top_hotspots[2].chunk, ChunkPos::new(0, 0));

    let chunk_count = server.chunk_packets().len();
    let mut client =
        TelemetryClient::connect_and_join(server.addr(), chunk_count, "ProfilerOp", [22u8; 16]);

    // 1. /tps returns backwards-compatible "tps" + live TPS: 20.00 + MSPT + hottest chunk (8,-4).
    let tps_reply = client.send_command("tps");
    assert!(
        tps_reply.contains("tps"),
        "/tps reply must preserve backwards-compatible 'tps': {tps_reply}"
    );
    assert!(
        tps_reply.contains("TPS: 20.00"),
        "/tps reply must report live 20.00 TPS: {tps_reply}"
    );
    assert!(
        tps_reply.contains("MSPT"),
        "/tps reply must report MSPT percentiles: {tps_reply}"
    );
    assert!(
        tps_reply.contains("(8,-4)"),
        "/tps reply must report hottest chunk (8,-4): {tps_reply}"
    );

    // 2. /profiler and /spark return exact subsystem breakdown and rank (8,-4) #1.
    let expected_subsystems = format!(
        "subsystems(islands={}us mods={}us net={}us save={}us)",
        snap.subsystem_avg_us.world_islands_us,
        snap.subsystem_avg_us.native_mods_us,
        snap.subsystem_avg_us.network_us,
        snap.subsystem_avg_us.save_flush_us,
    );
    for cmd in ["profiler", "spark"] {
        let reply = client.send_command(cmd);
        assert!(
            reply.contains("MC Hyper profiler: tps=20.00"),
            "/{cmd} must report live TPS: {reply}"
        );
        assert!(
            reply.contains(&expected_subsystems),
            "/{cmd} must include exact subsystem breakdown '{expected_subsystems}': {reply}"
        );
        let idx_top = reply
            .find("(8,-4) 9200us")
            .unwrap_or_else(|| panic!("/{cmd} missing #1 chunk (8,-4) 9200us: {reply}"));
        let idx_second = reply
            .find("(-3,7) 3100us")
            .unwrap_or_else(|| panic!("/{cmd} missing #2 chunk (-3,7) 3100us: {reply}"));
        let idx_third = reply
            .find("(0,0) 1400us")
            .unwrap_or_else(|| panic!("/{cmd} missing #3 chunk (0,0) 1400us: {reply}"));
        assert!(
            idx_top < idx_second && idx_second < idx_third,
            "/{cmd} must rank (8,-4) #1, (-3,7) #2, (0,0) #3: {reply}"
        );
        assert!(
            !reply.contains("(12,12)"),
            "/{cmd} top_chunks must truncate to top 3: {reply}"
        );
    }

    // 3. Feed 100 degraded 100 ms ticks -> live TPS drops accurately to 10.00.
    for tick in 51..=150u64 {
        server.record_tick_sample(TickSample {
            tick,
            total_us: 100_000,
            world_islands_us: 60_000,
            native_mods_us: 25_000,
            network_us: 8_000,
            lighting_us: 2_000,
            save_flush_us: 5_000,
        });
    }

    let degraded_tps_reply = client.send_command("tps");
    assert!(
        degraded_tps_reply.contains("TPS: 10.00"),
        "degraded 100 ms ticks must drop live TPS to 10.00: {degraded_tps_reply}"
    );
    assert!(
        degraded_tps_reply.contains("p50=100.00"),
        "degraded 100 ms ticks must report p50=100.00 MSPT: {degraded_tps_reply}"
    );

    let degraded_profiler = client.send_command("profiler");
    assert!(
        degraded_profiler.contains("tps=10.00 p50=100.00ms p95=100.00ms"),
        "degraded /profiler must report 10.00 TPS and 100.00ms MSPT: {degraded_profiler}"
    );
    assert!(
        degraded_profiler.contains("subsystems(islands=60000us mods=25000us net=8000us save=5000us)"),
        "degraded /profiler must report exact 100ms subsystem breakdown: {degraded_profiler}"
    );

    println!(
        "live telemetry chat e2e:\n  tps_healthy={tps_reply}\n  profiler_degraded={degraded_profiler}"
    );
    drop(client);
    server.shutdown();
}

#[test]
fn live_block_interactions_record_chunk_hotspots_and_ticks() {
    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig::default())
        .expect("start vanilla session server");
    let initial_ticks = server.telemetry_snapshot(4).window_ticks;
    let chunk_count = server.chunk_packets().len();
    let mut client =
        TelemetryClient::connect_and_join(server.addr(), chunk_count, "Builder", [23u8; 16]);

    // Place and break a block in chunk (4, -2) (block coords x=66, z=-25).
    let target = WireBlockPos::new(66, 65, -25);
    client.send(&UseItemOnC2S {
        hand: 0,
        location: target,
        face: 1,
        cursor_x: 0.5,
        cursor_y: 1.0,
        cursor_z: 0.5,
        inside_block: false,
        sequence: 1,
    });
    let _: AcknowledgeBlockChangeS2C = client.read_typed();
    let _: BlockUpdate = client.read_typed();

    client.send(&PlayerActionC2S {
        status: 2,
        location: target,
        face: 1,
        sequence: 2,
    });
    let _: AcknowledgeBlockChangeS2C = client.read_typed();
    let _: BlockUpdate = client.read_typed();

    let snap = server.telemetry_snapshot(4);
    assert!(
        snap.window_ticks >= initial_ticks + 2,
        "block place/break must record live tick samples (before={initial_ticks}, after={})",
        snap.window_ticks
    );
    assert!(
        snap.top_hotspots
            .iter()
            .any(|h| h.chunk == ChunkPos::new(4, -2) && h.samples >= 2 && h.total_us >= 2),
        "block place/break must record chunk hotspot for (4, -2): {:?}",
        snap.top_hotspots
    );

    let profiler_reply = client.send_command("profiler");
    assert!(
        profiler_reply.contains("(4,-2)"),
        "live /profiler must surface active chunk (4,-2): {profiler_reply}"
    );

    drop(client);
    server.shutdown();
}
