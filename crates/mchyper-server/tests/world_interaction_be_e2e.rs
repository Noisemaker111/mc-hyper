//! Phase 22 Wave 22B live end-to-end proof for:
//! 1. Hydrating real `.mca` `BlockEntityStore` entries at startup (`VanillaSessionServer`).
//! 2. Handling 1.21.1 Play world-interaction packets (`SwingArmC2S`,
//!    `PlayerCommandC2S`, `InteractEntityC2S`, `SetCreativeModeSlotC2S`) without
//!    disconnecting and exposing read-only counters/state.
//! 3. Opening a real hydrated modded chest at `(4, 64, 4)` via `UseItemOnC2S` ->
//!    `AcknowledgeBlockChangeS2C` + `OpenScreenS2C` + `ContainerSetContentS2C`
//!    (with real 32 items in slot 0) + `BlockEntityDataS2C` (valid anonymous NBT
//!    with custom `UpgradeModules`).
//! 4. Moving the 32 items from slot 0 to slot 2 via `ClickContainerC2S` with strict
//!    conservation (`dupes=0`), closing, flushing via `/save-all` (and via clean
//!    `shutdown()`), and verifying via `BlockEntityStore::load_from_region_dir` +
//!    raw `RegionFile` / `diff_nbt` that:
//!    - slot 2 now holds 32 items (`total_items == 32`, `dupes == 0`)
//!    - custom `UpgradeModules` NBT and the untouched chunk are 100% bit-identical
//!    - `save_world = false` control performs zero disk writes.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use mchyper_core::BlockPos;
use mchyper_proto::codec::{
    BlockPos as WireBlockPos, DEFAULT_MAX_PACKET_BYTES, RawFrame, encode_compressed_frame,
    encode_frame, read_compressed_frame_from, read_frame_from,
};
use mchyper_proto::interaction_1_21_1::{
    BlockEntityDataS2C, ContainerSetContentS2C, HAND_MAIN, InteractAction, InteractEntityC2S,
    PlayerCommandC2S, SetCreativeModeSlotC2S, SwingArmC2S, WireSlot,
};
use mchyper_proto::modded_sync::{
    ClickContainerC2S, CloseContainerC2S, ContainerSetSlotS2C, OpenScreenS2C,
};
use mchyper_proto::packets::{
    AcknowledgeFinishConfiguration, ChunkDataPacket, FinishConfiguration, Handshake,
    LoginAcknowledged, LoginStart, LoginSuccess, Packet, SetCenterChunk, SetCompression,
    SynchronizePlayerPosition,
};
use mchyper_proto::vanilla_1_21_1::{
    AcknowledgeBlockChangeS2C, ChatCommandC2S, ChunkBatchFinishedS2C, ChunkBatchReceivedC2S,
    ChunkBatchStartS2C, ConfirmTeleportationC2S, GameEventS2C, PROTOCOL_1_21_1, PlayKeepAliveC2S,
    PlayKeepAliveS2C, RegistryDataS2C, SelectKnownPacksC2S, SelectKnownPacksS2C,
    SetDefaultSpawnPositionS2C, SetHeldItemS2C, SystemChatMessageS2C, UpdateTagsS2C, UseItemOnC2S,
    VanillaPlayLoginS2C, validate_anonymous_nbt,
};
use mchyper_server::vanilla_session::{VanillaSessionConfig, VanillaSessionServer};
use mchyper_world::SECTION_VOLUME;
use mchyper_world::block_entities::BlockEntityStore;
use mchyper_world::mca::{
    CHUNK_SLOTS, COMPRESSION_GZIP, COMPRESSION_NONE, COMPRESSION_ZLIB, RegionChunk, RegionFile,
    SECTOR_BYTES,
};
use mchyper_world::nbt::{NbtCompound, NbtList, NbtRoot, NbtTag, diff_nbt};
use mchyper_world::palette::{bits_per_entry_for_palette, pack_section_indices};

static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(1);

struct TempRoot(PathBuf);

impl Drop for TempRoot {
    fn drop(&mut self) {
        if let Err(err) = std::fs::remove_dir_all(&self.0) {
            eprintln!("temp cleanup for {} failed: {err}", self.0.display());
        }
    }
}

