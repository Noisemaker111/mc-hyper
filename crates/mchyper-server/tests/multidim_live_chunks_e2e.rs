//! Phase 27 Wave 27C live end-to-end proofs for:
//! 1. Lazy `MultiDimWorld` `.mca` chunk streaming on `/dim <target>` (`RespawnS2C`
//!    -> `SetCenterChunk` -> `ChunkBatchStartS2C` -> real `ChunkDataPacket`s ->
//!    `ChunkBatchFinishedS2C` -> `SynchronizePlayerPosition` -> chat confirmation).
//! 2. Per-dimension block mutation & BlockEntity tracking across Overworld and
//!    Nether with single-transaction atomic CoW persistence via
//!    `WorldSaveCoordinator::flush_world_atomic` on `/save-all` and shutdown.

use std::io::Write as _;
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use mchyper_core::BlockPos;
use mchyper_proto::codec::{
    BlockPos as WireBlockPos, DEFAULT_MAX_PACKET_BYTES, RawFrame, encode_compressed_frame,
    encode_frame, read_compressed_frame_from, read_frame_from,
};
use mchyper_proto::interaction_1_21_1::{
    BlockEntityDataS2C, ContainerSetContentS2C, HAND_MAIN,
};
use mchyper_proto::legacy_1_12_2::RespawnS2C;
use mchyper_proto::modded_sync::{
    ClickContainerC2S, CloseContainerC2S, ContainerSetSlotS2C, OpenScreenS2C,
};
use mchyper_proto::packets::{
    AcknowledgeFinishConfiguration, BlockUpdate, ChunkDataPacket, FinishConfiguration, Handshake,
    LoginAcknowledged, LoginStart, LoginSuccess, Packet, ProtocolVersion, SetCenterChunk,
    SetCompression, SynchronizePlayerPosition,
};
use mchyper_proto::vanilla_1_21_1::{
    AcknowledgeBlockChangeS2C, ChatCommandC2S, ChunkBatchFinishedS2C, ChunkBatchReceivedC2S,
    ChunkBatchStartS2C, ConfirmTeleportationC2S, GameEventS2C, PlayKeepAliveC2S, PlayKeepAliveS2C,
    RegistryDataS2C, SelectKnownPacksC2S, SelectKnownPacksS2C, SetDefaultSpawnPositionS2C,
    SetHeldItemS2C, SystemChatMessageS2C, UpdateTagsS2C, UseItemOnC2S, VanillaPlayLoginS2C,
};
use mchyper_server::vanilla_session::{VanillaSessionConfig, VanillaSessionServer};
use mchyper_world::SECTION_VOLUME;
use mchyper_world::block_entities::BlockEntityStore;
use mchyper_world::chunk::ChunkColumn;
use mchyper_world::mca::{COMPRESSION_ZLIB, RegionChunk, RegionFile};
use mchyper_world::nbt::{NbtCompound, NbtList, NbtRoot, NbtTag, diff_nbt};
use mchyper_world::palette::{bits_per_entry_for_palette, pack_section_indices};

const NETHERRACK_WIRE_STATE_ID: i32 = 5849;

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
        "mchyper-multidim-live-{tag}-{}-{nanos}-{seq}",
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

fn build_chunk_root(
    cx: i32,
    cz: i32,
    sections: Vec<NbtTag>,
    block_entities: Vec<NbtTag>,
    marker: &str,
) -> NbtRoot {
    let mut root = NbtCompound::new();
    root.insert("DataVersion", NbtTag::Int(3955));
    root.insert("xPos", NbtTag::Int(cx));
    root.insert("yPos", NbtTag::Int(-4));
    root.insert("zPos", NbtTag::Int(cz));
    root.insert("Status", NbtTag::String("minecraft:full".to_owned()));
    root.insert("InhabitedTime", NbtTag::Long(10_000));
    root.insert("sections", NbtTag::List(NbtList::new(10, sections)));
    if !block_entities.is_empty() {
        root.insert(
            "block_entities",
            NbtTag::List(NbtList::new(10, block_entities)),
        );
    }
    root.insert(
        "NeoForgeData",
        compound(vec![("Marker", NbtTag::String(marker.to_owned()))]),
    );
    NbtRoot {
        name: String::new(),
        value: root,
    }
}

