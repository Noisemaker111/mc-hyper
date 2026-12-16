//! End-to-end proofs for the flagship 4-Base Hooked-Up Chaos
//! Benchmark (exact conservation + parity + speedup) and the exact
//! Vanilla 1.21.1 (protocol 767) client session over live TCP.

use std::io::Write as _;
use std::net::TcpStream;
use std::time::Duration;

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
    AcknowledgeBlockChangeS2C, ChatCommandC2S, PlayerActionC2S, PROTOCOL_1_21_1, RegistryDataS2C,
    SelectKnownPacksC2S, SelectKnownPacksS2C, SystemChatMessageS2C, UpdateTagsS2C, UseItemOnC2S,
    VanillaPlayLoginS2C,
};
use mchyper_server::chaos_bench::{ChaosConfig, format_showcase, run_chaos_comparison};
use mchyper_server::vanilla_session::VanillaSessionServer;

#[test]
fn four_base_hooked_up_chaos_parity_and_speedup() {
    let comparison = run_chaos_comparison(&ChaosConfig::default());
    let table = format_showcase(&comparison);
    println!("{table}");

    let unopt = &comparison.unopt;
    let mchyper = &comparison.mchyper;

    // Shape: 4 bases x (200 pipes, 64x32 drawer slots, 16 machines, 40
    // entities), 16 cross-base links.
    assert_eq!(unopt.total_pipes, 800, "pipes: {table}");
    assert_eq!(unopt.total_drawer_slots, 8192, "slots: {table}");
    assert_eq!(unopt.total_machines, 64, "machines: {table}");
    assert_eq!(unopt.total_entities, 160, "entities: {table}");
    assert_eq!(unopt.total_links, 16, "links: {table}");
    assert_eq!(unopt.live_entities, 160, "live entities: {table}");

    // 100% item conservation in both runs: zero dupes, zero losses.
    assert!(comparison.initial_items > 0, "initial: {table}");
    assert_eq!(
        comparison.unopt_final_items, comparison.initial_items,
        "unopt conservation: {table}"
    );
    assert_eq!(
        comparison.mchyper_final_items, comparison.initial_items,
        "mchyper conservation: {table}"
    );
    assert_eq!(comparison.dupes, 0, "dupes: {table}");
    assert_eq!(comparison.losses, 0, "losses: {table}");
    assert_eq!(
        comparison.total_items_conserved, comparison.initial_items,
        "conserved: {table}"
    );

    // Exact parity on every outcome counter.
    assert!(comparison.parity_exact, "parity: {table}");
    assert_eq!(
        unopt.items_transferred, mchyper.items_transferred,
        "transferred parity: {table}"
    );
    assert_eq!(
        unopt.items_crafted, mchyper.items_crafted,
        "crafted parity: {table}"
    );
    assert_eq!(
        unopt.links_transferred, mchyper.links_transferred,
        "links parity: {table}"
    );
    assert!(
        unopt.items_transferred > 0,
        "chaos must actually move items: {table}"
    );
    assert!(
        unopt.items_crafted > 0,
        "chaos must actually craft items: {table}"
    );
    assert!(
        unopt.links_transferred > 0,
        "chaos must actually move items cross-base: {table}"
    );

    // Optimized-execution speedup on the median tick.
    assert!(
        comparison.mchyper_p50_us < comparison.unopt_p50_us,
        "expected optimized p50 speedup: {table}"
    );
    assert!(comparison.p50_speedup_x > 1.0, "p50 speedup_x: {table}");
}

struct VanillaClient {
    stream: TcpStream,
    threshold: Option<i32>,
}

impl VanillaClient {
    fn connect(addr: std::net::SocketAddr) -> Self {
        let stream = TcpStream::connect(addr).expect("connect vanilla client");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("read timeout");
        stream
            .set_write_timeout(Some(Duration::from_secs(5)))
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
            Some(thr) => read_compressed_frame_from(&mut self.stream, thr, DEFAULT_MAX_PACKET_BYTES)
                .expect("read compressed frame"),
            None => read_frame_from(&mut self.stream, DEFAULT_MAX_PACKET_BYTES)
                .expect("read frame"),
        }
    }

    fn read_typed<P: Packet>(&mut self) -> P {
        let frame = self.read_raw();
        assert_eq!(frame.packet_id, P::ID, "packet id mismatch");
        P::decode(&frame.payload).expect("decode packet")
    }
}

