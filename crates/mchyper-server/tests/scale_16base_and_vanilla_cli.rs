//! End-to-end proofs for the playable `--serve --vanilla` session
//! (status ping + procedural-world join) and the 1->4->8->16 base
//! scaling sweep.

use std::io::Write as _;
use std::net::TcpStream;
use std::time::Duration;

use mchyper_proto::codec::{
    BlockPos as WireBlockPos, DEFAULT_MAX_PACKET_BYTES, RawFrame, encode_compressed_frame,
    encode_frame, read_compressed_frame_from, read_frame_from,
};
use mchyper_proto::packets::{
    AcknowledgeFinishConfiguration, BlockUpdate, ChunkDataPacket, FinishConfiguration, Handshake,
    LoginAcknowledged, LoginStart, LoginSuccess, Packet, PingRequest, PongResponse,
    ProtocolVersion, SetCenterChunk, SetCompression, StatusRequest, StatusResponse,
    SynchronizePlayerPosition,
};
use mchyper_proto::vanilla_1_21_1::{
    AcknowledgeBlockChangeS2C, ChatCommandC2S, PROTOCOL_1_21_1, PlayerActionC2S, RegistryDataS2C,
    SelectKnownPacksC2S, SelectKnownPacksS2C, SystemChatMessageS2C, UpdateTagsS2C, UseItemOnC2S,
    VanillaPlayLoginS2C,
};
use mchyper_server::chaos_bench::run_scaling_sweep;
use mchyper_server::vanilla_session::VanillaSessionServer;

struct Client {
    stream: TcpStream,
    threshold: Option<i32>,
}