fn write_two_chunk_region(mca_path: &Path, chunk0_root: NbtRoot, chunk1_root: NbtRoot) {
    if let Some(parent) = mca_path.parent() {
        std::fs::create_dir_all(parent).expect("create region parent");
    }
    let mut region = RegionFile::new();
    region.chunks[0] = Some(RegionChunk {
        index: 0,
        timestamp: 1000,
        compression: COMPRESSION_ZLIB,
        root: chunk0_root,
    });
    region.timestamps[0] = 1000;
    region.chunks[1] = Some(RegionChunk {
        index: 1,
        timestamp: 2000,
        compression: COMPRESSION_ZLIB,
        root: chunk1_root,
    });
    region.timestamps[1] = 2000;
    std::fs::write(mca_path, region.to_bytes().expect("encode mca")).expect("write mca");
}

fn build_nether_upgrade_tag() -> NbtTag {
    compound(vec![
        ("ThermalTier", NbtTag::Int(3)),
        ("PortalTag", NbtTag::String("nether_vault".to_owned())),
    ])
}

struct MultiDimWorldFixture {
    world_dir: PathBuf,
    overworld_mca: PathBuf,
    nether_mca: PathBuf,
    overworld_untouched_chunk1: NbtRoot,
    nether_untouched_chunk1: NbtRoot,
}

fn build_multidim_world(world_dir: &Path, include_nether_chest: bool) -> MultiDimWorldFixture {
    // Overworld chunk (0, 0): stone floor at Y=0, air at Y=4 (world Y=64..79).
    let ow_chunk0 = build_chunk_root(
        0,
        0,
        vec![
            section_with_palette(0, vec![palette_entry_tag("minecraft:stone", &[])], None),
            section_with_palette(4, vec![palette_entry_tag("minecraft:air", &[])], None),
        ],
        Vec::new(),
        "overworld_chunk_0_0",
    );
    let ow_chunk1 = build_chunk_root(
        1,
        0,
        vec![section_with_palette(
            0,
            vec![palette_entry_tag("minecraft:grass_block", &[])],
            None,
        )],
        Vec::new(),
        "overworld_untouched_1_0",
    );
    let overworld_mca = world_dir.join("region").join("r.0.0.mca");
    write_two_chunk_region(&overworld_mca, ow_chunk0, ow_chunk1.clone());

    // Nether chunk (0, 0): netherrack floor in Y=0 and netherrack block at (3, 64, 3)
    // in Y=4 (plus optional chest at (6, 64, 6)), leaving (2, 65, 2) air for placement.
    let mut nether_y4_indices = [0u16; SECTION_VOLUME];
    // local (3, 0, 3) -> 3 + 3*16 = 51 -> netherrack (palette 1)
    nether_y4_indices[3 + 3 * 16] = 1;
    let mut nether_y4_palette = vec![
        palette_entry_tag("minecraft:air", &[]),
        palette_entry_tag("minecraft:netherrack", &[]),
    ];
    let mut nether_bes = Vec::new();
    if include_nether_chest {
        nether_y4_palette.push(palette_entry_tag("minecraft:chest", &[("facing", "south")]));
        // local (6, 0, 6) -> 6 + 6*16 = 102 -> chest (palette 2)
        nether_y4_indices[6 + 6 * 16] = 2;
        let chest_item = compound(vec![
            ("Slot", NbtTag::Byte(0)),
            ("id", NbtTag::String("testmod:nether_core".to_owned())),
            ("count", NbtTag::Int(16)),
        ]);
        nether_bes.push(compound(vec![
            ("id", NbtTag::String("minecraft:chest".to_owned())),
            ("x", NbtTag::Int(6)),
            ("y", NbtTag::Int(64)),
            ("z", NbtTag::Int(6)),
            ("keepPacked", NbtTag::Byte(0)),
            ("Items", NbtTag::List(NbtList::new(10, vec![chest_item]))),
            ("NetherVaultMeta", build_nether_upgrade_tag()),
        ]));
    }

    let nether_chunk0 = build_chunk_root(
        0,
        0,
        vec![
            section_with_palette(
                0,
                vec![palette_entry_tag("minecraft:netherrack", &[])],
                None,
            ),
            section_with_palette(4, nether_y4_palette, Some(nether_y4_indices)),
        ],
        nether_bes,
        "nether_chunk_0_0",
    );
    let nether_chunk1 = build_chunk_root(
        1,
        0,
        vec![section_with_palette(
            0,
            vec![palette_entry_tag("minecraft:netherrack", &[])],
            None,
        )],
        Vec::new(),
        "nether_untouched_1_0",
    );
    let nether_mca = world_dir.join("DIM-1").join("region").join("r.0.0.mca");
    write_two_chunk_region(&nether_mca, nether_chunk0, nether_chunk1.clone());

    MultiDimWorldFixture {
        world_dir: world_dir.to_path_buf(),
        overworld_mca,
        nether_mca,
        overworld_untouched_chunk1: ow_chunk1,
        nether_untouched_chunk1: nether_chunk1,
    }
}

