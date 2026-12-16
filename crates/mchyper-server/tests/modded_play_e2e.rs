//! Phase 17 Wave 17A end-to-end modded play proof over live TCP:
//! - Synthetic modpack folder with `testmod:copper_pipe` block/item/recipe,
//!   a compilable `.class` (`PipeTicker`), and a perf-mixin entry
//!   (`LightingEngineMixin`) suppressed by MC Hyper Trumps.
//! - Boots `DropInVanillaSession` with extracted `PackContentRegistry` and
//!   `NativeModExecutor` + `McRuntime`.
//! - Live modded TCP client negotiates `neoforge:register` (and `fabric:registry/sync`
//!   in a second proof), receives `ModdedRegistrySyncPayload`, completes
//!   11-registry Configuration + Play join, receives `UpdateRecipesS2C`,
//!   queries `/recipes testmod:copper_pipe`, opens `/chest` & chest block,
//!   clicks slots with strict item conservation (`dupes=0`), closes GUI,
//!   and verifies 100% byte-identical pack preservation.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use mchyper_proto::codec::{
    BlockPos as WireBlockPos, DEFAULT_MAX_PACKET_BYTES, RawFrame, encode_compressed_frame,
    encode_frame, read_compressed_frame_from, read_frame_from,
};
use mchyper_proto::modded_sync::{
    ClickContainerC2S, CloseContainerC2S, ContainerSetSlotS2C, ModdedRegistrySyncPayload,
    OpenScreenS2C, SyncLoader, UpdateRecipesS2C,
};
use mchyper_proto::packets::{
    AcknowledgeFinishConfiguration, ChunkDataPacket, FinishConfiguration, Handshake,
    LoginAcknowledged, LoginStart, LoginSuccess, Packet, ProtocolVersion, SetCenterChunk,
    SetCompression, SynchronizePlayerPosition,
};
use mchyper_proto::plugin_channel::{
    CustomPayloadPacket, decode_register_channels, encode_register_channels,
};
use mchyper_proto::vanilla_1_21_1::{
    AcknowledgeBlockChangeS2C, ChatCommandC2S, ChunkBatchFinishedS2C, ChunkBatchReceivedC2S,
    ChunkBatchStartS2C, ConfirmTeleportationC2S, GAME_EVENT_START_WAITING_FOR_LEVEL_CHUNKS,
    GameEventS2C, PlayKeepAliveC2S, PlayKeepAliveS2C, RegistryDataS2C, SelectKnownPacksC2S,
    SelectKnownPacksS2C, SetDefaultSpawnPositionS2C, SetHeldItemS2C, SystemChatMessageS2C,
    UpdateTagsS2C, UseItemOnC2S, VanillaPlayLoginS2C, full_vanilla_1_21_1_registries,
};
use mchyper_server::pack_runner::start_dropin_vanilla_server_with_options;
use mchyper_server::vanilla_session::{
    CHANNEL_FABRIC_REGISTRY_SYNC, CHANNEL_MINECRAFT_REGISTER, CHANNEL_NEOFORGE_REGISTER,
    CHEST_BLOCK_STATE, CONFIG_CUSTOM_PAYLOAD_C2S_ID, CONFIG_CUSTOM_PAYLOAD_S2C_ID,
    PLAY_KEEP_ALIVE_ID,
};

static NEXT_PACK_ID: AtomicU64 = AtomicU64::new(1);

