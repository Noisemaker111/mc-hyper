//! Phase 21 Wave 21B end-to-end live KubeJS recipe patcher proof:
//! - Builds a synthetic modpack folder with `mods/base-mod.jar` shipping
//!   `base:old_gear` + `base:iron_plate` recipes and
//!   `kubejs/server_scripts/progression.js` removing `base:old_gear` and
//!   adding `2x custom:hyper_core` from `base:iron_plate`.
//! - Boots `DropInVanillaSession` and verifies `kubejs_recipes_removed() == 1`
//!   and `kubejs_recipes_added() == 1` (cold and warm `MCHREG01` cache).
//! - Connects a live NeoForge 1.21.1 TCP client, verifies `UpdateRecipesS2C`
//!   includes `custom:hyper_core` + `base:iron_plate` and excludes
//!   `base:old_gear`, queries `/recipes custom:hyper_core`,
//!   `/recipes base:old_gear`, and `/recipes base:iron_plate`, and confirms
//!   the modpack directory remains 100% byte-identical.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use mchyper_proto::codec::{
    DEFAULT_MAX_PACKET_BYTES, RawFrame, encode_compressed_frame, encode_frame,
    read_compressed_frame_from, read_frame_from,
};
use mchyper_proto::modded_sync::{ModdedRegistrySyncPayload, SyncLoader, UpdateRecipesS2C};
use mchyper_proto::packets::{
    AcknowledgeFinishConfiguration, ChunkDataPacket, FinishConfiguration, Handshake,
    LoginAcknowledged, LoginStart, LoginSuccess, Packet, ProtocolVersion, SetCenterChunk,
    SetCompression, SynchronizePlayerPosition,
};
use mchyper_proto::plugin_channel::{
    CustomPayloadPacket, decode_register_channels, encode_register_channels,
};
use mchyper_proto::vanilla_1_21_1::{
    ChatCommandC2S, ChunkBatchFinishedS2C, ChunkBatchReceivedC2S, ChunkBatchStartS2C,
    ConfirmTeleportationC2S, GAME_EVENT_START_WAITING_FOR_LEVEL_CHUNKS, GameEventS2C,
    PlayKeepAliveC2S, PlayKeepAliveS2C, RegistryDataS2C, SelectKnownPacksC2S, SelectKnownPacksS2C,
    SetDefaultSpawnPositionS2C, SetHeldItemS2C, SystemChatMessageS2C, UpdateTagsS2C,
    VanillaPlayLoginS2C,
};
use mchyper_server::pack_runner::start_dropin_vanilla_server_with_options;
use mchyper_server::vanilla_session::{
    CHANNEL_MINECRAFT_REGISTER, CHANNEL_NEOFORGE_REGISTER, CONFIG_CUSTOM_PAYLOAD_C2S_ID,
    CONFIG_CUSTOM_PAYLOAD_S2C_ID, PLAY_KEEP_ALIVE_ID,
};

static NEXT_PACK_ID: AtomicU64 = AtomicU64::new(1);

fn temp_pack_root(tag: &str) -> PathBuf {
    let seq = NEXT_PACK_ID.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    std::env::temp_dir().join(format!(
        "mchyper-kubejs-e2e-{tag}-{}-{nanos}-{seq}",
        std::process::id()
    ))
}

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

fn stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut local = Vec::new();
    let mut central = Vec::new();
    for &(name, data) in entries {
        let offset = u32::try_from(local.len()).expect("zip offset fits u32");
        let name_bytes = name.as_bytes();
        let name_len = u16::try_from(name_bytes.len()).expect("name fits u16");
        let size = u32::try_from(data.len()).expect("entry fits u32");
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
    out
}

fn walk_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk_files(&path, out);
        } else {
            out.push(path);
        }
    }
}