fn find_tmp_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            find_tmp_files(&path, out);
        } else if path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|name| name.contains(".tmp"))
        {
            out.push(path);
        }
    }
}

fn read_varint(bytes: &[u8], pos: &mut usize) -> i32 {
    let mut val = 0i32;
    let mut shift = 0u32;
    loop {
        let byte = bytes[*pos];
        *pos += 1;
        val |= i32::from(byte & 0x7F) << shift;
        if byte & 0x80 == 0 {
            return val;
        }
        shift += 7;
    }
}

/// Checks whether a serialized `ChunkDataPacket::section_data` payload contains
/// a specific block state id in any single-valued or paletted section.
fn chunk_wire_contains_state_id(section_data: &[u8], target_state_id: i32) -> bool {
    let mut pos = 0usize;
    while pos + 3 <= section_data.len() {
        // 2-byte big-endian non_air_count
        pos += 2;
        let bpe = section_data[pos];
        pos += 1;
        if bpe == 0 {
            let state_id = read_varint(section_data, &mut pos);
            if state_id == target_state_id {
                return true;
            }
            let data_len = usize::try_from(read_varint(section_data, &mut pos)).unwrap_or(0);
            pos += data_len * 8;
        } else if bpe <= 8 {
            let palette_len = usize::try_from(read_varint(section_data, &mut pos)).unwrap_or(0);
            for _ in 0..palette_len {
                let state_id = read_varint(section_data, &mut pos);
                if state_id == target_state_id {
                    return true;
                }
            }
            let data_len = usize::try_from(read_varint(section_data, &mut pos)).unwrap_or(0);
            pos += data_len * 8;
        } else {
            let data_len = usize::try_from(read_varint(section_data, &mut pos)).unwrap_or(0);
            pos += data_len * 8;
        }
        // Biome container (single-valued: bpe=0, varint, varint(0))
        if pos >= section_data.len() {
            break;
        }
        let biome_bpe = section_data[pos];
        pos += 1;
        if biome_bpe == 0 {
            let _biome_id = read_varint(section_data, &mut pos);
            let biome_len = usize::try_from(read_varint(section_data, &mut pos)).unwrap_or(0);
            pos += biome_len * 8;
        } else if biome_bpe <= 3 {
            let palette_len = usize::try_from(read_varint(section_data, &mut pos)).unwrap_or(0);
            for _ in 0..palette_len {
                let _biome_entry = read_varint(section_data, &mut pos);
            }
            let biome_len = usize::try_from(read_varint(section_data, &mut pos)).unwrap_or(0);
            pos += biome_len * 8;
        } else {
            let biome_len = usize::try_from(read_varint(section_data, &mut pos)).unwrap_or(0);
            pos += biome_len * 8;
        }
    }
    false
}