fn temp_root(tag: &str) -> TempRoot {
    let seq = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let path = std::env::temp_dir().join(format!(
        "mchyper-world-interaction-be-{tag}-{}-{nanos}-{seq}",
        std::process::id()
    ));
    std::fs::create_dir_all(&path).expect("create temp root");
    TempRoot(path)
}

fn compound(entries: Vec<(&str, NbtTag)>) -> NbtTag {
    let mut c = NbtCompound::new();
    for (k, v) in entries {
        c.insert(k, v);
    }
    NbtTag::Compound(c)
}

fn palette_entry_tag(name: &str, props: &[(&str, &str)]) -> NbtTag {
    let mut c = NbtCompound::new();
    c.insert("Name", NbtTag::String(name.to_owned()));
    if !props.is_empty() {
        let mut p = NbtCompound::new();
        for (k, v) in props {
            p.insert(k, NbtTag::String((*v).to_owned()));
        }
        c.insert("Properties", NbtTag::Compound(p));
    }
    NbtTag::Compound(c)
}

fn section_with_palette(
    y: i8,
    palette: Vec<NbtTag>,
    indices: Option<[u16; SECTION_VOLUME]>,
) -> NbtTag {
    let mut block_states = NbtCompound::new();
    let len = palette.len();
    block_states.insert("palette", NbtTag::List(NbtList::new(10, palette)));
    if let Some(idx) = indices
        && len > 1
    {
        let bits = bits_per_entry_for_palette(len);
        block_states.insert(
            "data",
            NbtTag::LongArray(pack_section_indices(&idx, bits)),
        );
    }
    let mut section = NbtCompound::new();
    section.insert("Y", NbtTag::Byte(y));
    section.insert("block_states", NbtTag::Compound(block_states));
    section.insert(
        "BlockLight",
        NbtTag::ByteArray(vec![0x77; SECTION_VOLUME / 2]),
    );
    NbtTag::Compound(section)
}

fn build_upgrade_modules_tag() -> NbtTag {
    compound(vec![
        ("CapacityTier", NbtTag::Int(4)),
        ("AutoSort", NbtTag::Byte(1)),
        (
            "FilterRules",
            NbtTag::List(NbtList::new(
                8,
                vec![
                    NbtTag::String("testmod:flux_crystal".to_owned()),
                    NbtTag::String("minecraft:stone".to_owned()),
                ],
            )),
        ),
        ("Checksum", NbtTag::Long(0x0123_4567_89AB_CDEF)),
    ])
}