fn pack_file_snapshot(pack: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = Vec::new();
    walk_files(pack, &mut files);
    files.sort();
    files
        .into_iter()
        .map(|path| {
            let rel = path.strip_prefix(pack).expect("under pack").to_path_buf();
            let bytes = std::fs::read(&path).expect("read pack file");
            (rel, bytes)
        })
        .collect()
}

struct ModdedClient {
    stream: TcpStream,
    threshold: Option<i32>,
}

impl ModdedClient {
    fn connect(addr: SocketAddr) -> Self {
        let stream = TcpStream::connect(addr).expect("connect modded client");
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

fn build_synthetic_kubejs_pack(pack: &Path) {
    for sub in ["mods", "kubejs/server_scripts"] {
        std::fs::create_dir_all(pack.join(sub)).expect("create pack dirs");
    }
    std::fs::write(
        pack.join("server.properties"),
        "motd=MC Hyper KubeJS E2E\nmax-players=16\nnetwork-compression-threshold=256\nlevel-name=world\nserver-port=25577\nonline-mode=false\n",
    )
    .expect("write server.properties");

    let mod_jar = stored_zip(&[
        (
            "META-INF/neoforge.mods.toml",
            b"modLoader=\"javafml\"\nloaderVersion=\"[4,)\"\n[[mods]]\nmodId=\"base\"\nversion=\"1.0.0\"\n",
        ),
        (
            "assets/base/models/item/old_gear.json",
            br#"{"parent":"minecraft:item/generated"}"#,
        ),
        (
            "assets/base/models/item/iron_plate.json",
            br#"{"parent":"minecraft:item/generated"}"#,
        ),
        (
            "data/base/recipe/old_gear.json",
            br#"{"type":"minecraft:crafting_shaped","pattern":["II"],"key":{"I":{"item":"minecraft:iron_ingot"}},"result":{"id":"base:old_gear","count":1}}"#,
        ),
        (
            "data/base/recipe/iron_plate.json",
            br#"{"type":"minecraft:crafting_shaped","pattern":["II"],"key":{"I":{"item":"minecraft:iron_ingot"}},"result":{"id":"base:iron_plate","count":1}}"#,
        ),
    ]);
    std::fs::write(pack.join("mods/base-mod.jar"), &mod_jar).expect("write base-mod.jar");

    std::fs::write(
        pack.join("kubejs/server_scripts/progression.js"),
        concat!(
            "ServerEvents.recipes(event => {\n",
            "    event.remove({ output: 'base:old_gear' });\n",
            "    event.shaped('2x custom:hyper_core', ['AAA'], { A: 'base:iron_plate' });\n",
            "});\n",
        ),
    )
    .expect("write progression.js");
}

#[test]
fn kubejs_live_recipe_patching_syncs_and_queries_over_neoforge_tcp() {
    let root = temp_pack_root("live");
    let pack = root.join("pack");
    let cache_dir = root.join("aot-cache");
    build_synthetic_kubejs_pack(&pack);
    let before = pack_file_snapshot(&pack);

    // Cold boot: extracts PackContentRegistry + applies KubeJS scripts.
    let session = start_dropin_vanilla_server_with_options(
        &pack,
        Some("127.0.0.1:0"),
        Some(&cache_dir),
        None,
        0,
    )
    .expect("start drop-in session with KubeJS");

    assert_eq!(session.kubejs_recipes_removed(), 1);
    assert_eq!(session.kubejs_recipes_added(), 1);
    let pack_recipes = session
        .content_registry()
        .recipes
        .iter()
        .filter(|r| r.id.starts_with("base:") || r.id.starts_with("custom:") || r.result_item.starts_with("base:") || r.result_item.starts_with("custom:"))
        .count();
    assert_eq!(pack_recipes, 2, "expected 2 surviving synthetic pack recipes");
    assert!(
        session
            .banner()
            .contains("kubejs_removed=1 kubejs_added=1"),
        "startup banner must report KubeJS counts: {}",
        session.banner()
    );
    assert!(
        !session
            .content_registry()
            .recipes
            .iter()
            .any(|r| r.result_item == "base:old_gear"),
        "base:old_gear must be removed from PackContentRegistry"
    );
    assert!(
        session
            .content_registry()
            .recipes
            .iter()
            .any(|r| r.result_item == "custom:hyper_core" && r.result_count == 2),
        "custom:hyper_core must be added to PackContentRegistry"
    );

    // Connect live NeoForge 1.21.1 TCP client.
    let addr = session.addr();
    let chunk_count = session.server().chunk_packets().len();
    assert!(chunk_count > 0);
    let mut client = ModdedClient::connect(addr);

    client.send(&Handshake {
        protocol_version: ProtocolVersion::V1_21_1.get(),
        server_addr: "127.0.0.1".to_owned(),
        server_port: addr.port(),
        next_state: 2,
    });
    client.send(&LoginStart {
        name: "KubeJsTester".to_owned(),
        uuid: [0x44u8; 16],
    });
    let compression: SetCompression = client.read_typed();
    assert_eq!(compression.threshold, 256);
    client.threshold = Some(compression.threshold);
    let success: LoginSuccess = client.read_typed();
    assert_eq!(success.username, "KubeJsTester");
    client.send(&LoginAcknowledged);

    let packs: SelectKnownPacksS2C = client.read_typed();
    let register = CustomPayloadPacket::new(
        CHANNEL_MINECRAFT_REGISTER,
        encode_register_channels(&[CHANNEL_NEOFORGE_REGISTER]),
    );
    client.send_raw(CONFIG_CUSTOM_PAYLOAD_C2S_ID, &register.encode());

    let ack_frame = client.read_raw();
    assert_eq!(ack_frame.packet_id, CONFIG_CUSTOM_PAYLOAD_S2C_ID);
    let ack_cp = CustomPayloadPacket::decode(&ack_frame.payload).expect("decode register ack");
    assert_eq!(
        decode_register_channels(&ack_cp.data).expect("decode ack channels"),
        vec![CHANNEL_NEOFORGE_REGISTER.to_owned()]
    );

    let sync_frame = client.read_raw();
    assert_eq!(sync_frame.packet_id, CONFIG_CUSTOM_PAYLOAD_S2C_ID);
    let sync_payload = ModdedRegistrySyncPayload::from_custom_payload_bytes(&sync_frame.payload)
        .expect("decode ModdedRegistrySyncPayload");
    assert_eq!(sync_payload.loader, SyncLoader::NeoForge);

    client.send(&SelectKnownPacksC2S { packs: packs.packs });
    for _ in 0..11 {
        let _registry: RegistryDataS2C = client.read_typed();
    }
    let _tags: UpdateTagsS2C = client.read_typed();
    let _finish: FinishConfiguration = client.read_typed();
    client.send(&AcknowledgeFinishConfiguration);

    let _play_login: VanillaPlayLoginS2C = client.read_typed();
    let _spawn: SetDefaultSpawnPositionS2C = client.read_typed();
    let _held: SetHeldItemS2C = client.read_typed();
    let game_event: GameEventS2C = client.read_typed();
    assert_eq!(game_event.event, GAME_EVENT_START_WAITING_FOR_LEVEL_CHUNKS);
    let _center: SetCenterChunk = client.read_typed();
    let _batch_start: ChunkBatchStartS2C = client.read_typed();
    for _ in 0..chunk_count {
        let _chunk: ChunkDataPacket = client.read_typed();
    }
    let _batch_finished: ChunkBatchFinishedS2C = client.read_typed();
    let sync_pos: SynchronizePlayerPosition = client.read_typed();
    let keep_alive: PlayKeepAliveS2C = client.read_typed();
    assert_eq!(keep_alive.keep_alive_id, PLAY_KEEP_ALIVE_ID);

    // Verify UpdateRecipesS2C reflects live KubeJS edits.
    let update_recipes: UpdateRecipesS2C = client.read_typed();
    assert!(
        !update_recipes
            .recipes
            .iter()
            .any(|r| r.result_item == "base:old_gear" || r.id == "base:old_gear"),
        "UpdateRecipesS2C must NOT include removed base:old_gear: {:?}",
        update_recipes.recipes
    );
    let hyper_core = update_recipes
        .recipes
        .iter()
        .find(|r| r.result_item == "custom:hyper_core")
        .expect("UpdateRecipesS2C must include KubeJS-added custom:hyper_core");
    assert_eq!(hyper_core.result_count, 2);
    assert_eq!(hyper_core.ingredients, vec!["base:iron_plate"]);
    assert!(
        update_recipes
            .recipes
            .iter()
            .any(|r| r.result_item == "base:iron_plate"),
        "UpdateRecipesS2C must keep base:iron_plate"
    );

    client.send(&ConfirmTeleportationC2S {
        teleport_id: sync_pos.teleport_id,
    });
    client.send(&ChunkBatchReceivedC2S {
        chunks_per_tick: 5.0,
    });
    client.send(&PlayKeepAliveC2S {
        keep_alive_id: keep_alive.keep_alive_id,
    });
    wait_until("kubejs modded client confirmations", || {
        session.server().teleports_confirmed() >= 1 && session.server().recipes_sent() >= 1
    });

    // Live /recipes custom:hyper_core -> finds 1 matching recipe.
    client.send(&ChatCommandC2S {
        command: "recipes custom:hyper_core".to_owned(),
    });
    let added_reply: SystemChatMessageS2C = client.read_typed();
    let added_text = String::from_utf8_lossy(&added_reply.content_nbt);
    assert!(
        added_text.contains("custom:hyper_core") && added_text.contains("1 recipe(s)"),
        "expected 1 recipe for custom:hyper_core, got: {added_text}"
    );

    // Live /recipes base:old_gear -> confirms 0 matching recipes.
    client.send(&ChatCommandC2S {
        command: "recipes base:old_gear".to_owned(),
    });
    let removed_reply: SystemChatMessageS2C = client.read_typed();
    let removed_text = String::from_utf8_lossy(&removed_reply.content_nbt);
    assert!(
        removed_text.contains("base:old_gear") && removed_text.contains("0 recipe(s)"),
        "expected 0 recipes for removed base:old_gear, got: {removed_text}"
    );

    // Live /recipes base:iron_plate -> finds kept recipe.
    client.send(&ChatCommandC2S {
        command: "recipes base:iron_plate".to_owned(),
    });
    let kept_reply: SystemChatMessageS2C = client.read_typed();
    let kept_text = String::from_utf8_lossy(&kept_reply.content_nbt);
    assert!(
        kept_text.contains("base:iron_plate") && kept_text.contains("1 recipe(s)"),
        "expected 1 recipe for kept base:iron_plate, got: {kept_text}"
    );

    drop(client);
    session.shutdown();

    // Warm-cache reboot: MCHREG01 hits disk cache, KubeJS still patches live in-memory.
    let session2 = start_dropin_vanilla_server_with_options(
        &pack,
        Some("127.0.0.1:0"),
        Some(&cache_dir),
        None,
        0,
    )
    .expect("warm reboot with KubeJS");
    assert!(session2.content_cache_hit());
    assert_eq!(session2.kubejs_recipes_removed(), 1);
    assert_eq!(session2.kubejs_recipes_added(), 1);
    assert!(
        session2
            .content_registry()
            .recipes
            .iter()
            .any(|r| r.result_item == "custom:hyper_core")
    );
    assert!(
        !session2
            .content_registry()
            .recipes
            .iter()
            .any(|r| r.result_item == "base:old_gear")
    );
    session2.shutdown();

    // Verify 100% byte-identical pack preservation.
    let after = pack_file_snapshot(&pack);
    assert_eq!(after, before, "pack directory must remain 100% byte-identical");

    std::fs::remove_dir_all(&root).expect("remove temp kubejs pack root");
}