struct WireClient {
    stream: TcpStream,
    threshold: Option<i32>,
}

impl WireClient {
    fn connect(addr: SocketAddr) -> Self {
        let stream = TcpStream::connect(addr).expect("connect to VanillaSessionServer");
        stream
            .set_read_timeout(Some(Duration::from_secs(15)))
            .expect("set read timeout");
        stream
            .set_write_timeout(Some(Duration::from_secs(15)))
            .expect("set write timeout");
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
        self.stream.write_all(&frame).expect("write packet");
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
        P::decode(&frame.payload).expect("decode typed packet")
    }

    fn disconnect(self) {
        if let Err(err) = self.stream.shutdown(Shutdown::Both) {
            eprintln!("client socket shutdown warning: {err}");
        }
    }
}

fn chat_text(packet: &SystemChatMessageS2C) -> String {
    String::from_utf8_lossy(&packet.content_nbt).into_owned()
}

fn join_1_21_1_client(
    addr: SocketAddr,
    chunk_count: usize,
    username: &str,
    uuid: [u8; 16],
) -> WireClient {
    let mut client = WireClient::connect(addr);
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
    assert_eq!(compression.threshold, 256);
    client.threshold = Some(compression.threshold);

    let login_success: LoginSuccess = client.read_typed();
    assert_eq!(login_success.username, username);
    client.send(&LoginAcknowledged);

    let _known_packs: SelectKnownPacksS2C = client.read_typed();
    client.send(&SelectKnownPacksC2S { packs: Vec::new() });

    for _ in 0..11 {
        let _reg: RegistryDataS2C = client.read_typed();
    }
    let _tags: UpdateTagsS2C = client.read_typed();
    let _finish: FinishConfiguration = client.read_typed();
    client.send(&AcknowledgeFinishConfiguration);

    let _play_login: VanillaPlayLoginS2C = client.read_typed();
    let _spawn_pos: SetDefaultSpawnPositionS2C = client.read_typed();
    let _held: SetHeldItemS2C = client.read_typed();
    let _game_event: GameEventS2C = client.read_typed();
    let _center: SetCenterChunk = client.read_typed();
    let _batch_start: ChunkBatchStartS2C = client.read_typed();
    for _ in 0..chunk_count {
        let _chunk: ChunkDataPacket = client.read_typed();
    }
    let batch_end: ChunkBatchFinishedS2C = client.read_typed();
    assert_eq!(
        batch_end.batch_size,
        i32::try_from(chunk_count).unwrap_or(i32::MAX)
    );
    let sync: SynchronizePlayerPosition = client.read_typed();
    let keep_alive: PlayKeepAliveS2C = client.read_typed();

    client.send(&ConfirmTeleportationC2S {
        teleport_id: sync.teleport_id,
    });
    client.send(&ChunkBatchReceivedC2S {
        chunks_per_tick: 16.0,
    });
    client.send(&PlayKeepAliveC2S {
        keep_alive_id: keep_alive.keep_alive_id,
    });

    client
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

#[test]
fn live_dim_portal_streams_real_nether_mca_chunks_and_saves_both_dims_atomically() {
    let temp = temp_root("nether-stream-save");
    let fixture = build_multidim_world(&temp.0, false);

    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig {
        world_dir: Some(fixture.world_dir.clone()),
        save_world: true,
        ..VanillaSessionConfig::default()
    })
    .expect("start VanillaSessionServer");

    let mut client = join_1_21_1_client(
        server.addr(),
        server.chunk_packets().len(),
        "DimStreamer",
        [0x44u8; 16],
    );

    // 1) Place stone in Overworld at (4, 65, 4).
    let ow_pos = WireBlockPos::new(4, 65, 4);
    client.send(&UseItemOnC2S {
        hand: HAND_MAIN,
        location: ow_pos,
        face: 1,
        cursor_x: 0.5,
        cursor_y: 1.0,
        cursor_z: 0.5,
        inside_block: false,
        sequence: 1,
    });
    let ack_ow: AcknowledgeBlockChangeS2C = client.read_typed();
    assert_eq!(ack_ow.sequence, 1);
    let upd_ow: BlockUpdate = client.read_typed();
    assert_eq!((upd_ow.pos, upd_ow.block_state_id), (ow_pos, 1));

    // 2) Switch to Nether via /dim nether and assert real .mca chunk burst!
    client.send(&ChatCommandC2S {
        command: "dim nether".to_owned(),
    });
    let respawn: RespawnS2C = client.read_typed();
    assert_eq!(respawn.dimension_type, 1);
    assert_eq!(respawn.dimension_name, "minecraft:the_nether");

    let center: SetCenterChunk = client.read_typed();
    assert_eq!((center.chunk_x, center.chunk_z), (0, 0));

    let _batch_start: ChunkBatchStartS2C = client.read_typed();
    let mut streamed_chunks = Vec::new();
    let batch_size = loop {
        let frame = client.read_raw();
        if frame.packet_id == ChunkDataPacket::ID {
            let chunk_pkt = ChunkDataPacket::decode(&frame.payload).expect("decode ChunkDataPacket");
            streamed_chunks.push(chunk_pkt);
        } else if frame.packet_id == ChunkBatchFinishedS2C::ID {
            let finished = ChunkBatchFinishedS2C::decode(&frame.payload)
                .expect("decode ChunkBatchFinishedS2C");
            break finished.batch_size;
        } else {
            panic!(
                "unexpected packet id {:#x} during Nether chunk batch",
                frame.packet_id
            );
        }
    };
    assert!(
        !streamed_chunks.is_empty(),
        "expected at least 1 real ChunkDataPacket streamed from Nether"
    );
    assert_eq!(
        usize::try_from(batch_size).unwrap_or(0),
        streamed_chunks.len(),
        "ChunkBatchFinishedS2C batch_size must match streamed ChunkDataPacket count"
    );
    assert!(
        streamed_chunks
            .iter()
            .any(|pkt| chunk_wire_contains_state_id(&pkt.section_data, NETHERRACK_WIRE_STATE_ID)),
        "streamed Nether ChunkDataPacket must carry real minecraft:netherrack state id {NETHERRACK_WIRE_STATE_ID}"
    );

    let sync_pos: SynchronizePlayerPosition = client.read_typed();
    assert_eq!((sync_pos.x, sync_pos.y, sync_pos.z), (0.0, 82.0, 0.0));
    let chat_reply: SystemChatMessageS2C = client.read_typed();
    assert!(
        chat_text(&chat_reply).contains("minecraft:the_nether"),
        "expected Nether confirmation chat, got: {}",
        chat_text(&chat_reply)
    );
    assert!(
        server.dim_chunks_streamed() >= 1,
        "server.dim_chunks_streamed() must be >= 1, got {}",
        server.dim_chunks_streamed()
    );

    // 3) Place stone in Nether at (2, 65, 2) and flush both dimensions via /save-all.
    let nether_pos = WireBlockPos::new(2, 65, 2);
    client.send(&UseItemOnC2S {
        hand: HAND_MAIN,
        location: nether_pos,
        face: 1,
        cursor_x: 0.5,
        cursor_y: 1.0,
        cursor_z: 0.5,
        inside_block: false,
        sequence: 2,
    });
    let ack_nether: AcknowledgeBlockChangeS2C = client.read_typed();
    assert_eq!(ack_nether.sequence, 2);
    let upd_nether: BlockUpdate = client.read_typed();
    assert_eq!((upd_nether.pos, upd_nether.block_state_id), (nether_pos, 1));

    client.send(&ChatCommandC2S {
        command: "save-all".to_owned(),
    });
    let save_chat: SystemChatMessageS2C = client.read_typed();
    let save_text = chat_text(&save_chat);
    assert!(
        save_text.contains("blocks=2") && save_text.contains("chunks=2"),
        "expected /save-all to flush both Overworld and Nether atomically, got: {save_text}"
    );

    let mut tmp_files = Vec::new();
    find_tmp_files(&fixture.world_dir, &mut tmp_files);
    assert!(
        tmp_files.is_empty(),
        "zero .tmp files must remain after atomic save, found: {tmp_files:?}"
    );

    client.disconnect();
    server.shutdown();

    // 4) Re-read BOTH Overworld and Nether .mca files from disk and verify exact persistence
    //    plus zero unexpected diffs on untouched chunks.
    let saved_ow_region =
        RegionFile::from_bytes(&std::fs::read(&fixture.overworld_mca).expect("read Overworld mca"))
            .expect("parse Overworld mca");
    let ow_chunk0 = ChunkColumn::from_nbt(&saved_ow_region.chunk(0).expect("OW chunk 0").root)
        .expect("decode OW chunk 0");
    assert_eq!(
        ow_chunk0.get_block_at(4, 65, 4).map(|b| b.name.as_str()),
        Some("minecraft:stone"),
        "Overworld block at (4, 65, 4) must persist"
    );
    let ow_chunk1_after = &saved_ow_region.chunk(1).expect("OW chunk 1").root;
    let ow_diff = diff_nbt(
        &NbtTag::Compound(fixture.overworld_untouched_chunk1.value),
        &NbtTag::Compound(ow_chunk1_after.value.clone()),
        "overworld_chunk1",
    );
    assert!(
        ow_diff.is_none(),
        "untouched Overworld chunk (1,0) must have unexpected_diffs == 0, got: {ow_diff:?}"
    );

    let saved_nether_region =
        RegionFile::from_bytes(&std::fs::read(&fixture.nether_mca).expect("read Nether mca"))
            .expect("parse Nether mca");
    let nether_chunk0 =
        ChunkColumn::from_nbt(&saved_nether_region.chunk(0).expect("Nether chunk 0").root)
            .expect("decode Nether chunk 0");
    assert_eq!(
        nether_chunk0.get_block_at(2, 65, 2).map(|b| b.name.as_str()),
        Some("minecraft:stone"),
        "Nether block at (2, 65, 2) must persist"
    );
    assert_eq!(
        nether_chunk0.get_block_at(3, 64, 3).map(|b| b.name.as_str()),
        Some("minecraft:netherrack"),
        "existing Nether block at (3, 64, 3) must remain intact"
    );
    let nether_chunk1_after = &saved_nether_region.chunk(1).expect("Nether chunk 1").root;
    let nether_diff = diff_nbt(
        &NbtTag::Compound(fixture.nether_untouched_chunk1.value),
        &NbtTag::Compound(nether_chunk1_after.value.clone()),
        "nether_chunk1",
    );
    assert!(
        nether_diff.is_none(),
        "untouched Nether chunk (1,0) must have unexpected_diffs == 0, got: {nether_diff:?}"
    );
}

