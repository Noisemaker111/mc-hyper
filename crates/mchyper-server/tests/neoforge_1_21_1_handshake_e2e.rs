//! Real NeoForge 1.21.1 Configuration handshake E2E over loopback TCP:
//! brand-triggered empty `neoforge:register` query, structured client
//! reply, `neoforge:network` negotiation burst, deferred registries +
//! `FinishConfiguration`, then Play login, chunk decode, and live play.
//! Negative controls prove a vanilla client receives zero `neoforge:*`
//! / `c:*` packets and that a malformed `neoforge:register` payload
//! does not crash the server.

use std::io::Write as _;
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use mchyper_proto::codec::{
    BlockPos as WireBlockPos, DEFAULT_MAX_PACKET_BYTES, RawFrame, WireWriter,
    encode_compressed_frame, encode_frame, read_compressed_frame_from, read_frame_from,
};
use mchyper_proto::neoforge_1_21_1::{
    CHANNEL_COMMON_REGISTER, CHANNEL_COMMON_VERSION, CHANNEL_NEOFORGE_CONFIG_FILE,
    CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_COMPLETED, CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_START,
    CHANNEL_NEOFORGE_KNOWN_DATA_MAPS, CHANNEL_NEOFORGE_KNOWN_DATA_MAPS_REPLY,
    CHANNEL_NEOFORGE_NETWORK, CHANNEL_NEOFORGE_REGISTER, CommonRegisterPayload,
    CommonVersionPayload, ConfigFilePayload, ConnectionProtocol,
    FrozenRegistrySyncCompletedPayload, KnownRegistryDataMapsPayload, ModdedNetworkComponent,
    ModdedNetworkPayload, ModdedNetworkQueryPayload, PacketFlow,
};
use mchyper_proto::packets::{
    AcknowledgeFinishConfiguration, BlockUpdate, ChunkDataPacket, FinishConfiguration, Handshake,
    LoginAcknowledged, LoginStart, LoginSuccess, Packet, ProtocolVersion, SetCompression,
    SynchronizePlayerPosition,
};
use mchyper_proto::plugin_channel::CustomPayloadPacket;
use mchyper_proto::vanilla_1_21_1::{
    AcknowledgeBlockChangeS2C, ChunkBatchFinishedS2C, ChunkBatchReceivedC2S, ChunkBatchStartS2C,
    ConfirmTeleportationC2S, PlayKeepAliveC2S, PlayKeepAliveS2C, PlayerActionC2S, RegistryDataS2C,
    SelectKnownPacksC2S, SelectKnownPacksS2C, SystemChatMessageS2C, UpdateTagsS2C,
    VanillaPlayLoginS2C,
};
use mchyper_server::vanilla_session::{
    CHANNEL_COMMON_REGISTER_NAME, CHANNEL_COMMON_VERSION_NAME, CHANNEL_NEOFORGE_NETWORK_NAME,
    CONFIG_CUSTOM_PAYLOAD_C2S_ID, CONFIG_CUSTOM_PAYLOAD_S2C_ID, PLAY_KEEP_ALIVE_ID,
    VanillaSessionConfig, VanillaSessionServer,
};

struct Client {
    stream: TcpStream,
    threshold: Option<i32>,
}