fn build_modded_chest_world(world_dir: &Path) -> PathBuf {
    let region_dir = world_dir.join("region");
    std::fs::create_dir_all(&region_dir).expect("create region dir");

    // Chunk (0, 0): contains a real modded chest at (4, 64, 4) with 32 items in slot 0
    // + custom `UpgradeModules` NBT tag.
    let chest_item = compound(vec![
        ("Slot", NbtTag::Byte(0)),
        ("id", NbtTag::String("testmod:flux_crystal".to_owned())),
        ("count", NbtTag::Int(32)),
        (
            "components",
            compound(vec![("testmod:purity", NbtTag::Int(99))]),
        ),
    ]);
    let chest_entity = compound(vec![
        ("id", NbtTag::String("minecraft:chest".to_owned())),
        ("x", NbtTag::Int(4)),
        ("y", NbtTag::Int(64)),
        ("z", NbtTag::Int(4)),
        ("keepPacked", NbtTag::Byte(0)),
        ("Items", NbtTag::List(NbtList::new(10, vec![chest_item]))),
        ("UpgradeModules", build_upgrade_modules_tag()),
    ]);

    let mut chunk0_indices = [0u16; SECTION_VOLUME];
    // Put minecraft:chest (palette index 1) at local (4, 0, 4) in section Y=4 (world Y=64).
    chunk0_indices[4 + 4 * 16] = 1;
    let chunk0_sections = vec![
        section_with_palette(0, vec![palette_entry_tag("minecraft:stone", &[])], None),
        section_with_palette(
            4,
            vec![
                palette_entry_tag("minecraft:air", &[]),
                palette_entry_tag("minecraft:chest", &[("facing", "north")]),
            ],
            Some(chunk0_indices),
        ),
    ];

    let mut root0 = NbtCompound::new();
    root0.insert("DataVersion", NbtTag::Int(3955));
    root0.insert("xPos", NbtTag::Int(0));
    root0.insert("yPos", NbtTag::Int(-4));
    root0.insert("zPos", NbtTag::Int(0));
    root0.insert("Status", NbtTag::String("minecraft:full".to_owned()));
    root0.insert("InhabitedTime", NbtTag::Long(12_345));
    root0.insert("sections", NbtTag::List(NbtList::new(10, chunk0_sections)));
    root0.insert(
        "block_entities",
        NbtTag::List(NbtList::new(10, vec![chest_entity])),
    );

    // Chunk (1, 0): untouched chunk with custom NeoForgeData and no block entities.
    let chunk1_sections = vec![section_with_palette(
        0,
        vec![palette_entry_tag("minecraft:grass_block", &[])],
        None,
    )];
    let mut root1 = NbtCompound::new();
    root1.insert("DataVersion", NbtTag::Int(3955));
    root1.insert("xPos", NbtTag::Int(1));
    root1.insert("yPos", NbtTag::Int(-4));
    root1.insert("zPos", NbtTag::Int(0));
    root1.insert("Status", NbtTag::String("minecraft:full".to_owned()));
    root1.insert("InhabitedTime", NbtTag::Long(99_999));
    root1.insert("sections", NbtTag::List(NbtList::new(10, chunk1_sections)));
    root1.insert(
        "NeoForgeData",
        compound(vec![("Marker", NbtTag::String("untouched_chunk_1_0".to_owned()))]),
    );

    let mut region = RegionFile::new();
    region.chunks[0] = Some(RegionChunk {
        index: 0,
        timestamp: 1000,
        compression: COMPRESSION_ZLIB,
        root: NbtRoot {
            name: String::new(),
            value: root0,
        },
    });
    region.timestamps[0] = 1000;
    region.chunks[1] = Some(RegionChunk {
        index: 1,
        timestamp: 2000,
        compression: COMPRESSION_ZLIB,
        root: NbtRoot {
            name: String::new(),
            value: root1,
        },
    });
    region.timestamps[1] = 2000;
    let mca_path = region_dir.join("r.0.0.mca");
    std::fs::write(&mca_path, region.to_bytes().expect("encode r.0.0.mca")).expect("write mca");
    mca_path
}

fn raw_slot_payloads(mca_bytes: &[u8]) -> BTreeMap<usize, (u8, Vec<u8>)> {
    let mut out = BTreeMap::new();
    for idx in 0..CHUNK_SLOTS {
        let loc = idx * 4;
        let offset = (u32::from(mca_bytes[loc]) << 16)
            | (u32::from(mca_bytes[loc + 1]) << 8)
            | u32::from(mca_bytes[loc + 2]);
        let sectors = mca_bytes[loc + 3];
        if offset == 0 && sectors == 0 {
            continue;
        }
        let start = offset as usize * SECTOR_BYTES;
        let len = u32::from_be_bytes([
            mca_bytes[start],
            mca_bytes[start + 1],
            mca_bytes[start + 2],
            mca_bytes[start + 3],
        ]) as usize;
        let compression = mca_bytes[start + 4];
        assert!(matches!(
            compression,
            COMPRESSION_GZIP | COMPRESSION_ZLIB | COMPRESSION_NONE
        ));
        out.insert(
            idx,
            (compression, mca_bytes[start + 5..start + 4 + len].to_vec()),
        );
    }
    out
}

fn wait_until(label: &str, mut cond: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if cond() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for {label}");
}

struct LiveClient {
    stream: TcpStream,
    threshold: Option<i32>,
}

impl LiveClient {
    fn connect(addr: SocketAddr) -> Self {
        let stream = TcpStream::connect(addr).expect("connect to VanillaSessionServer");
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .expect("set read timeout");
        stream
            .set_write_timeout(Some(Duration::from_secs(10)))
            .expect("set write timeout");
        stream.set_nodelay(true).expect("set nodelay");
        Self {
            stream,
            threshold: None,
        }
    }

    fn send<P: Packet>(&mut self, packet: &P) {
        let frame = match self.threshold {
            Some(thr) => encode_compressed_frame(P::ID, &packet.encode(), thr).expect("encode"),
            None => encode_frame(P::ID, &packet.encode()),
        };
        self.stream.write_all(&frame).expect("write packet");
        self.stream.flush().expect("flush packet");
    }