#[test]
fn live_dim_hydrates_nether_block_entity_and_flushes_on_shutdown() {
    let temp = temp_root("nether-be-shutdown");
    let fixture = build_multidim_world(&temp.0, true);

    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig {
        world_dir: Some(fixture.world_dir.clone()),
        save_world: true,
        ..VanillaSessionConfig::default()
    })
    .expect("start VanillaSessionServer");

    assert_eq!(server.hydrated_block_entities(), 0);
    let mut client = join_1_21_1_client(
        server.addr(),
        server.chunk_packets().len(),
        "NetherChestTester",
        [0x55u8; 16],
    );

    client.send(&ChatCommandC2S {
        command: "dim nether".to_owned(),
    });
    let _respawn: RespawnS2C = client.read_typed();
    let _center: SetCenterChunk = client.read_typed();
    let _batch_start: ChunkBatchStartS2C = client.read_typed();
    loop {
        let frame = client.read_raw();
        if frame.packet_id == ChunkBatchFinishedS2C::ID {
            break;
        }
        assert_eq!(frame.packet_id, ChunkDataPacket::ID);
    }
    let _sync: SynchronizePlayerPosition = client.read_typed();
    let _chat: SystemChatMessageS2C = client.read_typed();

    assert_eq!(
        server.hydrated_block_entities(),
        1,
        "Nether chest BlockEntity must be hydrated lazily upon /dim nether"
    );

    // Interact with hydrated Nether chest at (6, 64, 6) and move 16 items from slot 0 -> slot 3.
    client.send(&UseItemOnC2S {
        hand: HAND_MAIN,
        location: WireBlockPos::new(6, 64, 6),
        face: 1,
        cursor_x: 0.5,
        cursor_y: 0.5,
        cursor_z: 0.5,
        inside_block: false,
        sequence: 10,
    });
    let ack: AcknowledgeBlockChangeS2C = client.read_typed();
    assert_eq!(ack.sequence, 10);
    let open: OpenScreenS2C = client.read_typed();
    let window_id = u8::try_from(open.window_id).expect("window_id fits u8");
    let content: ContainerSetContentS2C = client.read_typed();
    assert_eq!(content.slots[0].count, 16);
    let core_wire_id = content.slots[0].item_id.expect("nether_core wire id");
    let _be_data: BlockEntityDataS2C = client.read_typed();

    client.send(&ClickContainerC2S {
        window_id,
        state_id: content.state_id,
        slot: 0,
        button: 0,
        mode: 0,
        changed_slots: Vec::new(),
        carried_count: 0,
        carried_item_id: None,
    });
    let slot0: ContainerSetSlotS2C = client.read_typed();
    assert_eq!((slot0.slot, slot0.item_count), (0, 0));

    client.send(&ClickContainerC2S {
        window_id,
        state_id: slot0.state_id,
        slot: 3,
        button: 0,
        mode: 0,
        changed_slots: Vec::new(),
        carried_count: 0,
        carried_item_id: None,
    });
    let slot3: ContainerSetSlotS2C = client.read_typed();
    assert_eq!(
        (slot3.slot, slot3.item_count, slot3.item_id),
        (3, 16, Some(core_wire_id))
    );

    client.send(&CloseContainerC2S { window_id });
    wait_until("container closed", || server.containers_closed() == 1);

    client.disconnect();
    server.shutdown();

    let mut tmp_files = Vec::new();
    find_tmp_files(&fixture.world_dir, &mut tmp_files);
    assert!(
        tmp_files.is_empty(),
        "zero .tmp files must remain after shutdown save, found: {tmp_files:?}"
    );

    let rehydrated =
        BlockEntityStore::load_from_region_dir(&fixture.world_dir.join("DIM-1").join("region"), 256)
            .expect("rehydrate Nether block entities from disk");
    assert_eq!(rehydrated.len(), 1);
    assert_eq!(rehydrated.total_items(), 16);
    let chest = rehydrated
        .get(BlockPos::new(6, 64, 6))
        .expect("Nether chest at (6, 64, 6)");
    assert_eq!(chest.items.len(), 1);
    assert_eq!(chest.items[0].slot, 3);
    assert_eq!(chest.items[0].id, "testmod:nether_core");
    assert_eq!(chest.items[0].count, 16);
    let meta_diff = diff_nbt(
        &build_nether_upgrade_tag(),
        chest
            .raw_compound
            .get("NetherVaultMeta")
            .expect("NetherVaultMeta preserved"),
        "NetherVaultMeta",
    );
    assert!(
        meta_diff.is_none(),
        "Nether chest custom NBT must have unexpected_diffs == 0, got: {meta_diff:?}"
    );
}