#[test]
fn vanilla_1_21_1_full_configuration_and_gameplay_e2e() {
    let server = VanillaSessionServer::start().expect("start vanilla session server");
    let addr = server.addr();
    let mut client = VanillaClient::connect(addr);

    // Handshaking -> Login (protocol 767), then SetCompression(256).
    client.send(&Handshake {
        protocol_version: ProtocolVersion::V1_21_1.get(),
        server_addr: "127.0.0.1".to_owned(),
        server_port: 25565,
        next_state: 2,
    });
    assert_eq!(PROTOCOL_1_21_1, 767);
    let uuid = [9u8; 16];
    client.send(&LoginStart {
        name: "ChaosTester".to_owned(),
        uuid,
    });
    let compression: SetCompression = client.read_typed();
    assert_eq!(compression.threshold, 256);
    client.threshold = Some(compression.threshold);

    let success: LoginSuccess = client.read_typed();
    assert_eq!(success.uuid, uuid);
    assert_eq!(success.username, "ChaosTester");
    client.send(&LoginAcknowledged);

    // Configuration: KnownPacks -> all 5 registries -> UpdateTags.
    let packs: SelectKnownPacksS2C = client.read_typed();
    assert!(!packs.packs.is_empty(), "known packs must be offered");
    assert_eq!(packs.packs[0].namespace, "minecraft");
    client.send(&SelectKnownPacksC2S { packs: packs.packs });

    let mut registry_ids = Vec::new();
    for _ in 0..5 {
        let registry: RegistryDataS2C = client.read_typed();
        assert!(!registry.entries.is_empty(), "registry {} entries", registry.registry_id);
        for entry in &registry.entries {
            assert!(
                entry.nbt_data.as_ref().is_some_and(|nbt| nbt.first() == Some(&10)),
                "entry {} must carry anonymous NBT",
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
    assert!(!tags.registries.is_empty(), "update tags registries");
    let _finish: FinishConfiguration = client.read_typed();
    client.send(&AcknowledgeFinishConfiguration);

    // Play: exact VanillaPlayLogin + chunk burst.
    let login: VanillaPlayLoginS2C = client.read_typed();
    assert_ne!(login.entity_id, 0);
    assert_eq!(login.dimension_name, "minecraft:overworld");
    assert_eq!(login.dimension_names, vec!["minecraft:overworld".to_owned()]);
    let _: SetCenterChunk = client.read_typed();
    let chunk: ChunkDataPacket = client.read_typed();
    assert_eq!((chunk.chunk_x, chunk.chunk_z), (0, 0));
    assert!(!chunk.section_data.is_empty(), "chunk section data");
    let sync: SynchronizePlayerPosition = client.read_typed();
    assert_eq!(sync.y, 64.0);

    // Gameplay: break a block (PlayerAction status 2 -> air state 0).
    let pos = WireBlockPos::new(5, 64, 5);
    client.send(&PlayerActionC2S {
        status: 2,
        location: pos,
        face: 1,
        sequence: 7,
    });
    let ack: AcknowledgeBlockChangeS2C = client.read_typed();
    assert_eq!(ack.sequence, 7);
    let update: BlockUpdate = client.read_typed();
    assert_eq!(update.pos, pos);
    assert_eq!(update.block_state_id, 0, "break must set air (state 0)");
    assert_eq!(server.block_state(pos), Some(0), "server recorded break");

    // Gameplay: place a block (UseItemOn -> stone state 1).
    client.send(&UseItemOnC2S {
        hand: 0,
        location: pos,
        face: 1,
        cursor_x: 0.5,
        cursor_y: 0.5,
        cursor_z: 0.5,
        inside_block: false,
        sequence: 8,
    });
    let ack: AcknowledgeBlockChangeS2C = client.read_typed();
    assert_eq!(ack.sequence, 8);
    let update: BlockUpdate = client.read_typed();
    assert_eq!(update.pos, pos);
    assert_eq!(update.block_state_id, 1, "place must set stone (state 1)");
    assert_eq!(server.block_state(pos), Some(1), "server recorded place");
    assert_eq!(server.block_changes(), 2);

    // Gameplay: chat command -> SystemChatMessage reply mentioning it.
    client.send(&ChatCommandC2S {
        command: "tps".to_owned(),
    });
    let chat: SystemChatMessageS2C = client.read_typed();
    assert!(
        chat.content_nbt.windows(3).any(|w| w == b"tps"),
        "system chat must echo the tps command: {:?}",
        String::from_utf8_lossy(&chat.content_nbt)
    );
    assert!(!chat.overlay);
    assert_eq!(server.chat_commands(), 1);

    println!(
        "vanilla 1.21.1 e2e: protocol=767 registries={} login_entity={} \
         chunk_sections={} block_changes={} chat_commands={}",
        registry_ids.len(),
        login.entity_id,
        chunk.section_data.len(),
        server.block_changes(),
        server.chat_commands(),
    );
    server.shutdown();
}