impl Client {
    fn connect(addr: SocketAddr) -> Self {
        let stream = TcpStream::connect(addr).expect("connect client");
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

    fn send_custom(&mut self, packet: &CustomPayloadPacket) {
        self.send_raw(CONFIG_CUSTOM_PAYLOAD_C2S_ID, &packet.encode());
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

    fn read_custom(&mut self) -> CustomPayloadPacket {
        let frame = self.read_raw();
        assert_eq!(
            frame.packet_id, CONFIG_CUSTOM_PAYLOAD_S2C_ID,
            "expected a Configuration CustomPayloadS2C"
        );
        CustomPayloadPacket::decode(&frame.payload).expect("decode server custom payload")
    }
}

fn brand_payload(brand: &str) -> CustomPayloadPacket {
    let mut w = WireWriter::new();
    w.write_string(brand);
    CustomPayloadPacket::new("minecraft:brand", w.into_bytes())
}

fn login_to_configuration(
    client: &mut Client,
    addr: SocketAddr,
    name: &str,
    uuid_byte: u8,
) -> Vec<mchyper_proto::vanilla_1_21_1::KnownPack> {
    client.send(&Handshake {
        protocol_version: ProtocolVersion::V1_21_1.get(),
        server_addr: "127.0.0.1".to_owned(),
        server_port: addr.port(),
        next_state: 2,
    });
    let uuid = [uuid_byte; 16];
    client.send(&LoginStart {
        name: name.to_owned(),
        uuid,
    });
    let compression: SetCompression = client.read_typed();
    assert_eq!(compression.threshold, 256);
    client.threshold = Some(compression.threshold);
    let success: LoginSuccess = client.read_typed();
    assert_eq!((success.uuid, success.username.as_str()), (uuid, name));
    client.send(&LoginAcknowledged);
    let packs: SelectKnownPacksS2C = client.read_typed();
    assert!(!packs.packs.is_empty(), "known packs must be offered");
    packs.packs
}

fn read_registries_tags_finish(client: &mut Client) -> UpdateTagsS2C {
    for _ in 0..11 {
        let registry: RegistryDataS2C = client.read_typed();
        assert!(
            !registry.entries.is_empty(),
            "registry {} entries",
            registry.registry_id
        );
    }
    let tags: UpdateTagsS2C = client.read_typed();
    let _finish: FinishConfiguration = client.read_typed();
    tags
}

/// Reads the exact desktop Play join burst and returns the sync packet.
fn read_play_burst(client: &mut Client, chunk_count: usize) -> SynchronizePlayerPosition {
    let login: VanillaPlayLoginS2C = client.read_typed();
    assert_ne!(login.entity_id, 0);
    let _spawn: mchyper_proto::vanilla_1_21_1::SetDefaultSpawnPositionS2C = client.read_typed();
    let _held: mchyper_proto::vanilla_1_21_1::SetHeldItemS2C = client.read_typed();
    let _event: mchyper_proto::vanilla_1_21_1::GameEventS2C = client.read_typed();
    let _center: mchyper_proto::packets::SetCenterChunk = client.read_typed();
    let _batch_start: ChunkBatchStartS2C = client.read_typed();
    for _ in 0..chunk_count {
        let chunk: ChunkDataPacket = client.read_typed();
        assert!(
            !chunk.section_data.is_empty(),
            "chunk section data must decode non-empty"
        );
    }
    let batch_finished: ChunkBatchFinishedS2C = client.read_typed();
    assert_eq!(
        batch_finished.batch_size,
        i32::try_from(chunk_count).expect("chunk count fits i32")
    );
    let sync: SynchronizePlayerPosition = client.read_typed();
    let keep_alive: PlayKeepAliveS2C = client.read_typed();
    assert_eq!(keep_alive.keep_alive_id, PLAY_KEEP_ALIVE_ID);
    sync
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

fn component(
    id: &str,
    version: &str,
    flow: Option<PacketFlow>,
    optional: bool,
) -> ModdedNetworkComponent {
    ModdedNetworkComponent::new(id, version, flow, optional)
}

// The server owns this registration. Stock ignores unknown optional client offers.
fn with_test_payload() -> VanillaSessionConfig {
    VanillaSessionConfig {
        mod_payloads: vec![(ConnectionProtocol::Play, component(
            "mymod:play_sync", "1", Some(PacketFlow::Clientbound), true,
        ))],
        ..VanillaSessionConfig::default()
    }
}

#[test]
fn neoforge_1_21_1_configuration_handshake_reaches_live_play() {
    assert_eq!(CHANNEL_NEOFORGE_NETWORK_NAME, "neoforge:network");
    assert_eq!(CHANNEL_COMMON_VERSION_NAME, "c:version");
    assert_eq!(CHANNEL_COMMON_REGISTER_NAME, "c:register");

    let server = VanillaSessionServer::start_with_config(with_test_payload())
        .expect("start server");
    let addr = server.addr();
    let chunk_count = server.chunk_packets().len();
    assert!(chunk_count > 0, "spawn chunks must stream");
    let mut client = Client::connect(addr);

    let packs = login_to_configuration(&mut client, addr, "NeoForgeSteve", 31);

    // Brand identifies a NeoForge client -> server immediately sends
    // the empty neoforge:register query and defers FinishConfiguration.
    client.send_custom(&brand_payload("neoforge"));
    let query = client.read_custom();
    assert_eq!(query.channel, CHANNEL_NEOFORGE_REGISTER);
    assert_eq!(
        query.data,
        vec![0x00],
        "empty ModdedNetworkQueryPayload trigger"
    );

    // Client answers with its structured registrations, including the
    // frozen-registry-sync and known-data-maps channels.
    let client_query = ModdedNetworkQueryPayload::from_configuration_and_play(
        vec![
            component(
                "neoforge:config_file",
                "1",
                Some(PacketFlow::Clientbound),
                true,
            ),
            component(
                CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_START,
                "1",
                Some(PacketFlow::Clientbound),
                true,
            ),
            component(
                CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_COMPLETED,
                "1",
                None,
                true,
            ),
            component(
                CHANNEL_NEOFORGE_KNOWN_DATA_MAPS,
                "1",
                Some(PacketFlow::Clientbound),
                true,
            ),
            component(
                CHANNEL_NEOFORGE_KNOWN_DATA_MAPS_REPLY,
                "1",
                Some(PacketFlow::Serverbound),
                true,
            ),
        ],
        vec![
            component("neoforge:split", "1", None, true),
            component("mymod:play_sync", "1", Some(PacketFlow::Clientbound), true),
        ],
    );
    client.send_custom(&client_query.to_custom_payload());

    // Server must send neoforge:network BEFORE any modded payload,
    // then c:version + c:register, then the offered sync channels.
    let network_packet = client.read_custom();
    assert_eq!(network_packet.channel, CHANNEL_NEOFORGE_NETWORK);
    let setup =
        ModdedNetworkPayload::decode(&network_packet.data).expect("decode neoforge:network");
    assert!(setup.offers(
        ConnectionProtocol::Configuration,
        CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_START
    ));
    assert!(setup.offers(
        ConnectionProtocol::Configuration,
        CHANNEL_NEOFORGE_KNOWN_DATA_MAPS
    ));
    assert!(setup.offers(ConnectionProtocol::Play, "mymod:play_sync"));
    assert_eq!(
        setup.entries_for(ConnectionProtocol::Configuration)[0]
            .network_channel
            .chosen_version,
        "1"
    );

    let version_packet = client.read_custom();
    assert_eq!(version_packet.channel, CHANNEL_COMMON_VERSION);
    assert_eq!(
        CommonVersionPayload::decode(&version_packet.data),
        Ok(CommonVersionPayload::default())
    );

    let register_packet = client.read_custom();
    assert_eq!(register_packet.channel, CHANNEL_COMMON_REGISTER);
    let register = CommonRegisterPayload::decode(&register_packet.data).expect("decode c:register");
    assert_eq!(register.version, 1);
    assert_eq!(register.protocol, "configuration");
    assert!(
        register
            .channels
            .contains(&CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_START.to_owned())
    );

    let frozen_start = client.read_custom();
    assert_eq!(
        frozen_start.channel,
        CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_START
    );
    assert_eq!(frozen_start.data, vec![0x00]);

    let frozen_completed = client.read_custom();
    assert_eq!(
        frozen_completed.channel,
        CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_COMPLETED
    );
    assert!(frozen_completed.data.is_empty());
    assert_eq!(
        FrozenRegistrySyncCompletedPayload::decode(&frozen_completed.data),
        Ok(FrozenRegistrySyncCompletedPayload)
    );

    let config_file = client.read_custom();
    assert_eq!(config_file.channel, CHANNEL_NEOFORGE_CONFIG_FILE);
    let parsed_config =
        ConfigFilePayload::decode(&config_file.data).expect("decode neoforge:config_file");
    assert_eq!(parsed_config.file_name, "neoforge-server.toml");

    // The Play custom channel `mymod:play_sync` structurally derives
    // `mymod-server.toml` (no hardcoded mod names anywhere).
    let mod_config_file = client.read_custom();
    assert_eq!(mod_config_file.channel, CHANNEL_NEOFORGE_CONFIG_FILE);
    let parsed_mod_config =
        ConfigFilePayload::decode(&mod_config_file.data).expect("decode mymod config_file");
    assert_eq!(parsed_mod_config.file_name, "mymod-server.toml");
    assert_eq!(parsed_mod_config.contents, b"\n");

    // Client-side handshake replies are accepted silently (no bogus
    // minecraft:register echo): the next server packets must be the
    // registries after SelectKnownPacks, proving nothing extra queued.
    client.send_custom(&CommonVersionPayload::default().to_custom_payload());
    client.send_custom(
        &CommonRegisterPayload::configuration(vec![CHANNEL_NEOFORGE_NETWORK.to_owned()])
            .to_custom_payload(),
    );
    client.send_custom(&FrozenRegistrySyncCompletedPayload.to_custom_payload());
    client.send_custom(&KnownRegistryDataMapsPayload::default().to_custom_payload_reply());

    client.send(&SelectKnownPacksC2S { packs });
    read_registries_tags_finish(&mut client);
    client.send(&AcknowledgeFinishConfiguration);

    // Play login + chunk decode + live play over the negotiated socket.
    let sync = read_play_burst(&mut client, chunk_count);
    assert_eq!((sync.x, sync.y, sync.z), (0.5, 82.0, 0.5));
    // A real-config client (brand seen + vanilla known pack) also
    // receives the "joined the game" system chat after keep-alive.
    let joined: SystemChatMessageS2C = client.read_typed();
    assert!(
        String::from_utf8_lossy(&joined.content_nbt).contains("joined the game"),
        "join chat must follow the burst for real-config clients"
    );

    client.send(&ConfirmTeleportationC2S {
        teleport_id: sync.teleport_id,
    });
    client.send(&ChunkBatchReceivedC2S {
        chunks_per_tick: 5.0,
    });
    client.send(&PlayKeepAliveC2S {
        keep_alive_id: PLAY_KEEP_ALIVE_ID,
    });
    wait_until("play confirmations counted", || {
        server.teleports_confirmed() >= 1
            && server.chunk_batches_acked() >= 1
            && server.keep_alives_acked() >= 1
    });

    // Non-zero gameplay mutation round-trips through the live world.
    let break_pos = WireBlockPos::new(6, 64, 6);
    client.send(&PlayerActionC2S {
        status: 2,
        location: break_pos,
        face: 1,
        sequence: 11,
    });
    let ack: AcknowledgeBlockChangeS2C = loop {
        let frame = client.read_raw();
        if frame.packet_id == mchyper_proto::recipe_1_21_1::UpdateRecipes1211S2C::ID {
            let recipes =
                mchyper_proto::recipe_1_21_1::UpdateRecipes1211S2C::decode(&frame.payload)
                    .expect("decode JAR-ingested UpdateRecipes1211S2C");
            assert!(
                !recipes.recipes.is_empty(),
                "auto-ingested vanilla recipes must be non-empty"
            );
            continue;
        }
        assert_eq!(
            frame.packet_id,
            AcknowledgeBlockChangeS2C::ID,
            "packet id mismatch"
        );
        break AcknowledgeBlockChangeS2C::decode(&frame.payload).expect("decode ack");
    };
    assert_eq!(ack.sequence, 11);
    let update: BlockUpdate = client.read_typed();
    assert_eq!((update.pos, update.block_state_id), (break_pos, 0));
    assert_eq!(server.block_state(break_pos), Some(0));

    // Negotiated channels recorded the structured handshake.
    let negotiated = server.negotiated_channels();
    assert!(
        negotiated.contains(&CHANNEL_NEOFORGE_REGISTER.to_owned()),
        "neoforge:register recorded: {negotiated:?}"
    );
    assert!(
        negotiated.contains(&CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_START.to_string()),
        "offered sync channel recorded: {negotiated:?}"
    );
    server.shutdown();
}

#[test]
fn modded_client_offering_custom_play_channel_receives_both_server_configs_and_enters_play() {
    let server = VanillaSessionServer::start_with_config(with_test_payload())
        .expect("start server");
    let addr = server.addr();
    let chunk_count = server.chunk_packets().len();
    assert!(chunk_count > 0);
    let mut client = Client::connect(addr);

    let packs = login_to_configuration(&mut client, addr, "ModdedConfigSteve", 34);

    client.send_custom(&brand_payload("neoforge"));
    let query = client.read_custom();
    assert_eq!(query.channel, CHANNEL_NEOFORGE_REGISTER);
    assert_eq!(query.data, vec![0x00]);

    let client_query = ModdedNetworkQueryPayload::from_configuration_and_play(
        vec![
            component(
                "neoforge:config_file",
                "1",
                Some(PacketFlow::Clientbound),
                true,
            ),
            component(
                CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_START,
                "1",
                Some(PacketFlow::Clientbound),
                true,
            ),
            component(
                CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_COMPLETED,
                "1",
                None,
                true,
            ),
        ],
        vec![component(
            "mymod:play_sync",
            "1",
            Some(PacketFlow::Clientbound),
            true,
        )],
    );
    client.send_custom(&client_query.to_custom_payload());

    let network_packet = client.read_custom();
    assert_eq!(network_packet.channel, CHANNEL_NEOFORGE_NETWORK);
    let setup =
        ModdedNetworkPayload::decode(&network_packet.data).expect("decode neoforge:network");
    assert!(setup.offers(ConnectionProtocol::Configuration, "neoforge:config_file"));
    assert!(setup.offers(ConnectionProtocol::Play, "mymod:play_sync"));

    let version_packet = client.read_custom();
    assert_eq!(version_packet.channel, CHANNEL_COMMON_VERSION);
    let register_packet = client.read_custom();
    assert_eq!(register_packet.channel, CHANNEL_COMMON_REGISTER);

    let frozen_start = client.read_custom();
    assert_eq!(
        frozen_start.channel,
        CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_START
    );
    assert_eq!(frozen_start.data, vec![0x00]);
    let frozen_completed = client.read_custom();
    assert_eq!(
        frozen_completed.channel,
        CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_COMPLETED
    );
    assert!(frozen_completed.data.is_empty());

    let mut synced_configs = std::collections::BTreeMap::new();
    for _ in 0..2 {
        let config_file = client.read_custom();
        assert_eq!(config_file.channel, CHANNEL_NEOFORGE_CONFIG_FILE);
        let parsed = ConfigFilePayload::decode(&config_file.data).expect("decode config_file");
        synced_configs.insert(parsed.file_name, parsed.contents);
    }
    assert_eq!(
        synced_configs.get("neoforge-server.toml").map(Vec::as_slice),
        Some(b"\n".as_slice())
    );
    assert_eq!(
        synced_configs.get("mymod-server.toml").map(Vec::as_slice),
        Some(b"\n".as_slice()),
        "custom Play channel must derive mymod-server.toml: {synced_configs:?}"
    );

    client.send_custom(&CommonVersionPayload::default().to_custom_payload());
    client.send_custom(
        &CommonRegisterPayload::configuration(vec![CHANNEL_NEOFORGE_NETWORK.to_owned()])
            .to_custom_payload(),
    );
    client.send_custom(&FrozenRegistrySyncCompletedPayload.to_custom_payload());

    client.send(&SelectKnownPacksC2S { packs });
    read_registries_tags_finish(&mut client);
    client.send(&AcknowledgeFinishConfiguration);

    let sync = read_play_burst(&mut client, chunk_count);
    assert_eq!((sync.x, sync.y, sync.z), (0.5, 82.0, 0.5));
    assert!(
        server
            .negotiated_channels()
            .contains(&"mymod:play_sync".to_owned()),
        "custom play channel recorded as negotiated"
    );
    server.shutdown();
}

#[test]
fn disk_server_configs_are_synced_with_real_bytes() {
    let unique = format!(
        "mchyper-neoforge-config-sync-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    );
    let pack_root = std::env::temp_dir().join(unique);
    let pack_world = pack_root.join("world");
    let serverconfig = pack_world.join("serverconfig");
    let pack_serverconfig = pack_root.join("serverconfig");
    let defaultconfigs = pack_root.join("defaultconfigs");
    let config_subdir = pack_root.join("config").join("SubMod");
    std::fs::create_dir_all(&serverconfig).expect("create serverconfig");
    std::fs::create_dir_all(&pack_serverconfig).expect("create pack serverconfig");
    std::fs::create_dir_all(&defaultconfigs).expect("create defaultconfigs");
    std::fs::create_dir_all(&config_subdir).expect("create config subdir");
    std::fs::write(
        pack_serverconfig.join("root-only-server.toml"),
        b"source = \"pack-root-serverconfig\"\n",
    )
    .expect("write pack-root serverconfig file");
    // Serverconfig overrides defaultconfigs for the same file name.
    std::fs::write(
        serverconfig.join("mymod-server.toml"),
        b"source = \"serverconfig\"\n",
    )
    .expect("write serverconfig file");
    std::fs::write(
        defaultconfigs.join("mymod-server.toml"),
        b"source = \"defaultconfigs\"\n",
    )
    .expect("write defaultconfigs file");
    std::fs::write(
        defaultconfigs.join("other-server.toml"),
        b"source = \"default-only\"\n",
    )
    .expect("write default-only file");
    // Nested mod server config under config/<SubMod>/ must sync with forward slashes,
    // while client/common/startup files must be skipped.
    std::fs::write(
        config_subdir.join("general.toml"),
        b"source = \"nested-config\"\n",
    )
    .expect("write nested general.toml");
    std::fs::write(config_subdir.join("client.toml"), b"skip = true\n").expect("write client.toml");
    std::fs::write(config_subdir.join("common.toml"), b"skip = true\n").expect("write common.toml");
    std::fs::write(config_subdir.join("startup.toml"), b"skip = true\n")
        .expect("write startup.toml");
    std::fs::write(
        pack_root.join("config").join("top-common.toml"),
        b"skip = true\n",
    )
    .expect("write top-common.toml");

    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig {
        world_dir: Some(pack_world.clone()),
        read_only_pack: true,
        ..with_test_payload()
    })
    .expect("start server");
    let addr = server.addr();
    let chunk_count = server.chunk_packets().len();
    let mut client = Client::connect(addr);
    let packs = login_to_configuration(&mut client, addr, "DiskConfigSteve", 35);

    client.send_custom(&brand_payload("neoforge"));
    let _query = client.read_custom();
    let client_query = ModdedNetworkQueryPayload::from_configuration_and_play(
        vec![component(
            "neoforge:config_file",
            "1",
            Some(PacketFlow::Clientbound),
            true,
        )],
        vec![component(
            "mymod:play_sync",
            "1",
            Some(PacketFlow::Clientbound),
            true,
        )],
    );
    client.send_custom(&client_query.to_custom_payload());

    let network_packet = client.read_custom();
    assert_eq!(network_packet.channel, CHANNEL_NEOFORGE_NETWORK);
    let _version = client.read_custom();
    let _register = client.read_custom();

    // Query-derived `mymod-server.toml` + disk `other-server.toml` +
    // pack-root `root-only-server.toml` + nested `SubMod/general.toml` +
    // `neoforge-server.toml`: five config files total.
    let mut synced_configs = std::collections::BTreeMap::new();
    for _ in 0..5 {
        let config_file = client.read_custom();
        assert_eq!(config_file.channel, CHANNEL_NEOFORGE_CONFIG_FILE);
        let parsed = ConfigFilePayload::decode(&config_file.data).expect("decode config_file");
        synced_configs.insert(parsed.file_name, parsed.contents);
    }
    assert_eq!(
        synced_configs.get("neoforge-server.toml").map(Vec::as_slice),
        Some(b"\n".as_slice())
    );
    assert_eq!(
        synced_configs.get("mymod-server.toml").map(Vec::as_slice),
        Some(b"source = \"serverconfig\"\n".as_slice()),
        "serverconfig bytes must win over defaultconfigs and defaults: {synced_configs:?}"
    );
    assert_eq!(
        synced_configs.get("other-server.toml").map(Vec::as_slice),
        Some(b"source = \"default-only\"\n".as_slice())
    );
    assert_eq!(
        synced_configs.get("SubMod/general.toml").map(Vec::as_slice),
        Some(b"source = \"nested-config\"\n".as_slice()),
        "nested server config must sync with forward slashes: {synced_configs:?}"
    );
    assert_eq!(
        synced_configs
            .get("root-only-server.toml")
            .map(Vec::as_slice),
        Some(b"source = \"pack-root-serverconfig\"\n".as_slice()),
        "pack-root serverconfig must sync: {synced_configs:?}"
    );
    assert!(!synced_configs.contains_key("SubMod/client.toml"));
    assert!(!synced_configs.contains_key("SubMod/common.toml"));
    assert!(!synced_configs.contains_key("SubMod/startup.toml"));
    assert!(!synced_configs.contains_key("top-common.toml"));

    client.send(&SelectKnownPacksC2S { packs });
    read_registries_tags_finish(&mut client);
    client.send(&AcknowledgeFinishConfiguration);
    let sync = read_play_burst(&mut client, chunk_count);
    assert_eq!((sync.x, sync.y, sync.z), (0.5, 82.0, 0.5));

    server.shutdown();
    let _ = std::fs::remove_dir_all(&pack_root);
}

#[test]
fn vanilla_client_receives_zero_neoforge_or_common_packets() {
    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig::default())
        .expect("start server");
    let addr = server.addr();
    let chunk_count = server.chunk_packets().len();
    assert!(chunk_count > 0);
    let mut client = Client::connect(addr);

    let packs = login_to_configuration(&mut client, addr, "VanillaSteve", 32);

    // Vanilla brand: server must send nothing back for it.
    client.send_custom(&brand_payload("vanilla"));
    client.send(&SelectKnownPacksC2S { packs });

    // Configuration packets are exactly 11 registries + tags + finish;
    // any neoforge:*/c:* custom payload would break these typed reads
    // (and the raw id check below catches it explicitly).
    let mut config_ids = Vec::new();
    for _ in 0..11 {
        let frame = client.read_raw();
        assert_eq!(
            frame.packet_id,
            RegistryDataS2C::ID,
            "vanilla client must receive registries, never neoforge/c payloads"
        );
        config_ids.push(frame.packet_id);
        let registry = RegistryDataS2C::decode(&frame.payload).expect("decode registry");
        assert!(!registry.entries.is_empty());
    }
    let tags_frame = client.read_raw();
    assert_eq!(tags_frame.packet_id, UpdateTagsS2C::ID);
    config_ids.push(tags_frame.packet_id);
    let finish_frame = client.read_raw();
    assert_eq!(finish_frame.packet_id, FinishConfiguration::ID);
    config_ids.push(finish_frame.packet_id);
    assert!(
        !config_ids.contains(&CONFIG_CUSTOM_PAYLOAD_S2C_ID),
        "vanilla client received a custom payload in Configuration: {config_ids:?}"
    );

    client.send(&AcknowledgeFinishConfiguration);
    let sync = read_play_burst(&mut client, chunk_count);
    assert_eq!((sync.x, sync.y, sync.z), (0.5, 82.0, 0.5));
    assert!(
        server.negotiated_channels().is_empty(),
        "vanilla brand must negotiate no channels: {:?}",
        server.negotiated_channels()
    );
    server.shutdown();
}

#[test]
fn malformed_neoforge_register_payload_does_not_crash_server() {
    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig::default())
        .expect("start server");
    let addr = server.addr();
    let chunk_count = server.chunk_packets().len();
    assert!(chunk_count > 0);
    let mut client = Client::connect(addr);

    let packs = login_to_configuration(&mut client, addr, "BrokenSteve", 33);

    // Truncated structured query: map count 2, configuration ordinal,
    // component count 5, then dangling invalid bytes. This is neither
    // a valid ModdedNetworkQueryPayload nor a legacy NUL list.
    let malformed = CustomPayloadPacket::new(
        CHANNEL_NEOFORGE_REGISTER,
        vec![0x02, 0x04, 0x05, 0xFF, 0xFE],
    );
    client.send_custom(&malformed);

    // The connection must survive: SelectKnownPacks still flows to
    // registries + FinishConfiguration and into Play login.
    client.send(&SelectKnownPacksC2S { packs });
    read_registries_tags_finish(&mut client);
    client.send(&AcknowledgeFinishConfiguration);
    let login: VanillaPlayLoginS2C = client.read_typed();
    assert_ne!(
        login.entity_id, 0,
        "server must reach Play after malformed payload"
    );
    let _ = chunk_count;
    server.shutdown();
}

#[test]
fn extra_server_configs_sync_defaults_and_disk_overrides() {
    let unique = format!(
        "mchyper-neoforge-extra-config-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    );
    let pack_root = std::env::temp_dir().join(unique);
    let pack_world = pack_root.join("world");
    let nested_config = pack_root.join("config").join("myns");
    std::fs::create_dir_all(&pack_world).expect("create world");
    std::fs::create_dir_all(&nested_config).expect("create nested config dir");
    std::fs::write(nested_config.join("item_disk.toml"), b"value = 42\n")
        .expect("write disk override");

    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig {
        world_dir: Some(pack_world),
        read_only_pack: true,
        extra_server_configs: vec![
            "myns/item_alpha.toml".to_owned(),
            "myns/item_disk.toml".to_owned(),
        ],
        ..VanillaSessionConfig::default()
    })
    .expect("start server");
    let addr = server.addr();
    let chunk_count = server.chunk_packets().len();
    assert!(chunk_count > 0);
    let mut client = Client::connect(addr);
    let packs = login_to_configuration(&mut client, addr, "ExtraConfigSteve", 36);

    client.send_custom(&brand_payload("neoforge"));
    let query = client.read_custom();
    assert_eq!(query.channel, CHANNEL_NEOFORGE_REGISTER);
    let client_query = ModdedNetworkQueryPayload::from_configuration_and_play(
        vec![component(
            "neoforge:config_file",
            "1",
            Some(PacketFlow::Clientbound),
            true,
        )],
        vec![],
    );
    client.send_custom(&client_query.to_custom_payload());

    let network = client.read_custom();
    assert_eq!(network.channel, CHANNEL_NEOFORGE_NETWORK);
    let version = client.read_custom();
    assert_eq!(version.channel, CHANNEL_COMMON_VERSION);
    let register = client.read_custom();
    assert_eq!(register.channel, CHANNEL_COMMON_REGISTER);

    let mut synced_configs = std::collections::BTreeMap::new();
    for _ in 0..3 {
        let config_file = client.read_custom();
        assert_eq!(config_file.channel, CHANNEL_NEOFORGE_CONFIG_FILE);
        let parsed = ConfigFilePayload::decode(&config_file.data).expect("decode config_file");
        synced_configs.insert(parsed.file_name, parsed.contents);
    }
    assert_eq!(
        synced_configs
            .get("myns/item_alpha.toml")
            .map(Vec::as_slice),
        Some(b"\n".as_slice()),
        "absent extra server config must sync minimal default bytes: {synced_configs:?}"
    );
    assert_eq!(
        synced_configs.get("myns/item_disk.toml").map(Vec::as_slice),
        Some(b"value = 42\n".as_slice()),
        "real on-disk bytes must win over the minimal default: {synced_configs:?}"
    );
    assert_eq!(
        synced_configs
            .get("neoforge-server.toml")
            .map(Vec::as_slice),
        Some(b"\n".as_slice())
    );

    client.send(&SelectKnownPacksC2S { packs });
    let _tags = read_registries_tags_finish(&mut client);
    client.send(&AcknowledgeFinishConfiguration);
    let _sync = read_play_burst(&mut client, chunk_count);
    server.shutdown();
    let _ = std::fs::remove_dir_all(&pack_root);
}

#[test]
fn real_config_client_receives_rich_1_21_1_gameplay_tags() {
    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig::default())
        .expect("start server");
    let addr = server.addr();
    let chunk_count = server.chunk_packets().len();
    assert!(chunk_count > 0);
    let mut client = Client::connect(addr);
    let packs = login_to_configuration(&mut client, addr, "RichTagsSteve", 37);

