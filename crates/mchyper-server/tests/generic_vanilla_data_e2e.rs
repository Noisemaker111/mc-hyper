//! Generic real-data ingestion proof: boots `VanillaSessionServer` with a
//! `PackContentRegistry` extracted from a synthetic base data JAR carrying
//! `data/minecraft/**` recipes and block/item/fluid tags (zero hardcoded
//! starter lists), connects a real-config 1.21.1 client over TCP, and
//! asserts the exact JAR-ingested tags arrive in `UpdateTagsS2C` and the
//! exact JAR-ingested recipes arrive in `UpdateRecipes1211S2C`.

use std::io::Write as _;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use mchyper_mmt::content_registry::extract_pack_content_registry_with_base_jars;
use mchyper_proto::codec::{
    DEFAULT_MAX_PACKET_BYTES, RawFrame, WireWriter, encode_compressed_frame, encode_frame,
    read_compressed_frame_from, read_frame_from,
};
use mchyper_proto::packets::{
    AcknowledgeFinishConfiguration, ChunkDataPacket, FinishConfiguration, Handshake,
    LoginAcknowledged, LoginStart, LoginSuccess, Packet, ProtocolVersion, SetCenterChunk,
    SetCompression, SynchronizePlayerPosition,
};
use mchyper_proto::json_nbt::encode_json_bytes_to_network_nbt;
use mchyper_proto::neoforge_1_21_1::{
    CHANNEL_COMMON_REGISTER, CHANNEL_COMMON_VERSION, CHANNEL_NEOFORGE_NETWORK,
    CHANNEL_NEOFORGE_REGISTER, ModdedNetworkComponent, ModdedNetworkQueryPayload, PacketFlow,
};
use mchyper_proto::plugin_channel::CustomPayloadPacket;
use mchyper_proto::vanilla_1_21_1::validate_anonymous_nbt;
use mchyper_proto::recipe_1_21_1::{Recipe1211, UpdateRecipes1211S2C};
use mchyper_proto::vanilla_1_21_1::{
    ChunkBatchFinishedS2C, ChunkBatchStartS2C, GameEventS2C, PlayKeepAliveS2C, RegistryDataS2C,
    SelectKnownPacksC2S, SelectKnownPacksS2C, SetDefaultSpawnPositionS2C, SetHeldItemS2C,
    SystemChatMessageS2C, UpdateTagsS2C, VanillaPlayLoginS2C,
};
use mchyper_server::layouts_1_21_1::{BLOCK_REGISTRY, ITEM_REGISTRY};
use mchyper_server::vanilla_session::{
    CHANNEL_FABRIC_REGISTRY_SYNC, CHANNEL_MINECRAFT_REGISTER, CONFIG_CUSTOM_PAYLOAD_C2S_ID,
    CONFIG_CUSTOM_PAYLOAD_S2C_ID, VanillaSessionConfig, VanillaSessionServer,
};

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn write_stored_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let mut local: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    for &(name, data) in entries {
        let offset = u32::try_from(local.len()).expect("offset fits u32");
        let name_bytes = name.as_bytes();
        let name_len = u16::try_from(name_bytes.len()).expect("name fits u16");
        let size = u32::try_from(data.len()).expect("size fits u32");
        let crc = crc32(data);
        local.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        local.extend_from_slice(&20u16.to_le_bytes());
        local.extend_from_slice(&0u16.to_le_bytes());
        local.extend_from_slice(&0u16.to_le_bytes());
        local.extend_from_slice(&0u16.to_le_bytes());
        local.extend_from_slice(&0u16.to_le_bytes());
        local.extend_from_slice(&crc.to_le_bytes());
        local.extend_from_slice(&size.to_le_bytes());
        local.extend_from_slice(&size.to_le_bytes());
        local.extend_from_slice(&name_len.to_le_bytes());
        local.extend_from_slice(&0u16.to_le_bytes());
        local.extend_from_slice(name_bytes);
        local.extend_from_slice(data);

        central.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    let cd_offset = u32::try_from(local.len()).expect("cd offset fits u32");
    let cd_size = u32::try_from(central.len()).expect("cd size fits u32");
    let count = u16::try_from(entries.len()).expect("entry count fits u16");
    let mut out = local;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    std::fs::write(path, out).expect("write synthetic base jar");
}