    fn read_frame(&mut self) -> RawFrame {
        match self.threshold {
            Some(thr) => read_compressed_frame_from(&mut self.stream, thr, DEFAULT_MAX_PACKET_BYTES)
                .expect("read compressed frame"),
            None => {
                read_frame_from(&mut self.stream, DEFAULT_MAX_PACKET_BYTES).expect("read raw frame")
            }
        }
    }

    fn read_typed<P: Packet>(&mut self) -> P {
        let frame = self.read_frame();
        assert_eq!(
            frame.packet_id,
            P::ID,
            "expected packet id 0x{:02X}, got 0x{:02X}",
            P::ID,
            frame.packet_id
        );
        P::decode(&frame.payload).expect("decode expected packet")
    }

    fn join_play(&mut self, addr: SocketAddr, chunk_count: usize, username: &str) -> i32 {
        self.send(&Handshake {
            protocol_version: PROTOCOL_1_21_1,
            server_addr: addr.ip().to_string(),
            server_port: addr.port(),
            next_state: 2,
        });
        self.send(&LoginStart {
            name: username.to_owned(),
            uuid: [0x42; 16],
        });
        let comp: SetCompression = self.read_typed();
        self.threshold = Some(comp.threshold);
        let _login_ok: LoginSuccess = self.read_typed();
        self.send(&LoginAcknowledged);

        let _known_packs: SelectKnownPacksS2C = self.read_typed();
        self.send(&SelectKnownPacksC2S { packs: Vec::new() });
        for _ in 0..11 {
            let _: RegistryDataS2C = self.read_typed();
        }
        let _tags: UpdateTagsS2C = self.read_typed();
        let _finish: FinishConfiguration = self.read_typed();
        self.send(&AcknowledgeFinishConfiguration);

        let play_login: VanillaPlayLoginS2C = self.read_typed();
        let _spawn: SetDefaultSpawnPositionS2C = self.read_typed();
        let _held: SetHeldItemS2C = self.read_typed();
        let _game_event: GameEventS2C = self.read_typed();
        let _center: SetCenterChunk = self.read_typed();
        let _batch_start: ChunkBatchStartS2C = self.read_typed();
        for _ in 0..chunk_count {
            let _: ChunkDataPacket = self.read_typed();
        }
        let _batch_end: ChunkBatchFinishedS2C = self.read_typed();
        let pos_sync: SynchronizePlayerPosition = self.read_typed();
        let keep_alive: PlayKeepAliveS2C = self.read_typed();

        self.send(&ConfirmTeleportationC2S {
            teleport_id: pos_sync.teleport_id,
        });
        self.send(&ChunkBatchReceivedC2S {
            chunks_per_tick: 20.0,
        });
        self.send(&PlayKeepAliveC2S {
            keep_alive_id: keep_alive.keep_alive_id,
        });
        play_login.entity_id
    }
}

fn find_chest_record(
    store: &BlockEntityStore,
    pos: BlockPos,
) -> &mchyper_world::block_entities::BlockEntityRecord {
    store
        .get(pos)
        .unwrap_or_else(|| panic!("expected chest block entity at {pos:?}"))
}

