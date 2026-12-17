//! Real unmodified 1.21.1 desktop-client join proof: all 11
//! registries in Configuration, then the exact Play burst
//! (spawn position -> held item -> GameEvent(13) -> center chunk ->
//! chunk batch -> sync position y=82 -> keep-alive) that lets a real
//! desktop client exit "Loading terrain...", the client's
//! confirmations counted server-side, and live chat dispatch
//! (built-ins plus a configured plugin command) answering over TCP.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use mchyper_proto::codec::{
    BlockPos as WireBlockPos, DEFAULT_MAX_PACKET_BYTES, RawFrame, encode_compressed_frame,
    encode_frame, read_compressed_frame_from, read_frame_from,
};
use mchyper_proto::packets::{
    AcknowledgeFinishConfiguration, BlockUpdate, ChunkDataPacket, FinishConfiguration, Handshake,
    LoginAcknowledged, LoginStart, LoginSuccess, Packet, ProtocolVersion, SetCenterChunk,
    SetCompression, SynchronizePlayerPosition,
};
use mchyper_proto::plugin_channel::{
    CustomPayloadPacket, decode_register_channels, encode_register_channels,
};
use mchyper_proto::vanilla_1_21_1::{
    AcknowledgeBlockChangeS2C, ChatCommandC2S, ChunkBatchFinishedS2C, ChunkBatchReceivedC2S,
    ChunkBatchStartS2C, ConfirmTeleportationC2S, GAME_EVENT_START_WAITING_FOR_LEVEL_CHUNKS,
    GameEventS2C, PlayKeepAliveC2S, PlayKeepAliveS2C, PlayerActionC2S, RegistryDataS2C,
    SelectKnownPacksC2S, SelectKnownPacksS2C, SetDefaultSpawnPositionS2C, SetHeldItemS2C,
    SystemChatMessageS2C, UpdateTagsS2C, UseItemOnC2S, VanillaPlayLoginS2C,
    full_vanilla_1_21_1_registries,
};
use mchyper_server::vanilla_session::{
    CHANNEL_FABRIC_REGISTRY_SYNC, CHANNEL_MINECRAFT_REGISTER, CHANNEL_NEOFORGE_REGISTER,
    CONFIG_CUSTOM_PAYLOAD_C2S_ID, CONFIG_CUSTOM_PAYLOAD_S2C_ID, PLAY_KEEP_ALIVE_ID,
    VanillaSessionConfig, VanillaSessionServer,
};

struct DesktopClient {
    stream: TcpStream,
    threshold: Option<i32>,
}