fn temp_root(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!(
        "mchyper-generic-vanilla-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(dir.join("mods")).expect("create temp pack");
    dir
}

fn block_id(name: &str) -> i32 {
    BLOCK_REGISTRY
        .iter()
        .find_map(|&(id, block_name)| (block_name == name).then_some(id))
        .unwrap_or_else(|| panic!("missing block {name}"))
}

fn item_id(name: &str) -> i32 {
    ITEM_REGISTRY
        .iter()
        .find_map(|&(id, item_name)| (item_name == name).then_some(id))
        .unwrap_or_else(|| panic!("missing item {name}"))
}

struct DesktopClient {
    stream: TcpStream,
    threshold: Option<i32>,
}

impl DesktopClient {
    fn connect(addr: SocketAddr) -> Self {
        let stream = TcpStream::connect(addr).expect("connect client");
        stream
            .set_read_timeout(Some(Duration::from_secs(15)))
            .expect("read timeout");
        stream
            .set_write_timeout(Some(Duration::from_secs(15)))
            .expect("write timeout");
        stream.set_nodelay(true).expect("nodelay");
        Self {
            stream,
            threshold: None,
        }
    }

    fn send<P: Packet>(&self, packet: &P) {
        let frame = match self.threshold {
            Some(thr) => {
                encode_compressed_frame(P::ID, &packet.encode(), thr).expect("compressed frame")
            }
            None => encode_frame(P::ID, &packet.encode()),
        };
        let mut stream = self.stream.try_clone().expect("clone stream");
        stream.write_all(&frame).expect("send packet");
        stream.flush().expect("flush packet");
    }

    fn send_raw(&mut self, packet_id: i32, payload: &[u8]) {
        let frame = match self.threshold {
            Some(thr) => encode_compressed_frame(packet_id, payload, thr).expect("compressed raw"),
            None => encode_frame(packet_id, payload),
        };
        self.stream.write_all(&frame).expect("send raw");
        self.stream.flush().expect("flush raw");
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
    let mut writer = WireWriter::new();
    writer.write_string(brand);
    CustomPayloadPacket::new("minecraft:brand", writer.into_bytes())
}

#[test]
fn real_config_client_receives_exact_jar_ingested_tags_and_recipes() {
    let root = temp_root("e2e");
    let base_dir = root.join("base");
    std::fs::create_dir_all(&base_dir).expect("create base dir");
    let base_jar = base_dir.join("server-mojang.jar");
    write_stored_zip(
        &base_jar,
        &[
            (
                "data/minecraft/recipe/generic_shaped.json",
                br#"{"type":"minecraft:crafting_shaped","pattern":["S"],"key":{"S":{"item":"minecraft:stone"}},"result":{"id":"minecraft:granite","count":1}}"#,
            ),
            (
                "data/minecraft/recipe/generic_smelt.json",
                br#"{"type":"minecraft:smelting","ingredient":{"item":"minecraft:raw_iron"},"result":{"id":"minecraft:iron_ingot","count":1}}"#,
            ),
            (
                "data/minecraft/tags/block/generic_blocks.json",
                br#"{"values":["minecraft:stone","minecraft:granite","minecraft:oak_planks"]}"#,
            ),
            (
                "data/minecraft/tags/block/generic_nested.json",
                br##"{"values":["#minecraft:generic_blocks","minecraft:dirt"]}"##,
            ),
            (
                "data/minecraft/tags/item/generic_items.json",
                br#"{"values":["minecraft:stone","minecraft:raw_iron"]}"#,
            ),
            (
                "data/minecraft/tags/fluid/generic_fluids.json",
                br#"{"values":["minecraft:water","minecraft:lava"]}"#,
            ),
            (
                "data/minecraft/tags/fluid/water.json",
                br#"{"values":["minecraft:water","minecraft:flowing_water"]}"#,
            ),
            (
                "data/minecraft/tags/fluid/lava.json",
                br#"{"values":["minecraft:lava","minecraft:flowing_lava"]}"#,
            ),
            ("data/minecraft/damage_type/custom_damage.json", b"{}"),
            (
                "data/minecraft/painting_variant/custom_painting.json",
                b"{}",
            ),
            ("data/modns/worldgen/biome/modded_biome.json", b"{}"),
        ],
    );

    let registry = extract_pack_content_registry_with_base_jars(&root, std::slice::from_ref(&base_jar))
        .expect("extract base jar content registry");
    assert_eq!(registry.recipes.len(), 2);
    assert!(registry.tags.contains_key("block/minecraft:generic_blocks"));
    assert!(registry.tags.contains_key("item/minecraft:generic_items"));
    assert!(registry.tags.contains_key("fluid/minecraft:generic_fluids"));
    assert_eq!(
        registry
            .synced_registries
            .get("minecraft:damage_type")
            .map(Vec::as_slice),
        Some(["minecraft:custom_damage".to_owned()].as_slice())
    );
    assert_eq!(
        registry
            .synced_registries
            .get("minecraft:painting_variant")
            .map(Vec::as_slice),
        Some(["minecraft:custom_painting".to_owned()].as_slice())
    );
    assert_eq!(
        registry
            .synced_registries
            .get("minecraft:worldgen/biome")
            .map(Vec::as_slice),
        Some(["modns:modded_biome".to_owned()].as_slice())
    );
    assert_eq!(
        mchyper_server::vanilla_session::registry_entry_counts(Some(&registry)),
        (2, 1)
    );

    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig {
        content_registry: Some(Arc::new(registry)),
        ..VanillaSessionConfig::default()
    })
    .expect("start vanilla session server");
    let addr = server.addr();
    let chunk_count = server.chunk_packets().len();
    assert!(chunk_count > 0);
    let mut client = DesktopClient::connect(addr);

    client.send(&Handshake {
        protocol_version: ProtocolVersion::V1_21_1.get(),
        server_addr: "127.0.0.1".to_owned(),
        server_port: addr.port(),
        next_state: 2,
    });
    let uuid = [0x51u8; 16];
    client.send(&LoginStart {
        name: "GenericDataSteve".to_owned(),
        uuid,
    });
    let compression: SetCompression = client.read_typed();
    assert_eq!(compression.threshold, 256);
    client.threshold = Some(compression.threshold);
    let success: LoginSuccess = client.read_typed();
    assert_eq!(success.username, "GenericDataSteve");
    client.send(&LoginAcknowledged);

    let packs: SelectKnownPacksS2C = client.read_typed();
    assert!(!packs.packs.is_empty());
    // Real-config marker: vanilla brand payload + recognized modded channel.
    let brand = brand_payload("vanilla");
    client.send_raw(CONFIG_CUSTOM_PAYLOAD_C2S_ID, &brand.encode());
    let fabric = CustomPayloadPacket::new(CHANNEL_FABRIC_REGISTRY_SYNC, vec![1, 2, 3]);
    client.send_raw(CONFIG_CUSTOM_PAYLOAD_C2S_ID, &fabric.encode());

    // Legacy channel path: register echo + modded registry sync payload.
    let reply_frame = client.read_raw();
    assert_eq!(reply_frame.packet_id, CONFIG_CUSTOM_PAYLOAD_S2C_ID);
    let reply = CustomPayloadPacket::decode(&reply_frame.payload).expect("decode register echo");
    assert_eq!(reply.channel, CHANNEL_MINECRAFT_REGISTER);
    let sync_frame = client.read_raw();
    assert_eq!(sync_frame.packet_id, CONFIG_CUSTOM_PAYLOAD_S2C_ID);

    client.send(&SelectKnownPacksC2S { packs: packs.packs });
    let mut registry_packets = Vec::new();
    for _ in 0..11 {
        let registry_packet: RegistryDataS2C = client.read_typed();
        assert!(!registry_packet.entries.is_empty());
        registry_packets.push(registry_packet);
    }
    let tags: UpdateTagsS2C = client.read_typed();
    let _finish: FinishConfiguration = client.read_typed();

    // Real Configuration RegistryDataS2C must carry core `minecraft:core`
    // entries with known-pack `None` NBT data, and must NEVER fabricate
    // `None` NBT for non-core `minecraft:*` entries (e.g. modpack-injected
    // `data/minecraft/trim_material/*.json`), which would cause real 1.21.1
    // clients to disconnect with `FileNotFoundException`.
    let registry_packet = |registry_id: &str| {
        registry_packets
            .iter()
            .find(|packet| packet.registry_id == registry_id)
            .unwrap_or_else(|| panic!("missing registry packet {registry_id}"))
    };
    let damage = registry_packet("minecraft:damage_type");
    let core_damage = damage
        .entries
        .iter()
        .find(|entry| entry.id == "minecraft:in_fire")
        .expect("core minecraft:damage_type entry present");
    assert_eq!(core_damage.nbt_data, None, "core known-pack entry carries no wire NBT");
    assert!(
        !damage
            .entries
            .iter()
            .any(|entry| entry.id == "minecraft:custom_damage"),
        "non-core minecraft: entry must not be emitted with bogus None known-pack NBT"
    );
    let painting = registry_packet("minecraft:painting_variant");
    assert!(
        !painting
            .entries
            .iter()
            .any(|entry| entry.id == "minecraft:custom_painting"),
        "non-core minecraft: painting must not be emitted with bogus None known-pack NBT"
    );
    let biomes = registry_packet("minecraft:worldgen/biome");
    assert!(
        !biomes
            .entries
            .iter()
            .any(|entry| entry.id == "modns:modded_biome"),
        "modded non-vanilla biome must not be appended without valid NBT"
    );

    // Exact JAR-ingested tags (not the hand-typed core gameplay fallback).
    let registry_entries = |registry_id: &str| {
        tags.registries
            .iter()
            .find(|(name, _)| name == registry_id)
            .map(|(_, entries)| entries.as_slice())
            .unwrap_or_else(|| panic!("missing tag registry {registry_id}: {:?}", tags.registries))
    };
    let block_tags = registry_entries("minecraft:block");
    assert!(
        !block_tags
            .iter()
            .any(|entry| entry.name == "minecraft:mineable/pickaxe"),
        "synthetic JAR tags must replace the fallback core tag table"
    );
    let generic_blocks = block_tags
        .iter()
        .find(|entry| entry.name == "minecraft:generic_blocks")
        .expect("minecraft:generic_blocks tag");
    assert_eq!(
        generic_blocks.ids,
        vec![
            block_id("minecraft:stone"),
            block_id("minecraft:granite"),
            block_id("minecraft:oak_planks"),
        ]
    );
    let generic_nested = block_tags
        .iter()
        .find(|entry| entry.name == "minecraft:generic_nested")
        .expect("minecraft:generic_nested tag");
    assert_eq!(
        generic_nested.ids,
        vec![
            block_id("minecraft:stone"),
            block_id("minecraft:granite"),
            block_id("minecraft:dirt"),
            block_id("minecraft:oak_planks"),
        ]
    );

    let item_tags = registry_entries("minecraft:item");
    let generic_items = item_tags
        .iter()
        .find(|entry| entry.name == "minecraft:generic_items")
        .expect("minecraft:generic_items tag");
    assert_eq!(
        generic_items.ids,
        vec![
            item_id("minecraft:stone"),
            item_id("minecraft:raw_iron"),
        ]
    );

    let fluid_tags = registry_entries("minecraft:fluid");
    let generic_fluids = fluid_tags
        .iter()
        .find(|entry| entry.name == "minecraft:generic_fluids")
        .expect("minecraft:generic_fluids tag");
    assert_eq!(generic_fluids.ids, vec![1, 3]);
    let water = fluid_tags
        .iter()
        .find(|entry| entry.name == "minecraft:water")
        .expect("water fluid tag present");
    assert_eq!(water.ids, vec![1, 2]);
    let lava = fluid_tags
        .iter()
        .find(|entry| entry.name == "minecraft:lava")
        .expect("lava fluid tag present");
    assert_eq!(lava.ids, vec![3, 4]);

    client.send(&AcknowledgeFinishConfiguration);

    // Desktop Play join burst.
    let login: VanillaPlayLoginS2C = client.read_typed();
    assert_ne!(login.entity_id, 0);
    let _spawn: SetDefaultSpawnPositionS2C = client.read_typed();
    let _held: SetHeldItemS2C = client.read_typed();
    let _event: GameEventS2C = client.read_typed();
    let _center: SetCenterChunk = client.read_typed();
    let _batch_start: ChunkBatchStartS2C = client.read_typed();
    for _ in 0..chunk_count {
        let _chunk: ChunkDataPacket = client.read_typed();
    }
    let _batch_finished: ChunkBatchFinishedS2C = client.read_typed();
    let _sync: SynchronizePlayerPosition = client.read_typed();
    let _keep_alive: PlayKeepAliveS2C = client.read_typed();
    let joined: SystemChatMessageS2C = client.read_typed();
    assert!(
        String::from_utf8_lossy(&joined.content_nbt).contains("joined the game"),
        "real-config join chat must follow keep-alive"
    );

    // Exact JAR-ingested recipes: 100% generic, no starter fallback rows.
    let recipes: UpdateRecipes1211S2C = client.read_typed();
    let ids: Vec<&str> = recipes.recipes.iter().map(|holder| holder.id.as_str()).collect();
    assert_eq!(
        ids,
        ["minecraft:generic_shaped", "minecraft:generic_smelt"],
        "recipes must come from the JAR only, with no hand-typed starter rows"
    );
    match &recipes.recipes[0].recipe {
        Recipe1211::CraftingShaped(shaped) => {
            assert_eq!((shaped.width, shaped.height), (1, 1));
            assert_eq!(shaped.ingredients.len(), 1);
            assert_eq!(
                shaped.ingredients[0].items[0].item_id,
                item_id("minecraft:stone")
            );
            assert_eq!(shaped.result.item_id, item_id("minecraft:granite"));
            assert_eq!(shaped.result.count, 1);
        }
        other => panic!("expected shaped recipe, got {other:?}"),
    }
    match &recipes.recipes[1].recipe {
        Recipe1211::Smelting(smelt) => {
            assert_eq!(
                smelt.ingredient.items[0].item_id,
                item_id("minecraft:raw_iron")
            );
            assert_eq!(smelt.result.item_id, item_id("minecraft:iron_ingot"));
            assert_eq!(smelt.result.count, 1);
        }
        other => panic!("expected smelting recipe, got {other:?}"),
    }

    server.shutdown();
    let _ = std::fs::remove_dir_all(&root);
}

// ------------------------------------------------------------ R8 modded NBT sync

fn login_to_configuration(
    client: &mut DesktopClient,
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

fn read_all_registries(client: &mut DesktopClient) -> Vec<RegistryDataS2C> {
    let mut packets = Vec::new();
    for _ in 0..11 {
        packets.push(client.read_typed::<RegistryDataS2C>());
    }
    let _tags: UpdateTagsS2C = client.read_typed();
    let _finish: FinishConfiguration = client.read_typed();
    packets
}

#[test]
fn neoforge_client_negotiating_custommod_receives_modded_nbt_vanilla_client_does_not() {
    let root = temp_root("modded-nbt");
    let base_dir = root.join("base");
    std::fs::create_dir_all(&base_dir).expect("create base dir");
    let plasma_json: &[u8] =
        br#"{"message_id":"plasma","scaling":"when_caused_by_living_non_player","exhaustion":0.25}"#;
    let biome_json: &[u8] = br#"{"has_precipitation":true,"temperature":0.8,"downfall":0.6,"effects":{"sky_color":7907327,"fog_color":12638463,"water_color":4159204,"water_fog_color":329011},"spawns":{},"carvers":{},"features":[[]]}"#;
    let soul_edge_json: &[u8] = br#"{"description":{"translate":"enchantment.custommod.soul_edge"},"max_level":3,"supported_items":"custommod:soul_edgeable","weight":5,"anvil_cost":4}"#;
    write_stored_zip(
        &base_dir.join("server-mojang.jar"),
        &[(
            "data/minecraft/damage_type/generic.json",
            br#"{"message_id":"generic"}"#,
        )],
    );
    write_stored_zip(
        &root.join("mods").join("custommod.jar"),
        &[
            ("data/custommod/damage_type/plasma.json", plasma_json),
            (
                "data/custommod/worldgen/biome/spatial_biome.json",
                biome_json,
            ),
            (
                "data/custommod/enchantment/soul_edge.json",
                soul_edge_json,
            ),
        ],
    );

    let registry = extract_pack_content_registry_with_base_jars(
        &root,
        std::slice::from_ref(&base_dir.join("server-mojang.jar")),
    )
    .expect("extract base + mod registry");
    assert_eq!(
        registry
            .modded_registry_json
            .get("minecraft:damage_type")
            .and_then(|entries| entries.get("custommod:plasma"))
            .map(Vec::as_slice),
        Some(plasma_json),
        "raw modded JSON must be extracted exactly"
    );
    assert_eq!(
        registry
            .modded_registry_json
            .get("minecraft:worldgen/biome")
            .and_then(|entries| entries.get("custommod:spatial_biome"))
            .map(Vec::as_slice),
        Some(biome_json),
        "raw modded biome JSON must be extracted exactly (R9)"
    );
    assert_eq!(
        registry
            .modded_registry_json
            .get("minecraft:enchantment")
            .and_then(|entries| entries.get("custommod:soul_edge"))
            .map(Vec::as_slice),
        Some(soul_edge_json),
        "raw modded enchantment JSON must be extracted exactly (R9)"
    );
    let expected_nbt = encode_json_bytes_to_network_nbt(plasma_json).expect("encode plasma json");
    let expected_biome_nbt =
        encode_json_bytes_to_network_nbt(biome_json).expect("encode biome json");
    let expected_soul_edge_nbt =
        encode_json_bytes_to_network_nbt(soul_edge_json).expect("encode soul_edge json");

    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig {
        content_registry: Some(Arc::new(registry)),
        ..VanillaSessionConfig::default()
    })
    .expect("start vanilla session server");
    let addr = server.addr();

    // --- NeoForge client negotiating `custommod:sync` (Play channel).
    {
        let mut client = DesktopClient::connect(addr);
        let packs = login_to_configuration(&mut client, addr, "ModdedNbtSteve", 61);
        client.send_raw(
            CONFIG_CUSTOM_PAYLOAD_C2S_ID,
            &brand_payload("neoforge").encode(),
        );
        let query = client.read_custom();
        assert_eq!(query.channel, CHANNEL_NEOFORGE_REGISTER);
        assert_eq!(query.data, vec![0x00]);

        let client_query = ModdedNetworkQueryPayload::from_configuration_and_play(
            vec![],
            vec![ModdedNetworkComponent::new(
                "custommod:sync",
                "1",
                Some(PacketFlow::Clientbound),
                true,
            )],
        );
        client.send_raw(
            CONFIG_CUSTOM_PAYLOAD_C2S_ID,
            &client_query.to_custom_payload().encode(),
        );
        assert_eq!(client.read_custom().channel, CHANNEL_NEOFORGE_NETWORK);
        assert_eq!(client.read_custom().channel, CHANNEL_COMMON_VERSION);
        assert_eq!(client.read_custom().channel, CHANNEL_COMMON_REGISTER);

        assert!(
            server
                .negotiated_channels()
                .contains(&"custommod:sync".to_owned()),
            "custommod:sync must be recorded as negotiated: {:?}",
            server.negotiated_channels()
        );

        client.send(&SelectKnownPacksC2S { packs });
        let packets = read_all_registries(&mut client);
        let damage = packets
            .iter()
            .find(|packet| packet.registry_id == "minecraft:damage_type")
            .expect("damage_type registry packet");
        let plasma_entries: Vec<_> = damage
            .entries
            .iter()
            .filter(|entry| entry.id == "custommod:plasma")
            .collect();
        assert_eq!(plasma_entries.len(), 1, "exactly one custommod:plasma entry");
        let nbt = plasma_entries[0]
            .nbt_data
            .as_ref()
            .expect("modded entry must carry real NBT data");
        assert!(!nbt.is_empty(), "modded NBT must be non-empty");
        assert_eq!(nbt.first(), Some(&0x0A), "Network NBT root tag");
        assert_eq!(nbt.last(), Some(&0x00), "Network NBT root terminator");
        assert_eq!(nbt.as_slice(), expected_nbt.as_slice(), "exact JSON->NBT bytes");
        validate_anonymous_nbt(nbt).expect("valid anonymous network NBT");

        // R9: negotiated modded biome + enchantment also arrive as Some(NBT).
        for (registry_id, entry_id, expected) in [
            (
                "minecraft:worldgen/biome",
                "custommod:spatial_biome",
                &expected_biome_nbt,
            ),
            (
                "minecraft:enchantment",
                "custommod:soul_edge",
                &expected_soul_edge_nbt,
            ),
        ] {
            let packet = packets
                .iter()
                .find(|packet| packet.registry_id == registry_id)
                .unwrap_or_else(|| panic!("missing registry packet {registry_id}"));
            let entries: Vec<_> = packet
                .entries
                .iter()
                .filter(|entry| entry.id == entry_id)
                .collect();
            assert_eq!(entries.len(), 1, "exactly one {entry_id} entry in {registry_id}");
            let nbt = entries[0]
                .nbt_data
                .as_ref()
                .unwrap_or_else(|| panic!("{entry_id} must carry real NBT, never None"));
            assert_eq!(nbt.first(), Some(&0x0A), "{entry_id} Network NBT root tag");
            assert_eq!(nbt.last(), Some(&0x00), "{entry_id} Network NBT terminator");
            assert_eq!(nbt.as_slice(), expected.as_slice(), "exact {entry_id} JSON->NBT");
            validate_anonymous_nbt(nbt).expect("valid anonymous network NBT");
        }
    }

    // --- Vanilla client (no `custommod` channel): zero modded entries.
    {
        let mut client = DesktopClient::connect(addr);
        let packs = login_to_configuration(&mut client, addr, "VanillaNbtSteve", 62);
        client.send_raw(
            CONFIG_CUSTOM_PAYLOAD_C2S_ID,
            &brand_payload("vanilla").encode(),
        );
        client.send(&SelectKnownPacksC2S { packs });
        let packets = read_all_registries(&mut client);
        let damage = packets
            .iter()
            .find(|packet| packet.registry_id == "minecraft:damage_type")
            .expect("damage_type registry packet");
        assert!(
            !damage.entries.iter().any(|entry| entry.id == "custommod:plasma"),
            "vanilla client must NOT receive custommod:plasma: {:?}",
            damage.entries.iter().map(|e| &e.id).collect::<Vec<_>>()
        );
        for (registry_id, entry_id) in [
            ("minecraft:worldgen/biome", "custommod:spatial_biome"),
            ("minecraft:enchantment", "custommod:soul_edge"),
        ] {
            let packet = packets
                .iter()
                .find(|packet| packet.registry_id == registry_id)
                .unwrap_or_else(|| panic!("missing registry packet {registry_id}"));
            assert!(
                !packet.entries.iter().any(|entry| entry.id == entry_id),
                "vanilla client must NOT receive {entry_id} in {registry_id}"
            );
        }
        for packet in &packets {
            for entry in &packet.entries {
                assert_ne!(entry.id, "custommod:plasma");
                if let Some(nbt) = &entry.nbt_data {
                    assert!(
                        !nbt.windows(6).any(|w| w == b"plasma"),
                        "vanilla client must not receive plasma NBT anywhere"
                    );
                }
            }
        }
    }

    server.shutdown();
    let _ = std::fs::remove_dir_all(&root);
}