    client.send_custom(&brand_payload("neoforge"));
    let query = client.read_custom();
    assert_eq!(query.channel, CHANNEL_NEOFORGE_REGISTER);
    let client_query = ModdedNetworkQueryPayload::from_configuration_and_play(
        vec![component(
            "neoforge:config_file",
            "1",
            Some(PacketFlow::Clientbound),
            true,
        )],
        vec![],
    );
    client.send_custom(&client_query.to_custom_payload());
    let network = client.read_custom();
    assert_eq!(network.channel, CHANNEL_NEOFORGE_NETWORK);
    let version = client.read_custom();
    assert_eq!(version.channel, CHANNEL_COMMON_VERSION);
    let register = client.read_custom();
    assert_eq!(register.channel, CHANNEL_COMMON_REGISTER);
    let config_file = client.read_custom();
    assert_eq!(config_file.channel, CHANNEL_NEOFORGE_CONFIG_FILE);

    client.send(&SelectKnownPacksC2S { packs });
    let tags = read_registries_tags_finish(&mut client);
    let registry_entries = |registry: &str| {
        tags.registries
            .iter()
            .find(|(name, _)| name == registry)
            .map(|(_, entries)| entries.as_slice())
            .unwrap_or_else(|| panic!("missing tag registry {registry}: {:?}", tags.registries))
    };