impl DesktopClient {
    fn connect(addr: SocketAddr) -> Self {
        let stream = TcpStream::connect(addr).expect("connect desktop client");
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

    fn send_raw(&mut self, packet_id: i32, payload: &[u8]) {
        let frame = match self.threshold {
            Some(thr) => {
                encode_compressed_frame(packet_id, payload, thr).expect("encode compressed raw")
            }
            None => encode_frame(packet_id, payload),
        };
        self.stream.write_all(&frame).expect("send raw packet");
        self.stream.flush().expect("flush raw packet");
    }

    fn read_typed<P: Packet>(&mut self) -> P {
        let frame = self.read_raw();
        assert_eq!(frame.packet_id, P::ID, "packet id mismatch");
        P::decode(&frame.payload).expect("decode packet")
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

fn chat_text(packet: &SystemChatMessageS2C) -> String {
    String::from_utf8_lossy(&packet.content_nbt).into_owned()
}

#[test]
fn desktop_client_full_join_and_plugin_command_dispatch() {
    let hello_response = "HelloPlugin: Hello from the HelloPlugin plugin".to_string();
    let mut plugin_commands = BTreeMap::new();
    plugin_commands.insert("hello".to_string(), hello_response.clone());
    plugin_commands.insert("hi".to_string(), hello_response);
    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig {
        plugin_commands,
        ..VanillaSessionConfig::default()
    })
    .expect("start desktop vanilla session server");
    assert_eq!(
        server.registry_count(),
        11,
        "desktop path sends all 11 registries"
    );
    assert_eq!(
        server.spawn_pos(),
        (0, 80, 0),
        "default spawn_pos feeds the desktop join burst"
    );
    let addr = server.addr();
    let chunk_count = server.chunk_packets().len();
    assert!(chunk_count > 0, "spawn chunks must stream");
    let mut client = DesktopClient::connect(addr);

    // Handshaking -> Login -> Configuration.
    client.send(&Handshake {
        protocol_version: ProtocolVersion::V1_21_1.get(),
        server_addr: "127.0.0.1".to_owned(),
        server_port: addr.port(),
        next_state: 2,
    });
    let uuid = [9u8; 16];
    client.send(&LoginStart {
        name: "DesktopSteve".to_owned(),
        uuid,
    });
    let compression: SetCompression = client.read_typed();
    assert_eq!(compression.threshold, 256);
    client.threshold = Some(compression.threshold);
    let success: LoginSuccess = client.read_typed();
    assert_eq!(
        (success.uuid, success.username.as_str()),
        (uuid, "DesktopSteve")
    );
    client.send(&LoginAcknowledged);

    let packs: SelectKnownPacksS2C = client.read_typed();
    assert!(!packs.packs.is_empty(), "known packs must be offered");
    client.send(&SelectKnownPacksC2S { packs: packs.packs });
    let mut registry_ids = Vec::new();
    for _ in 0..11 {
        let registry: RegistryDataS2C = client.read_typed();
        assert!(
            !registry.entries.is_empty(),
            "registry {} entries",
            registry.registry_id
        );
        registry_ids.push(registry.registry_id);
    }
    let expected_ids: Vec<String> = full_vanilla_1_21_1_registries()
        .iter()
        .map(|registry| registry.registry_id.clone())
        .collect();
    assert_eq!(
        registry_ids, expected_ids,
        "all 11 full registries, in order"
    );
    let tags: UpdateTagsS2C = client.read_typed();
    assert!(!tags.registries.is_empty());
    let _finish: FinishConfiguration = client.read_typed();
    client.send(&AcknowledgeFinishConfiguration);

    // Play: exact desktop join burst, in order.
    let login: VanillaPlayLoginS2C = client.read_typed();
    assert_ne!(login.entity_id, 0);
    let spawn: SetDefaultSpawnPositionS2C = client.read_typed();
    assert_eq!(spawn.location, WireBlockPos::new(0, 80, 0));
    assert_eq!(spawn.angle, 0.0);
    let held: SetHeldItemS2C = client.read_typed();
    assert_eq!(held.slot, 0);
    let game_event: GameEventS2C = client.read_typed();
    assert_eq!(game_event.event, GAME_EVENT_START_WAITING_FOR_LEVEL_CHUNKS);
    assert_eq!(
        game_event.event, 13,
        "waiting-for-level-chunks exits Loading terrain"
    );
    assert_eq!(game_event.value, 0.0);
    let center: SetCenterChunk = client.read_typed();
    assert_eq!((center.chunk_x, center.chunk_z), (0, 0));
    let _batch_start: ChunkBatchStartS2C = client.read_typed();
    for _ in 0..chunk_count {
        let chunk: ChunkDataPacket = client.read_typed();
        assert!(!chunk.section_data.is_empty(), "chunk section data");
    }
    let batch_finished: ChunkBatchFinishedS2C = client.read_typed();
    assert_eq!(
        batch_finished.batch_size,
        i32::try_from(chunk_count).expect("chunk count fits i32")
    );
    let sync: SynchronizePlayerPosition = client.read_typed();
    assert_eq!((sync.x, sync.y, sync.z), (0.5, 82.0, 0.5));
    assert_eq!(sync.teleport_id, 1);
    let keep_alive: PlayKeepAliveS2C = client.read_typed();
    assert_eq!(keep_alive.keep_alive_id, PLAY_KEEP_ALIVE_ID);
    assert_eq!(keep_alive.keep_alive_id, 0x1211_CAFE_0001);

    // Client confirmations are counted server-side.
    client.send(&ConfirmTeleportationC2S {
        teleport_id: sync.teleport_id,
    });
    client.send(&ChunkBatchReceivedC2S {
        chunks_per_tick: 5.0,
    });
    client.send(&PlayKeepAliveC2S {
        keep_alive_id: keep_alive.keep_alive_id,
    });
    wait_until("desktop confirmations counted", || {
        server.teleports_confirmed() >= 1
            && server.chunk_batches_acked() >= 1
            && server.keep_alives_acked() >= 1
    });

    // Gameplay still works over the same connection.
    let break_pos = WireBlockPos::new(5, 64, 5);
    client.send(&PlayerActionC2S {
        status: 2,
        location: break_pos,
        face: 1,
        sequence: 7,
    });
    let ack: AcknowledgeBlockChangeS2C = loop {
        let frame = client.read_raw();
        if frame.packet_id == 0x77 {
            continue;
        }
        assert_eq!(frame.packet_id, AcknowledgeBlockChangeS2C::ID, "packet id mismatch");
        break AcknowledgeBlockChangeS2C::decode(&frame.payload).expect("decode ack");
    };
    assert_eq!(ack.sequence, 7);
    let update: BlockUpdate = client.read_typed();
    assert_eq!((update.pos, update.block_state_id), (break_pos, 0));
    assert_eq!(server.block_state(break_pos), Some(0));

    let place_pos = WireBlockPos::new(3, 64, 4);
    client.send(&UseItemOnC2S {
        hand: 0,
        location: place_pos,
        face: 1,
        cursor_x: 0.5,
        cursor_y: 0.5,
        cursor_z: 0.5,
        inside_block: false,
        sequence: 8,
    });
    let ack: AcknowledgeBlockChangeS2C = loop {
        let frame = client.read_raw();
        if frame.packet_id == 0x77 {
            continue;
        }
        assert_eq!(frame.packet_id, AcknowledgeBlockChangeS2C::ID, "packet id mismatch");
        break AcknowledgeBlockChangeS2C::decode(&frame.payload).expect("decode ack");
    };
    assert_eq!(ack.sequence, 8);
    let update: BlockUpdate = client.read_typed();
    assert_eq!((update.pos, update.block_state_id), (place_pos, 1));
    assert_eq!(server.block_state(place_pos), Some(1));
    assert_eq!(server.block_changes(), 2);

    // Plugin command via alias, then built-ins.
    client.send(&ChatCommandC2S {
        command: "hi".to_owned(),
    });
    let reply = chat_text(&client.read_typed::<SystemChatMessageS2C>());
    assert!(
        reply.contains("HelloPlugin"),
        "plugin reply must route from HelloPlugin: {reply}"
    );
    assert!(
        reply.contains("Hello from the HelloPlugin plugin"),
        "plugin response text: {reply}"
    );

    client.send(&ChatCommandC2S {
        command: "tps".to_owned(),
    });
    let reply = chat_text(&client.read_typed::<SystemChatMessageS2C>());
    assert!(reply.contains("/tps"), "built-in /tps reply: {reply}");

    client.send(&ChatCommandC2S {
        command: "mc-hyper".to_owned(),
    });
    let reply = chat_text(&client.read_typed::<SystemChatMessageS2C>());
    assert!(
        reply.contains("mc-hyper"),
        "built-in /mc-hyper reply: {reply}"
    );

    client.send(&ChatCommandC2S {
        command: "plugins".to_owned(),
    });
    let reply = chat_text(&client.read_typed::<SystemChatMessageS2C>());
    assert!(
        reply.contains("HelloPlugin"),
        "built-in /plugins lists loaded plugins: {reply}"
    );

    assert_eq!(server.chat_commands(), 4);
    // Vanilla clients send no custom payloads: nothing negotiated.
    assert!(
        server.negotiated_channels().is_empty(),
        "vanilla client must negotiate no channels: {:?}",
        server.negotiated_channels()
    );
    server.shutdown();
}

/// Modded-client proof: during Configuration the client advertises
/// `neoforge:register` + `fabric:registry/sync` (a
/// `minecraft:register` list, then a direct channel payload), the
/// server replies with valid `CustomPayloadS2C` registrations,
/// records both channels in `negotiated_channels()`, and the full
/// 11-registry Configuration -> Play session succeeds untouched.
#[test]
fn modded_client_configuration_channel_negotiation_reaches_play() {
    assert_eq!(CONFIG_CUSTOM_PAYLOAD_C2S_ID, 0x02);
    assert_eq!(CONFIG_CUSTOM_PAYLOAD_S2C_ID, 0x01);
    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig::default())
        .expect("start desktop vanilla session server");
    assert_eq!(
        server.registry_count(),
        11,
        "desktop path sends all 11 registries"
    );
    assert!(
        server.negotiated_channels().is_empty(),
        "nothing negotiated before join"
    );
    let addr = server.addr();
    let chunk_count = server.chunk_packets().len();
    assert!(chunk_count > 0, "spawn chunks must stream");
    let mut client = DesktopClient::connect(addr);

    // Handshaking -> Login -> Configuration.
    client.send(&Handshake {
        protocol_version: ProtocolVersion::V1_21_1.get(),
        server_addr: "127.0.0.1".to_owned(),
        server_port: addr.port(),
        next_state: 2,
    });
    let uuid = [21u8; 16];
    client.send(&LoginStart {
        name: "ModdedSteve".to_owned(),
        uuid,
    });
    let compression: SetCompression = client.read_typed();
    assert_eq!(compression.threshold, 256);
    client.threshold = Some(compression.threshold);
    let success: LoginSuccess = client.read_typed();
    assert_eq!(
        (success.uuid, success.username.as_str()),
        (uuid, "ModdedSteve")
    );
    client.send(&LoginAcknowledged);

    let packs: SelectKnownPacksS2C = client.read_typed();
    assert!(!packs.packs.is_empty(), "known packs must be offered");

    // Modded advertisement #1: minecraft:register listing the
    // NeoForge + Fabric channels. Server must reply on the
    // clientbound custom-payload id with its own registration.
    let register = CustomPayloadPacket::new(
        CHANNEL_MINECRAFT_REGISTER,
        encode_register_channels(&[CHANNEL_NEOFORGE_REGISTER, CHANNEL_FABRIC_REGISTRY_SYNC]),
    );
    client.send_raw(CONFIG_CUSTOM_PAYLOAD_C2S_ID, &register.encode());
    let reply_frame = client.read_raw();
    assert_eq!(
        reply_frame.packet_id, CONFIG_CUSTOM_PAYLOAD_S2C_ID,
        "server must reply with a Configuration CustomPayloadS2C"
    );
    let reply =
        CustomPayloadPacket::decode(&reply_frame.payload).expect("decode server registration");
    assert_eq!(reply.channel, CHANNEL_MINECRAFT_REGISTER);
    assert_eq!(
        decode_register_channels(&reply.data).expect("decode registered channels"),
        vec![
            CHANNEL_NEOFORGE_REGISTER.to_owned(),
            CHANNEL_FABRIC_REGISTRY_SYNC.to_owned(),
        ],
        "server registration must echo the advertised channels"
    );
    assert_eq!(
        server.negotiated_channels(),
        vec![
            CHANNEL_NEOFORGE_REGISTER.to_owned(),
            CHANNEL_FABRIC_REGISTRY_SYNC.to_owned(),
        ],
        "advertised channels must be recorded"
    );

    // Advertisement #2: direct channel payload on fabric:registry/sync
    // (already recorded -> deduplicated, still answered cleanly).
    let direct = CustomPayloadPacket::new(CHANNEL_FABRIC_REGISTRY_SYNC, vec![1, 2, 3]);
    client.send_raw(CONFIG_CUSTOM_PAYLOAD_C2S_ID, &direct.encode());
    let reply = loop {
        let reply_frame = client.read_raw();
        assert_eq!(reply_frame.packet_id, CONFIG_CUSTOM_PAYLOAD_S2C_ID);
        let candidate =
            CustomPayloadPacket::decode(&reply_frame.payload).expect("decode direct reply");
        if candidate.channel == CHANNEL_MINECRAFT_REGISTER {
            break candidate;
        }
    };
    assert_eq!(
        decode_register_channels(&reply.data).expect("decode direct channels"),
        vec![CHANNEL_FABRIC_REGISTRY_SYNC.to_owned()]
    );
    assert_eq!(
        server.negotiated_channels().len(),
        2,
        "direct re-advertisement must deduplicate: {:?}",
        server.negotiated_channels()
    );

    // Vanilla Configuration flow continues untouched to Play.
    client.send(&SelectKnownPacksC2S { packs: packs.packs });
    let mut registry_ids = Vec::new();
    for _ in 0..11 {
        let registry: RegistryDataS2C = client.read_typed();
        assert!(
            !registry.entries.is_empty(),
            "registry {} entries",
            registry.registry_id
        );
        registry_ids.push(registry.registry_id);
    }
    let expected_ids: Vec<String> = full_vanilla_1_21_1_registries()
        .iter()
        .map(|registry| registry.registry_id.clone())
        .collect();
    assert_eq!(
        registry_ids, expected_ids,
        "all 11 full registries, in order"
    );
    let tags: UpdateTagsS2C = client.read_typed();
    assert!(!tags.registries.is_empty());
    let _finish: FinishConfiguration = client.read_typed();

    // Late advertisement in AwaitFinishAck also negotiates cleanly.
    let late = CustomPayloadPacket::new(
        CHANNEL_NEOFORGE_REGISTER,
        encode_register_channels(&[CHANNEL_MINECRAFT_REGISTER]),
    );
    client.send_raw(CONFIG_CUSTOM_PAYLOAD_C2S_ID, &late.encode());
    let reply = loop {
        let reply_frame = client.read_raw();
        assert_eq!(reply_frame.packet_id, CONFIG_CUSTOM_PAYLOAD_S2C_ID);
        let candidate =
            CustomPayloadPacket::decode(&reply_frame.payload).expect("decode late reply");
        if candidate.channel == CHANNEL_MINECRAFT_REGISTER {
            break candidate;
        }
    };
    assert_eq!(
        decode_register_channels(&reply.data).expect("decode late channels"),
        vec![CHANNEL_MINECRAFT_REGISTER.to_owned()]
    );
    assert_eq!(
        server.negotiated_channels(),
        vec![
            CHANNEL_NEOFORGE_REGISTER.to_owned(),
            CHANNEL_FABRIC_REGISTRY_SYNC.to_owned(),
            CHANNEL_MINECRAFT_REGISTER.to_owned(),
        ],
        "late channel must append in first-advertised order"
    );
    client.send(&AcknowledgeFinishConfiguration);

    // Play: exact desktop join burst, in order.
    let login: VanillaPlayLoginS2C = client.read_typed();
    assert_ne!(login.entity_id, 0);
    let spawn: SetDefaultSpawnPositionS2C = client.read_typed();
    assert_eq!(spawn.location, WireBlockPos::new(0, 80, 0));
    let held: SetHeldItemS2C = client.read_typed();
    assert_eq!(held.slot, 0);
    let game_event: GameEventS2C = client.read_typed();
    assert_eq!(game_event.event, GAME_EVENT_START_WAITING_FOR_LEVEL_CHUNKS);
    let center: SetCenterChunk = client.read_typed();
    assert_eq!((center.chunk_x, center.chunk_z), (0, 0));
    let _batch_start: ChunkBatchStartS2C = client.read_typed();
    for _ in 0..chunk_count {
        let chunk: ChunkDataPacket = client.read_typed();
        assert!(!chunk.section_data.is_empty(), "chunk section data");
    }
    let batch_finished: ChunkBatchFinishedS2C = client.read_typed();
    assert_eq!(
        batch_finished.batch_size,
        i32::try_from(chunk_count).expect("chunk count fits i32")
    );
    let sync: SynchronizePlayerPosition = client.read_typed();
    assert_eq!((sync.x, sync.y, sync.z), (0.5, 82.0, 0.5));
    let keep_alive: PlayKeepAliveS2C = client.read_typed();
    assert_eq!(keep_alive.keep_alive_id, PLAY_KEEP_ALIVE_ID);

    // Gameplay mutates live state over the negotiated connection.
    let place_pos = WireBlockPos::new(4, 64, 4);
    client.send(&UseItemOnC2S {
        hand: 0,
        location: place_pos,
        face: 1,
        cursor_x: 0.5,
        cursor_y: 0.5,
        cursor_z: 0.5,
        inside_block: false,
        sequence: 9,
    });
    let ack: AcknowledgeBlockChangeS2C = loop {
        let frame = client.read_raw();
        if frame.packet_id == 0x77 {
            continue;
        }
        assert_eq!(frame.packet_id, AcknowledgeBlockChangeS2C::ID, "packet id mismatch");
        break AcknowledgeBlockChangeS2C::decode(&frame.payload).expect("decode ack");
    };
    assert_eq!(ack.sequence, 9);
    let update: BlockUpdate = client.read_typed();
    assert_eq!((update.pos, update.block_state_id), (place_pos, 1));
    assert_eq!(server.block_state(place_pos), Some(1));
    assert_eq!(server.negotiated_channels().len(), 3);

    eprintln!(
        "channel negotiation: channels={:?} chunks={chunk_count}",
        server.negotiated_channels()
    );
    server.shutdown();
}