impl Client {
    fn connect(addr: std::net::SocketAddr) -> Self {
        let stream = TcpStream::connect(addr).expect("connect client");
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .expect("read timeout");
        stream
            .set_write_timeout(Some(Duration::from_secs(10)))
            .expect("write timeout");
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
}

#[test]
fn vanilla_session_status_ping_and_procedural_world_join() {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let world_dir =
        std::env::temp_dir().join(format!("mchyper-wave10d-{}-{nanos}", std::process::id()));
    let server =
        VanillaSessionServer::start_with_world(&world_dir).expect("start vanilla world server");
    let addr = server.addr();
    let chunk_count = server.chunk_packets().len();
    assert!(
        chunk_count > 1,
        "procedural world must stream multiple spawn chunks, got {chunk_count}"
    );
    assert_eq!(
        (server.chunk_packet().chunk_x, server.chunk_packet().chunk_z),
        (0, 0),
        "center chunk first"
    );

    // Client 1: Server List Status Ping (protocol 767).
    let mut status_client = Client::connect(addr);
    status_client.send(&Handshake {
        protocol_version: ProtocolVersion::V1_21_1.get(),
        server_addr: "127.0.0.1".to_owned(),
        server_port: addr.port(),
        next_state: 1,
    });
    assert_eq!(PROTOCOL_1_21_1, 767);
    status_client.send(&StatusRequest);
    let status: StatusResponse = status_client.read_typed();
    assert!(
        status.json.contains("\"name\":\"1.21.1\""),
        "status version name: {}",
        status.json
    );
    assert!(
        status.json.contains("\"protocol\":767"),
        "status protocol: {}",
        status.json
    );
    assert!(
        status.json.contains("\"max\":20"),
        "status max players: {}",
        status.json
    );
    assert!(
        status.json.contains("\"online\":"),
        "status online field: {}",
        status.json
    );
    assert!(
        status.json.contains("MC Hyper pure-Rust zero-JVM 1.21.1"),
        "status description: {}",
        status.json
    );
    let ping_payload: i64 = -4_611_686_018_427_387_904;
    status_client.send(&PingRequest {
        payload: ping_payload,
    });
    let pong: PongResponse = status_client.read_typed();
    assert_eq!(pong.payload, ping_payload, "pong must echo ping payload");
    println!(
        "vanilla status ping: json={} pong={}",
        status.json, pong.payload
    );
    drop(status_client);

    // Client 2: full Login -> Config -> Play over procedural terrain.
    let mut client = Client::connect(addr);
    client.send(&Handshake {
        protocol_version: ProtocolVersion::V1_21_1.get(),
        server_addr: "127.0.0.1".to_owned(),
        server_port: addr.port(),
        next_state: 2,
    });
    let uuid = [7u8; 16];
    client.send(&LoginStart {
        name: "ScaleTester".to_owned(),
        uuid,
    });
    let compression: SetCompression = client.read_typed();
    assert_eq!(compression.threshold, 256);
    client.threshold = Some(compression.threshold);
    let success: LoginSuccess = client.read_typed();
    assert_eq!(success.username, "ScaleTester");
    client.send(&LoginAcknowledged);

    let packs: SelectKnownPacksS2C = client.read_typed();
    assert!(!packs.packs.is_empty(), "known packs offered");
    client.send(&SelectKnownPacksC2S { packs: packs.packs });
    let mut registry_ids = Vec::new();
    for _ in 0..5 {
        let registry: RegistryDataS2C = client.read_typed();
        assert!(!registry.entries.is_empty(), "registry entries nonempty");
        for entry in &registry.entries {
            assert!(
                entry
                    .nbt_data
                    .as_ref()
                    .is_some_and(|nbt| nbt.first() == Some(&10)),
                "entry {} carries anonymous NBT",
                entry.id
            );
        }
        registry_ids.push(registry.registry_id);
    }
    registry_ids.sort();
    assert_eq!(
        registry_ids,
        vec![
            "minecraft:damage_type",
            "minecraft:dimension_type",
            "minecraft:painting_variant",
            "minecraft:wolf_variant",
            "minecraft:worldgen/biome",
        ]
    );
    let tags: UpdateTagsS2C = client.read_typed();
    assert!(!tags.registries.is_empty(), "update tags");
    let _finish: FinishConfiguration = client.read_typed();
    client.send(&AcknowledgeFinishConfiguration);

    let login: VanillaPlayLoginS2C = client.read_typed();
    assert_ne!(login.entity_id, 0);
    assert_eq!(login.dimension_name, "minecraft:overworld");
    let center: SetCenterChunk = client.read_typed();
    assert_eq!((center.chunk_x, center.chunk_z), (0, 0));
    let mut seen_center = false;
    for _ in 0..chunk_count {
        let chunk: ChunkDataPacket = client.read_typed();
        assert!(
            !chunk.section_data.is_empty(),
            "chunk ({},{}) section data",
            chunk.chunk_x,
            chunk.chunk_z
        );
        if (chunk.chunk_x, chunk.chunk_z) == (0, 0) {
            seen_center = true;
        }
    }
    assert!(seen_center, "spawn center chunk streamed");
    let sync: SynchronizePlayerPosition = client.read_typed();
    assert_eq!(sync.y, 64.0);
    assert_eq!(server.online_players(), 1, "one player in play");

    // Break, place, /tps round-trips.
    let pos = WireBlockPos::new(3, 64, 3);
    client.send(&PlayerActionC2S {
        status: 2,
        location: pos,
        face: 1,
        sequence: 11,
    });
    let ack: AcknowledgeBlockChangeS2C = client.read_typed();
    assert_eq!(ack.sequence, 11);
    let update: BlockUpdate = client.read_typed();
    assert_eq!((update.pos, update.block_state_id), (pos, 0));
    assert_eq!(server.block_state(pos), Some(0));

    client.send(&UseItemOnC2S {
        hand: 0,
        location: pos,
        face: 1,
        cursor_x: 0.5,
        cursor_y: 0.5,
        cursor_z: 0.5,
        inside_block: false,
        sequence: 12,
    });
    let ack: AcknowledgeBlockChangeS2C = client.read_typed();
    assert_eq!(ack.sequence, 12);
    let update: BlockUpdate = client.read_typed();
    assert_eq!((update.pos, update.block_state_id), (pos, 1));
    assert_eq!(server.block_state(pos), Some(1));
    assert_eq!(server.block_changes(), 2);

    client.send(&ChatCommandC2S {
        command: "tps".to_owned(),
    });
    let chat: SystemChatMessageS2C = client.read_typed();
    assert!(
        chat.content_nbt.windows(3).any(|w| w == b"tps"),
        "system chat replies to /tps"
    );
    assert_eq!(server.chat_commands(), 1);

    println!(
        "vanilla procedural join e2e: chunks={chunk_count} online={} block_changes={} chat_commands={}",
        server.online_players(),
        server.block_changes(),
        server.chat_commands()
    );
    drop(client);
    server.shutdown();
    std::fs::remove_dir_all(&world_dir).expect("remove temp world dir");
}

#[test]
fn scaling_sweep_1_4_8_16_bases_exact_parity() {
    let sweep = run_scaling_sweep(&[1, 4, 8, 16], 40);
    assert_eq!(sweep.len(), 4);
    println!(
        "bases | pipes | slots | machines | entities | unopt_p50_us | mchyper_p50_us | speedup_x | parity"
    );
    for comparison in &sweep {
        println!(
            "{} | {} | {} | {} | {} | {} | {} | {:.2} | {}",
            comparison.bases,
            comparison.unopt.total_pipes,
            comparison.unopt.total_drawer_slots,
            comparison.unopt.total_machines,
            comparison.unopt.total_entities,
            comparison.unopt_p50_us,
            comparison.mchyper_p50_us,
            comparison.p50_speedup_x,
            if comparison.parity_exact {
                "EXACT"
            } else {
                "MISMATCH"
            }
        );
        assert!(
            comparison.parity_exact,
            "parity at {} bases",
            comparison.bases
        );
        assert_eq!(comparison.dupes, 0, "dupes at {} bases", comparison.bases);
        assert_eq!(comparison.losses, 0, "losses at {} bases", comparison.bases);
        assert_eq!(
            comparison.unopt_final_items, comparison.initial_items,
            "unopt conservation at {} bases",
            comparison.bases
        );
        assert_eq!(
            comparison.mchyper_final_items, comparison.initial_items,
            "mchyper conservation at {} bases",
            comparison.bases
        );
        assert!(comparison.initial_items > 0, "initial items nonzero");
        assert_eq!(
            comparison.unopt.items_transferred, comparison.mchyper.items_transferred,
            "transferred parity at {} bases",
            comparison.bases
        );
        assert_eq!(
            comparison.unopt.links_transferred, comparison.mchyper.links_transferred,
            "link parity at {} bases",
            comparison.bases
        );
    }
    assert_eq!(
        sweep.iter().map(|c| c.bases).collect::<Vec<_>>(),
        vec![1, 4, 8, 16]
    );
    // Shape at the extremes: single base is clean, 16 bases matches brief.
    assert_eq!(sweep[0].unopt.total_pipes, 200);
    assert_eq!(sweep[0].unopt.total_drawer_slots, 2048);
    assert_eq!(sweep[0].unopt.total_machines, 16);
    assert_eq!(sweep[0].unopt.total_entities, 40);
    assert_eq!(sweep[0].unopt.total_links, 4);
    assert_eq!(sweep[3].unopt.total_pipes, 3200);
    assert_eq!(sweep[3].unopt.total_drawer_slots, 32768);
    assert_eq!(sweep[3].unopt.total_machines, 256);
    assert_eq!(sweep[3].unopt.total_entities, 640);
    assert_eq!(sweep[3].unopt.total_links, 64);
}