    let block_tags = registry_entries("minecraft:block");
    let pickaxe = block_tags
        .iter()
        .find(|entry| entry.name == "minecraft:mineable/pickaxe")
        .unwrap_or_else(|| panic!("missing mineable/pickaxe block tag: {block_tags:?}"));
    assert!(!pickaxe.ids.is_empty(), "pickaxe tag must carry block ids");

    let item_tags = registry_entries("minecraft:item");
    for tag_name in ["minecraft:planks", "minecraft:coals"] {
        let entry = item_tags
            .iter()
            .find(|entry| entry.name == tag_name)
            .unwrap_or_else(|| panic!("missing {tag_name} item tag: {item_tags:?}"));
        assert!(!entry.ids.is_empty(), "{tag_name} must carry item ids");
    }

    let fluid_tags = registry_entries("minecraft:fluid");
    let water = fluid_tags
        .iter()
        .find(|entry| entry.name == "minecraft:water")
        .unwrap_or_else(|| panic!("missing water fluid tag: {fluid_tags:?}"));
    assert_eq!(water.ids, vec![1, 2]);
    let lava = fluid_tags
        .iter()
        .find(|entry| entry.name == "minecraft:lava")
        .unwrap_or_else(|| panic!("missing lava fluid tag: {fluid_tags:?}"));
    assert_eq!(lava.ids, vec![3, 4]);