fn temp_pack_root(tag: &str) -> PathBuf {
    let seq = NEXT_PACK_ID.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    std::env::temp_dir().join(format!(
        "mchyper-modded-e2e-{tag}-{}-{nanos}-{seq}",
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

struct CpBuilder {
    entries: Vec<Vec<u8>>,
}

impl CpBuilder {
    fn new() -> Self {
        Self {
            entries: vec![Vec::new()],
        }
    }

    fn add(&mut self, entry: Vec<u8>) -> u16 {
        if let Some(pos) = self.entries.iter().position(|e| *e == entry) {
            return u16::try_from(pos).expect("cp index fits u16");
        }
        self.entries.push(entry);
        u16::try_from(self.entries.len() - 1).expect("cp index fits u16")
    }

    fn utf8(&mut self, text: &str) -> u16 {
        let mut entry = vec![1u8];
        entry.extend_from_slice(
            &u16::try_from(text.len())
                .expect("utf8 len fits u16")
                .to_be_bytes(),
        );
        entry.extend_from_slice(text.as_bytes());
        self.add(entry)
    }

    fn class(&mut self, name: &str) -> u16 {
        let name_idx = self.utf8(name);
        let mut entry = vec![7u8];
        entry.extend_from_slice(&name_idx.to_be_bytes());
        self.add(entry)
    }
}

fn code_attribute(code: &[u8], max_stack: u16, max_locals: u16) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(&max_stack.to_be_bytes());
    body.extend_from_slice(&max_locals.to_be_bytes());
    body.extend_from_slice(
        &u32::try_from(code.len())
            .expect("code fits u32")
            .to_be_bytes(),
    );
    body.extend_from_slice(code);
    body.extend_from_slice(&0u16.to_be_bytes());
    body.extend_from_slice(&0u16.to_be_bytes());
    body
}

/// Real JVM class with `method_name()I` returning `const_val` (`0..=5` iconst).
fn single_method_class(class_name: &str, method_name: &str, return_const: u8) -> Vec<u8> {
    assert!(return_const <= 5, "iconst_0..=5 only");
    let mut cp = CpBuilder::new();
    let this_idx = cp.class(class_name);
    let super_idx = cp.class("java/lang/Object");
    let code_idx = cp.utf8("Code");
    let m_name = cp.utf8(method_name);
    let m_desc = cp.utf8("()I");
    // iconst_<n>; ireturn (0x03 + n, 0xAC)
    let attr = code_attribute(&[0x03 + return_const, 0xAC], 1, 0);

    let mut out = Vec::new();
    out.extend_from_slice(&0xCAFE_BABEu32.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&52u16.to_be_bytes());
    out.extend_from_slice(
        &u16::try_from(cp.entries.len())
            .expect("cp count fits u16")
            .to_be_bytes(),
    );
    for entry in cp.entries.iter().skip(1) {
        out.extend_from_slice(entry);
    }
    out.extend_from_slice(&0x0021u16.to_be_bytes());
    out.extend_from_slice(&this_idx.to_be_bytes());
    out.extend_from_slice(&super_idx.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&0x0009u16.to_be_bytes());
    out.extend_from_slice(&m_name.to_be_bytes());
    out.extend_from_slice(&m_desc.to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&code_idx.to_be_bytes());
    out.extend_from_slice(
        &u32::try_from(attr.len())
            .expect("attr fits u32")
            .to_be_bytes(),
    );
    out.extend_from_slice(&attr);
    out.extend_from_slice(&0u16.to_be_bytes());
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

fn build_synthetic_modpack(pack: &Path) {
    for sub in ["config", "mods"] {
        std::fs::create_dir_all(pack.join(sub)).expect("create pack dirs");
    }
    std::fs::write(
        pack.join("server.properties"),
        "motd=MC Hyper Modded E2E\nmax-players=24\nnetwork-compression-threshold=256\nlevel-name=world\nserver-port=25569\nonline-mode=false\n",
    )
    .expect("write server.properties");
    std::fs::write(pack.join("config/testmod.toml"), b"pipes=true\n").expect("write config");

    let ticker_class = single_method_class("com/example/testmod/PipeTicker", "val", 5);
    let suppressed_mixin_class =
        single_method_class("com/example/testmod/mixin/LightingEngineMixin", "tick", 3);

    let mod_jar = stored_zip(&[
        (
            "fabric.mod.json",
            br#"{"id":"testmod","version":"1.0.0","name":"TestMod","depends":{"minecraft":"1.21.1"}}"#,
        ),
        (
            "testmod.mixins.json",
            br#"{"required":true,"package":"com.example.testmod.mixin","compatibilityLevel":"JAVA_21","mixins":["LightingEngineMixin"]}"#,
        ),
        (
            "assets/testmod/blockstates/copper_pipe.json",
            br#"{"variants":{"":{"model":"testmod:block/copper_pipe"}}}"#,
        ),
        (
            "assets/testmod/models/item/copper_pipe.json",
            br#"{"parent":"testmod:block/copper_pipe"}"#,
        ),
        (
            "data/testmod/recipe/copper_pipe.json",
            br#"{"type":"minecraft:crafting_shaped","pattern":["III"],"key":{"I":{"item":"minecraft:copper_ingot"}},"result":{"id":"testmod:copper_pipe","count":1}}"#,
        ),
        ("com/example/testmod/PipeTicker.class", &ticker_class),
        (
            "com/example/testmod/mixin/LightingEngineMixin.class",
            &suppressed_mixin_class,
        ),
    ]);
    std::fs::write(pack.join("mods/testmod.jar"), &mod_jar).expect("write testmod.jar");
}

#[test]
fn modded_neoforge_registry_recipe_sync_gui_conservation_and_native_ticks() {
    let root = temp_pack_root("neoforge");
    let pack = root.join("pack");
    let cache_dir = root.join("aot-cache");
    build_synthetic_modpack(&pack);
    let before = pack_file_snapshot(&pack);

    let mut session = start_dropin_vanilla_server_with_options(
        &pack,
        Some("127.0.0.1:0"),
        Some(&cache_dir),
        None,
        4,
    )
    .expect("start drop-in modded session");

    // 1) Content registry & NativeModExecutor + McRuntime verification.
    assert!(
        session
            .content_registry()
            .blocks
            .contains(&"testmod:copper_pipe".to_owned()),
        "extracted blocks: {:?}",
        session.content_registry().blocks
    );
    assert!(
        session
            .content_registry()
            .items
            .contains(&"testmod:copper_pipe".to_owned()),
        "extracted items: {:?}",
        session.content_registry().items
    );
    assert!(
        session
            .content_registry()
            .recipes
            .iter()
            .any(|r| r.id == "testmod:copper_pipe" && r.result_item == "testmod:copper_pipe"),
        "extracted recipes: {:?}",
        session.content_registry().recipes
    );
    assert_eq!(
        session.native_executor().compiled_count(),
        1,
        "PipeTicker.val()I must compile natively while suppressed LightingEngineMixin is skipped"
    );
    assert_eq!(
        session.native_executor().suppressed_count(),
        1,
        "LightingEngineMixin must be suppressed by MC Hyper Trumps"
    );
    assert!(session.native_executor().total_native_bytes() > 0);
    let tick_reports = session.step_native_mod_ticks(5);
    assert_eq!(tick_reports.len(), 5);
    for (idx, report) in tick_reports.iter().enumerate() {
        assert_eq!(report.tick, idx as u64);
        assert_eq!(report.handlers_called, 1);
        assert_eq!(report.return_values, vec![5]);
    }

    // 2) Live TCP modded client advertising neoforge:register.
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
    let uuid = [0x33u8; 16];
    client.send(&LoginStart {
        name: "ModdedPipeTester".to_owned(),
        uuid,
    });
    let compression: SetCompression = client.read_typed();
    assert_eq!(compression.threshold, 256);
    client.threshold = Some(compression.threshold);
    let success: LoginSuccess = client.read_typed();
    assert_eq!(success.username, "ModdedPipeTester");
    client.send(&LoginAcknowledged);

    let packs: SelectKnownPacksS2C = client.read_typed();
    assert!(!packs.packs.is_empty());

    // Advertise neoforge:register -> receive minecraft:register ack + ModdedRegistrySyncPayload.
    let register = CustomPayloadPacket::new(
        CHANNEL_MINECRAFT_REGISTER,
        encode_register_channels(&[CHANNEL_NEOFORGE_REGISTER]),
    );
    client.send_raw(CONFIG_CUSTOM_PAYLOAD_C2S_ID, &register.encode());

    let ack_frame = client.read_raw();
    assert_eq!(ack_frame.packet_id, CONFIG_CUSTOM_PAYLOAD_S2C_ID);
    let ack_cp = CustomPayloadPacket::decode(&ack_frame.payload).expect("decode register ack");
    assert_eq!(ack_cp.channel, CHANNEL_MINECRAFT_REGISTER);
    assert_eq!(
        decode_register_channels(&ack_cp.data).expect("decode ack channels"),
        vec![CHANNEL_NEOFORGE_REGISTER.to_owned()]
    );

    let sync_frame = client.read_raw();
    assert_eq!(sync_frame.packet_id, CONFIG_CUSTOM_PAYLOAD_S2C_ID);
    let sync_payload = ModdedRegistrySyncPayload::from_custom_payload_bytes(&sync_frame.payload)
        .expect("decode ModdedRegistrySyncPayload");
    assert_eq!(sync_payload.loader, SyncLoader::NeoForge);
    let block_snapshot = sync_payload
        .snapshots
        .iter()
        .find(|s| s.registry_name == "minecraft:block")
        .expect("block snapshot");
    assert!(
        block_snapshot
            .entries
            .iter()
            .any(|e| e.name == "testmod:copper_pipe"),
        "block snapshot must contain testmod:copper_pipe: {:?}",
        block_snapshot.entries
    );
    let item_snapshot = sync_payload
        .snapshots
        .iter()
        .find(|s| s.registry_name == "minecraft:item")
        .expect("item snapshot");
    assert!(
        item_snapshot
            .entries
            .iter()
            .any(|e| e.name == "testmod:copper_pipe"),
        "item snapshot must contain testmod:copper_pipe: {:?}",
        item_snapshot.entries
    );

    // Finish 11-registry Configuration -> Play join.
    client.send(&SelectKnownPacksC2S { packs: packs.packs });
    for _ in 0..11 {
        let registry: RegistryDataS2C = client.read_typed();
        assert!(!registry.entries.is_empty());
    }
    let expected_ids: Vec<String> = full_vanilla_1_21_1_registries()
        .iter()
        .map(|r| r.registry_id.clone())
        .collect();
    assert_eq!(expected_ids.len(), 11);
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

    // Modded Play join packet right after PlayKeepAliveS2C: UpdateRecipesS2C (0x77).
    let update_recipes: UpdateRecipesS2C = client.read_typed();
    let copper_recipe = update_recipes
        .recipes
        .iter()
        .find(|r| r.id == "testmod:copper_pipe")
        .expect("UpdateRecipesS2C must include testmod:copper_pipe");
    assert_eq!(copper_recipe.result_item, "testmod:copper_pipe");
    assert_eq!(copper_recipe.result_count, 1);
    assert_eq!(copper_recipe.ingredients, vec!["minecraft:copper_ingot"]);

    client.send(&ConfirmTeleportationC2S {
        teleport_id: sync_pos.teleport_id,
    });
    client.send(&ChunkBatchReceivedC2S {
        chunks_per_tick: 5.0,
    });
    client.send(&PlayKeepAliveC2S {
        keep_alive_id: keep_alive.keep_alive_id,
    });
    wait_until("modded client confirmations", || {
        session.server().teleports_confirmed() >= 1
            && session.server().modded_registry_syncs_sent() >= 1
            && session.server().recipes_sent() >= 1
    });

    // 3) Live O(1) RecipeIndex query via /recipes testmod:copper_pipe.
    client.send(&ChatCommandC2S {
        command: "recipes testmod:copper_pipe".to_owned(),
    });
    let reply: SystemChatMessageS2C = client.read_typed();
    let reply_text = String::from_utf8_lossy(&reply.content_nbt);
    assert!(
        reply_text.contains("testmod:copper_pipe") && reply_text.contains("1 recipe(s)"),
        "expected recipe reply for testmod:copper_pipe, got: {reply_text}"
    );

    client.send(&ChatCommandC2S {
        command: "recipes missing:nothing".to_owned(),
    });
    let miss_reply: SystemChatMessageS2C = client.read_typed();
    let miss_text = String::from_utf8_lossy(&miss_reply.content_nbt);
    assert!(
        miss_text.contains("0 recipe(s)"),
        "missing recipe reply: {miss_text}"
    );

    // 4) Interactive chest GUI via /chest + pickup + move to slot 5 + conservation + close.
    client.send(&ChatCommandC2S {
        command: "chest".to_owned(),
    });
    let open: OpenScreenS2C = client.read_typed();
    let window_id = u8::try_from(open.window_id).expect("window_id fits u8");
    let slot0: ContainerSetSlotS2C = client.read_typed();
    let slot1: ContainerSetSlotS2C = client.read_typed();
    assert_eq!(i32::from(slot0.window_id), open.window_id);
    assert_eq!(slot0.slot, 0);
    assert_eq!(slot0.item_count, 16);
    assert_eq!(slot0.item_id, Some(1));
    assert_eq!(slot1.slot, 1);
    assert_eq!(slot1.item_count, 8);
    assert_eq!(slot1.item_id, Some(2));
    let initial_total = i64::from(slot0.item_count + slot1.item_count);
    assert_eq!(initial_total, 24);
    assert_eq!(
        session.server().last_container_total_items(),
        Some(initial_total)
    );

    // Pickup from slot 0.
    client.send(&ClickContainerC2S {
        window_id,
        state_id: slot0.state_id,
        slot: 0,
        button: 0,
        mode: 0,
        changed_slots: Vec::new(),
        carried_count: 0,
        carried_item_id: None,
    });
    let cleared_slot0: ContainerSetSlotS2C = client.read_typed();
    assert_eq!(cleared_slot0.slot, 0);
    assert_eq!(cleared_slot0.item_count, 0);
    assert_eq!(cleared_slot0.item_id, None);

    // Place onto slot 5.
    client.send(&ClickContainerC2S {
        window_id,
        state_id: cleared_slot0.state_id,
        slot: 5,
        button: 0,
        mode: 0,
        changed_slots: Vec::new(),
        carried_count: 0,
        carried_item_id: None,
    });
    let moved_slot5: ContainerSetSlotS2C = client.read_typed();
    assert_eq!(moved_slot5.slot, 5);
    assert_eq!(moved_slot5.item_count, 16);
    assert_eq!(moved_slot5.item_id, Some(1));
    assert_eq!(
        session.server().last_container_total_items(),
        Some(initial_total),
        "strict conservation: dupes=0, losses=0"
    );
    assert_eq!(session.server().container_clicks(), 2);

    // Out-of-range slot click must fail closed without mutating state.
    client.send(&ClickContainerC2S {
        window_id,
        state_id: moved_slot5.state_id,
        slot: 99,
        button: 0,
        mode: 0,
        changed_slots: Vec::new(),
        carried_count: 0,
        carried_item_id: None,
    });

    client.send(&CloseContainerC2S { window_id });
    wait_until("container close counted", || {
        session.server().containers_closed() >= 1
    });
    assert_eq!(session.server().container_clicks(), 2);
    assert_eq!(
        session.server().last_container_total_items(),
        Some(initial_total)
    );

    // 5) Interacting with a placed chest block via UseItemOnC2S also opens GUI.
    let chest_pos = WireBlockPos::new(2, 64, 2);
    session.server().set_block_state(chest_pos, CHEST_BLOCK_STATE);
    client.send(&UseItemOnC2S {
        hand: 0,
        location: chest_pos,
        face: 1,
        cursor_x: 0.5,
        cursor_y: 0.5,
        cursor_z: 0.5,
        inside_block: false,
        sequence: 19,
    });
    let ack: AcknowledgeBlockChangeS2C = client.read_typed();
    assert_eq!(ack.sequence, 19);
    let chest_open: OpenScreenS2C = client.read_typed();
    let _chest_slot0: ContainerSetSlotS2C = client.read_typed();
    let _chest_slot1: ContainerSetSlotS2C = client.read_typed();
    client.send(&CloseContainerC2S {
        window_id: u8::try_from(chest_open.window_id).expect("chest window_id fits u8"),
    });
    wait_until("second container close counted", || {
        session.server().containers_closed() >= 2
    });

    drop(client);
    session.shutdown();

    // 6) Pack directory must remain 100% byte-identical.
    assert_eq!(
        pack_file_snapshot(&pack),
        before,
        "pack folder must remain 100% byte-identical"
    );
    let removed = std::fs::remove_dir_all(&root);
    assert!(removed.is_ok(), "cleanup temp root: {removed:?}");
}

#[test]
fn modded_fabric_registry_sync_negotiation_e2e() {
    let root = temp_pack_root("fabric");
    let pack = root.join("pack");
    let cache_dir = root.join("aot-cache");
    build_synthetic_modpack(&pack);
    let before = pack_file_snapshot(&pack);

    let session = start_dropin_vanilla_server_with_options(
        &pack,
        Some("127.0.0.1:0"),
        Some(&cache_dir),
        None,
        0,
    )
    .expect("start drop-in session");

    let addr = session.addr();
    let chunk_count = session.server().chunk_packets().len();
    let mut client = ModdedClient::connect(addr);
    client.send(&Handshake {
        protocol_version: ProtocolVersion::V1_21_1.get(),
        server_addr: "127.0.0.1".to_owned(),
        server_port: addr.port(),
        next_state: 2,
    });
    client.send(&LoginStart {
        name: "FabricTester".to_owned(),
        uuid: [0x44u8; 16],
    });
    let compression: SetCompression = client.read_typed();
    client.threshold = Some(compression.threshold);
    let _success: LoginSuccess = client.read_typed();
    client.send(&LoginAcknowledged);
    let packs: SelectKnownPacksS2C = client.read_typed();

    let register = CustomPayloadPacket::new(
        CHANNEL_MINECRAFT_REGISTER,
        encode_register_channels(&[CHANNEL_FABRIC_REGISTRY_SYNC]),
    );
    client.send_raw(CONFIG_CUSTOM_PAYLOAD_C2S_ID, &register.encode());
    let ack_frame = client.read_raw();
    assert_eq!(ack_frame.packet_id, CONFIG_CUSTOM_PAYLOAD_S2C_ID);
    let sync_frame = client.read_raw();
    assert_eq!(sync_frame.packet_id, CONFIG_CUSTOM_PAYLOAD_S2C_ID);
    let sync_payload = ModdedRegistrySyncPayload::from_custom_payload_bytes(&sync_frame.payload)
        .expect("decode Fabric ModdedRegistrySyncPayload");
    assert_eq!(sync_payload.loader, SyncLoader::Fabric);
    assert!(
        sync_payload
            .snapshots
            .iter()
            .any(|s| s.entries.iter().any(|e| e.name == "testmod:copper_pipe"))
    );

    client.send(&SelectKnownPacksC2S { packs: packs.packs });
    for _ in 0..11 {
        let _reg: RegistryDataS2C = client.read_typed();
    }
    let _tags: UpdateTagsS2C = client.read_typed();
    let _finish: FinishConfiguration = client.read_typed();
    client.send(&AcknowledgeFinishConfiguration);

    let _login: VanillaPlayLoginS2C = client.read_typed();
    let _spawn: SetDefaultSpawnPositionS2C = client.read_typed();
    let _held: SetHeldItemS2C = client.read_typed();
    let _event: GameEventS2C = client.read_typed();
    let _center: SetCenterChunk = client.read_typed();
    let _bs: ChunkBatchStartS2C = client.read_typed();
    for _ in 0..chunk_count {
        let _c: ChunkDataPacket = client.read_typed();
    }
    let _bf: ChunkBatchFinishedS2C = client.read_typed();
    let _sync: SynchronizePlayerPosition = client.read_typed();
    let _ka: PlayKeepAliveS2C = client.read_typed();
    let recipes: UpdateRecipesS2C = client.read_typed();
    assert!(recipes.recipes.iter().any(|r| r.id == "testmod:copper_pipe"));

    drop(client);
    session.shutdown();
    assert_eq!(pack_file_snapshot(&pack), before);
    let removed = std::fs::remove_dir_all(&root);
    assert!(removed.is_ok(), "cleanup temp root: {removed:?}");
}