#[test]
fn hydrated_modded_chest_interaction_cow_save_and_readonly_control() {
    let root = temp_root("e2e");
    let world = root.0.join("world");
    let mca_path = build_modded_chest_world(&world);
    let region_dir = world.join("region");

    let before_bytes = std::fs::read(&mca_path).expect("read initial mca");
    let before_raw_slots = raw_slot_payloads(&before_bytes);
    let before_region = RegionFile::from_bytes(&before_bytes).expect("parse initial mca");
    let before_chunk0 = before_region.chunk(0).expect("chunk (0,0)");
    let before_be_list = before_chunk0
        .root
        .value
        .get("block_entities")
        .and_then(|tag| match tag {
            NbtTag::List(list) => Some(list),
            _ => None,
        })
        .expect("chunk 0 block_entities");
    let NbtTag::Compound(before_chest_compound) = &before_be_list.items[0] else {
        panic!("expected chest compound");
    };
    let before_upgrade_modules = before_chest_compound
        .get("UpgradeModules")
        .expect("UpgradeModules tag")
        .clone();

    let chest_pos = BlockPos::new(4, 64, 4);
    let chest_wire_pos = WireBlockPos::new(4, 64, 4);

    // -----------------------------------------------------------------
    // Boot #1: save_world = true, real hydrated BlockEntity + world interaction loop
    // -----------------------------------------------------------------
    let server1 = VanillaSessionServer::start_with_config(VanillaSessionConfig {
        world_dir: Some(world.clone()),
        save_world: true,
        ..VanillaSessionConfig::default()
    })
    .expect("start server1");

    assert_eq!(
        server1.hydrated_block_entities(),
        1,
        "must hydrate exactly 1 real block entity from .mca"
    );

    let addr1 = server1.addr();
    let chunk_count1 = server1.chunk_packets().len();
    let mut client1 = LiveClient::connect(addr1);
    let entity_id = client1.join_play(addr1, chunk_count1, "ChestTester");

    // 1) World interaction packets: SwingArm, PlayerCommand (sneak), InteractEntity, SetCreativeModeSlot
    client1.send(&SwingArmC2S { hand: HAND_MAIN });
    client1.send(&PlayerCommandC2S {
        entity_id,
        action_id: 0, // Start sneaking
        jump_boost: 0,
    });
    client1.send(&InteractEntityC2S {
        entity_id: entity_id + 1,
        action: InteractAction::Attack,
        sneaking: true,
    });
    client1.send(&SetCreativeModeSlotC2S {
        slot: 36,
        item: WireSlot::new(16, 1),
    });

    wait_until("all 4 interaction counters increment", || {
        server1.arm_swings() == 1
            && server1.player_commands() == 1
            && server1.entity_interactions() == 1
            && server1.creative_slot_updates() == 1
    });
    assert!(server1.any_player_sneaking(), "sneaking state must update");
    assert_eq!(server1.creative_slot(36), Some(WireSlot::new(16, 1)));

    // 2) Open real hydrated chest at (4, 64, 4)
    client1.send(&UseItemOnC2S {
        hand: HAND_MAIN,
        location: chest_wire_pos,
        face: 1,
        cursor_x: 0.5,
        cursor_y: 0.5,
        cursor_z: 0.5,
        inside_block: false,
        sequence: 7,
    });
    let ack: AcknowledgeBlockChangeS2C = client1.read_typed();
    assert_eq!(ack.sequence, 7);

    let open: OpenScreenS2C = client1.read_typed();
    let window_id = u8::try_from(open.window_id).expect("window_id fits u8");
    let content: ContainerSetContentS2C = client1.read_typed();
    assert_eq!(content.window_id, window_id);
    assert_eq!(content.slots.len(), 27);
    assert_eq!(content.slots[0].count, 32);
    let crystal_wire_id = content.slots[0].item_id.expect("slot 0 item_id");
    assert!(content.slots[1..].iter().all(|s| s.count == 0));

    let be_data: BlockEntityDataS2C = client1.read_typed();
    assert_eq!(be_data.location, chest_wire_pos);
    assert_eq!(be_data.block_entity_type, 1);
    validate_anonymous_nbt(&be_data.nbt_data).expect("BlockEntityDataS2C anonymous NBT must be valid");
    assert!(
        be_data
            .nbt_data
            .windows(b"UpgradeModules".len())
            .any(|w| w == b"UpgradeModules"),
        "BlockEntityDataS2C must carry UpgradeModules custom NBT"
    );

    // 3) Move the 32 items from slot 0 to slot 2 via ClickContainerC2S (strict conservation)
    client1.send(&ClickContainerC2S {
        window_id,
        state_id: content.state_id,
        slot: 0,
        button: 0,
        mode: 0,
        changed_slots: Vec::new(),
        carried_count: 0,
        carried_item_id: None,
    });
    let slot0_cleared: ContainerSetSlotS2C = client1.read_typed();
    assert_eq!((slot0_cleared.slot, slot0_cleared.item_count), (0, 0));

    client1.send(&ClickContainerC2S {
        window_id,
        state_id: slot0_cleared.state_id,
        slot: 2,
        button: 0,
        mode: 0,
        changed_slots: Vec::new(),
        carried_count: 0,
        carried_item_id: None,
    });
    let slot2_placed: ContainerSetSlotS2C = client1.read_typed();
    assert_eq!(
        (slot2_placed.slot, slot2_placed.item_count, slot2_placed.item_id),
        (2, 32, Some(crystal_wire_id))
    );
    assert_eq!(server1.last_container_total_items(), Some(32));

    // Close container -> /save-all -> disconnect & shutdown
    client1.send(&CloseContainerC2S { window_id });
    wait_until("container close counted", || server1.containers_closed() == 1);

    client1.send(&ChatCommandC2S {
        command: "save-all".to_owned(),
    });
    let save_reply: SystemChatMessageS2C = client1.read_typed();
    let save_text = String::from_utf8_lossy(&save_reply.content_nbt);
    assert!(
        save_text.contains("block_entities=1"),
        "expected block_entities=1 in /save-all reply, got: {save_text}"
    );

    drop(client1);
    server1.shutdown();

    // 4) Re-open .mca directly via BlockEntityStore::load_from_region_dir & raw NBT diff
    let rehydrated =
        BlockEntityStore::load_from_region_dir(&region_dir, 256).expect("rehydrate saved mca");
    assert_eq!(rehydrated.len(), 1);
    assert_eq!(rehydrated.total_items(), 32, "dupes=0, losses=0");

    let saved_chest = find_chest_record(&rehydrated, chest_pos);
    assert_eq!(saved_chest.items.len(), 1);
    assert_eq!(saved_chest.items[0].slot, 2);
    assert_eq!(saved_chest.items[0].id, "testmod:flux_crystal");
    assert_eq!(saved_chest.items[0].count, 32);

    let after_bytes = std::fs::read(&mca_path).expect("read saved mca");
    let after_raw_slots = raw_slot_payloads(&after_bytes);
    // Untouched chunk (slot 1) raw compressed bytes must be 100% bit-identical.
    assert_eq!(
        after_raw_slots.get(&1),
        before_raw_slots.get(&1),
        "untouched chunk (1,0) must remain 100% bit-identical"
    );

    let after_region = RegionFile::from_bytes(&after_bytes).expect("parse saved mca");
    let after_chunk0 = after_region.chunk(0).expect("chunk (0,0) after save");
    let after_be_list = after_chunk0
        .root
        .value
        .get("block_entities")
        .and_then(|tag| match tag {
            NbtTag::List(list) => Some(list),
            _ => None,
        })
        .expect("saved block_entities");
    let NbtTag::Compound(after_chest_compound) = &after_be_list.items[0] else {
        panic!("expected saved chest compound");
    };
    let after_upgrade_modules = after_chest_compound
        .get("UpgradeModules")
        .expect("UpgradeModules tag preserved");
    assert_eq!(
        diff_nbt(
            &before_upgrade_modules,
            after_upgrade_modules,
            "UpgradeModules"
        ),
        None,
        "UpgradeModules custom NBT must have unexpected_diffs == 0"
    );

    // -----------------------------------------------------------------
    // Boot #2: save_world = false control must leave .mca 100% byte-identical
    // -----------------------------------------------------------------
    let server2 = VanillaSessionServer::start_with_config(VanillaSessionConfig {
        world_dir: Some(world.clone()),
        save_world: false,
        ..VanillaSessionConfig::default()
    })
    .expect("start server2 (read-only)");
    assert_eq!(server2.hydrated_block_entities(), 1);

    let addr2 = server2.addr();
    let chunk_count2 = server2.chunk_packets().len();
    let mut client2 = LiveClient::connect(addr2);
    client2.join_play(addr2, chunk_count2, "ReadOnlyTester");

    client2.send(&UseItemOnC2S {
        hand: HAND_MAIN,
        location: chest_wire_pos,
        face: 1,
        cursor_x: 0.5,
        cursor_y: 0.5,
        cursor_z: 0.5,
        inside_block: false,
        sequence: 1,
    });
    let _: AcknowledgeBlockChangeS2C = client2.read_typed();
    let open2: OpenScreenS2C = client2.read_typed();
    let win2 = u8::try_from(open2.window_id).expect("win2 fits u8");
    let content2: ContainerSetContentS2C = client2.read_typed();
    assert_eq!(content2.slots[2].count, 32, "must see persisted slot 2");
    let _: BlockEntityDataS2C = client2.read_typed();

    // Move slot 2 -> slot 5 in memory while save_world = false
    client2.send(&ClickContainerC2S {
        window_id: win2,
        state_id: content2.state_id,
        slot: 2,
        button: 0,
        mode: 0,
        changed_slots: Vec::new(),
        carried_count: 0,
        carried_item_id: None,
    });
    let upd2: ContainerSetSlotS2C = client2.read_typed();
    client2.send(&ClickContainerC2S {
        window_id: win2,
        state_id: upd2.state_id,
        slot: 5,
        button: 0,
        mode: 0,
        changed_slots: Vec::new(),
        carried_count: 0,
        carried_item_id: None,
    });
    let _: ContainerSetSlotS2C = client2.read_typed();
    client2.send(&CloseContainerC2S { window_id: win2 });
    client2.send(&ChatCommandC2S {
        command: "save-all".to_owned(),
    });
    let ro_reply: SystemChatMessageS2C = client2.read_typed();
    let ro_text = String::from_utf8_lossy(&ro_reply.content_nbt);
    assert!(
        ro_text.contains("read-only mode"),
        "expected read-only reply, got: {ro_text}"
    );

    drop(client2);
    server2.shutdown();

    let after_ro_bytes = std::fs::read(&mca_path).expect("read mca after read-only boot");
    assert_eq!(
        after_ro_bytes, after_bytes,
        "save_world=false must leave .mca 100% byte-identical"
    );

    // -----------------------------------------------------------------
    // Boot #3: save_world = true auto-flushes modified BlockEntity on clean shutdown()
    // -----------------------------------------------------------------
    let server3 = VanillaSessionServer::start_with_config(VanillaSessionConfig {
        world_dir: Some(world.clone()),
        save_world: true,
        ..VanillaSessionConfig::default()
    })
    .expect("start server3");
    let addr3 = server3.addr();
    let chunk_count3 = server3.chunk_packets().len();
    let mut client3 = LiveClient::connect(addr3);
    client3.join_play(addr3, chunk_count3, "ShutdownFlusher");

    client3.send(&UseItemOnC2S {
        hand: HAND_MAIN,
        location: chest_wire_pos,
        face: 1,
        cursor_x: 0.5,
        cursor_y: 0.5,
        cursor_z: 0.5,
        inside_block: false,
        sequence: 1,
    });
    let _: AcknowledgeBlockChangeS2C = client3.read_typed();
    let open3: OpenScreenS2C = client3.read_typed();
    let win3 = u8::try_from(open3.window_id).expect("win3 fits u8");
    let content3: ContainerSetContentS2C = client3.read_typed();
    let _: BlockEntityDataS2C = client3.read_typed();

    client3.send(&ClickContainerC2S {
        window_id: win3,
        state_id: content3.state_id,
        slot: 2,
        button: 0,
        mode: 0,
        changed_slots: Vec::new(),
        carried_count: 0,
        carried_item_id: None,
    });
    let upd3: ContainerSetSlotS2C = client3.read_typed();
    client3.send(&ClickContainerC2S {
        window_id: win3,
        state_id: upd3.state_id,
        slot: 7,
        button: 0,
        mode: 0,
        changed_slots: Vec::new(),
        carried_count: 0,
        carried_item_id: None,
    });
    let _: ContainerSetSlotS2C = client3.read_typed();
    client3.send(&CloseContainerC2S { window_id: win3 });
    wait_until("boot3 container close counted", || {
        server3.containers_closed() == 1
    });

    drop(client3);
    server3.shutdown();

    let rehydrated3 =
        BlockEntityStore::load_from_region_dir(&region_dir, 256).expect("rehydrate after shutdown");
    assert_eq!(rehydrated3.total_items(), 32);
    let saved_chest3 = find_chest_record(&rehydrated3, chest_pos);
    assert_eq!(saved_chest3.items.len(), 1);
    assert_eq!(saved_chest3.items[0].slot, 7);
    assert_eq!(saved_chest3.items[0].id, "testmod:flux_crystal");
    assert_eq!(saved_chest3.items[0].count, 32);
}