    client.send(&AcknowledgeFinishConfiguration);
    let _sync = read_play_burst(&mut client, chunk_count);
    server.shutdown();
}

#[test]
fn structural_nested_config_prefix_discovery_maps_registry_items() {
    let unique = format!(
        "mchyper-structural-config-prefix-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    );
    let pack_root = std::env::temp_dir().join(unique);
    let addon_dir = pack_root.join("config").join("nested");
    let skipped_dir = pack_root.join("config").join("skip_only");
    std::fs::create_dir_all(&addon_dir).expect("create nested config dir");
    std::fs::create_dir_all(&skipped_dir).expect("create skipped config dir");
    // Nested `<prefix>_*.toml` observes `item_`; top-level files do not.
    std::fs::write(addon_dir.join("item_alpha_extra.toml"), b"a = 1\n")
        .expect("write nested prefix config");
    std::fs::write(addon_dir.join("item_delta.toml"), b"d = 4\n")
        .expect("write nested prefix config");
    std::fs::write(pack_root.join("config").join("top_alpha.toml"), b"t = 1\n")
        .expect("write top-level config");
    // Client configs are ignored, so `clientonly_` is never observed.
    std::fs::write(skipped_dir.join("clientonly_client.toml"), b"c = 1\n")
        .expect("write skipped client config");

    let registry = mchyper_mmt::content_registry::PackContentRegistry {
        items: vec![
            "myns:item_alpha".to_owned(),
            "myns:item_delta".to_owned(),
            "myns:item_other".to_owned(),
            "myns:other_thing".to_owned(),
            "myns:top_alpha".to_owned(),
            "myns:clientonly_one".to_owned(),
        ],
        ..mchyper_mmt::content_registry::PackContentRegistry::default()
    };
    let discovered = mchyper_server::pack_runner::discover_dynamic_item_server_configs(
        &pack_root, &registry,
    );
    assert_eq!(
        discovered,
        vec![
            "myns/item_alpha.toml".to_owned(),
            "myns/item_delta.toml".to_owned(),
            "myns/item_other.toml".to_owned(),
        ],
        "only registry items sharing an observed nested prefix become server configs"
    );
    let _ = std::fs::remove_dir_all(&pack_root);
}

#[test]
fn structural_nested_config_prefix_discovery_unions_recipes_and_blocks() {
    let unique = format!(
        "mchyper-structural-config-prefix-recipes-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    );
    let pack_root = std::env::temp_dir().join(unique);
    let addon_dir = pack_root.join("config").join("nested");
    std::fs::create_dir_all(&addon_dir).expect("create nested config dir");
    // Nested `<prefix>_*.toml` observes `item_`.
    std::fs::write(addon_dir.join("item_alpha_extra.toml"), b"a = 1\n")
        .expect("write nested prefix config");

    let recipe = |id: &str, result_item: &str| {
        mchyper_mmt::content_registry::RecipeEntry {
            id: id.to_owned(),
            recipe_type: "minecraft:crafting_shapeless".to_owned(),
            result_item: result_item.to_owned(),
            result_count: 1,
            ingredient_keys: Vec::new(),
        }
    };
    // Deliberately no registry.items: discovery must still see recipe ids,
    // recipe result items, and block ids sharing the observed prefix.
    let registry = mchyper_mmt::content_registry::PackContentRegistry {
        blocks: vec![
            "myns:item_block_only".to_owned(),
            "myns:other_block".to_owned(),
        ],
        recipes: vec![
            recipe("myns:item_recipe_only", "myns:other_thing"),
            recipe("myns:unrelated_recipe", "myns:item_result_only"),
            recipe("myns:unrelated_second", "minecraft:stick"),
        ],
        ..mchyper_mmt::content_registry::PackContentRegistry::default()
    };
    let discovered = mchyper_server::pack_runner::discover_dynamic_item_server_configs(
        &pack_root, &registry,
    );
    assert_eq!(
        discovered,
        vec![
            "myns/item_block_only.toml".to_owned(),
            "myns/item_recipe_only.toml".to_owned(),
            "myns/item_result_only.toml".to_owned(),
        ],
        "recipe ids, recipe results, and block ids sharing an observed prefix become server configs"
    );
    let _ = std::fs::remove_dir_all(&pack_root);
}

#[test]
#[ignore = "requires MMT_ROOT with the 21.1.268 network contract"]
fn stock_loader_negotiation_replies_before_disconnect_and_prunes_optional_channels() {
    mchyper_mmt::network::Network::load().expect("live MMT contract");
    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig::default()).unwrap();
    for (index, (id, version, flow, optional, reason)) in [
        ("neoforge:advanced_add_entity", "999", Some(PacketFlow::Clientbound), true, "version.mismatch"),
        ("neoforge:advanced_add_entity", "1", Some(PacketFlow::Serverbound), true, "flow.client.mismatch"),
        ("probe:required", "1", None, false, "missing.client.server"),
        ("probe:unknown", "1", None, true, ""),
    ].into_iter().enumerate() {
        let mut client = Client::connect(server.addr());
        login_to_configuration(&mut client, server.addr(), &format!("Check{index}"), 91 + index as u8);
        client.send_custom(&brand_payload("neoforge"));
        assert_eq!(client.read_custom().channel, CHANNEL_NEOFORGE_REGISTER);
        let offer = ModdedNetworkQueryPayload::from_configuration_and_play(
            vec![], vec![component(id, version, flow, optional)],
        );
        client.send_custom(&offer.to_custom_payload());
        let packet = client.read_custom();
        if reason.is_empty() {
            assert_eq!(packet.channel, CHANNEL_NEOFORGE_NETWORK_NAME);
            let setup = ModdedNetworkPayload::decode(&packet.data).unwrap();
            assert!(setup.channel_ids(ConnectionProtocol::Play).is_empty());
            assert_eq!(setup.encode(), packet.data);
        } else {
            assert_eq!(packet.channel,"neoforge:modded_network_setup_failed");
            let text = String::from_utf8_lossy(&packet.data);
            assert!(text.contains(id) && text.contains(reason),"{text}");
        }
    }
    server.shutdown();
}
