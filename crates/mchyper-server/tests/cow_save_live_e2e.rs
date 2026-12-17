//! Phase 18 Wave 18A end-to-end live CoW `.mca` save + warm `MCHREG01`
//! content-registry cache + reboot proof:
//! 1. Creates a temp world with `r.0.0.mca` containing 4 chunks with rich
//!    modded `block_entities` (`pipez:item_pipe`) and `NeoForgeData` tags,
//!    plus a synthetic modpack folder (`testmod:copper_pipe` block/item/recipe).
//! 2. Boot #1 (`save_world = true`, cold cache):
//!    - Connects live TCP modded client (`neoforge:register`), verifies
//!      `ModdedRegistrySyncPayload` + `UpdateRecipesS2C` + `/recipes`.
//!    - Breaks block A (`minecraft:air`) and places stone at block B
//!      (`minecraft:stone`), sends `/save-all`, verifies `saved chunks=1 blocks=2`.
//!    - Shuts down and re-opens `r.0.0.mca` via `RegionFile` + `ChunkColumn::from_nbt`:
//!      asserts block A is `minecraft:air`, block B is `minecraft:stone`,
//!      custom `block_entities` + `NeoForgeData` in the modified chunk AND
//!      all untouched chunks' raw compressed bytes are 100% bit-identical.
//! 3. Boot #2 (`save_world = false` default, warm reboot):
//!    - Asserts `content_cache_hit == true` (`MCHREG01` warm cache hit).
//!    - Breaks & places blocks + sends `/save-all` -> verifies reply
//!      `"read-only mode (pass --save-world to persist mutations)"`.
//!    - Shuts down and verifies `r.0.0.mca` is 100% byte-identical.
//! 4. Automatic flush on clean `shutdown()` without `/save-all` when
//!    `save_world = true`.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use mchyper_proto::codec::{
    BlockPos as WireBlockPos, DEFAULT_MAX_PACKET_BYTES, RawFrame, encode_compressed_frame,
    encode_frame, read_compressed_frame_from, read_frame_from,
};
use mchyper_proto::modded_sync::{ModdedRegistrySyncPayload, SyncLoader, UpdateRecipesS2C};
use mchyper_proto::packets::{
    AcknowledgeFinishConfiguration, BlockUpdate, ChunkDataPacket, FinishConfiguration, Handshake,
    LoginAcknowledged, LoginStart, LoginSuccess, Packet, ProtocolVersion, SetCenterChunk,
    SetCompression, SynchronizePlayerPosition,
};
use mchyper_proto::plugin_channel::{CustomPayloadPacket, encode_register_channels};
use mchyper_proto::vanilla_1_21_1::{
    AcknowledgeBlockChangeS2C, ChatCommandC2S, ChunkBatchFinishedS2C, ChunkBatchReceivedC2S,
    ChunkBatchStartS2C, ConfirmTeleportationC2S, GameEventS2C, PlayKeepAliveC2S, PlayKeepAliveS2C,
    PlayerActionC2S, RegistryDataS2C, SelectKnownPacksC2S, SelectKnownPacksS2C,
    SetDefaultSpawnPositionS2C, SetHeldItemS2C, SystemChatMessageS2C, UpdateTagsS2C, UseItemOnC2S,
    VanillaPlayLoginS2C,
};
use mchyper_server::pack_runner::{DropInVanillaOptions, start_dropin_vanilla_with_options};
use mchyper_server::vanilla_session::{
    CHANNEL_MINECRAFT_REGISTER, CHANNEL_NEOFORGE_REGISTER, CONFIG_CUSTOM_PAYLOAD_C2S_ID,
    CONFIG_CUSTOM_PAYLOAD_S2C_ID,
};
use mchyper_world::SECTION_VOLUME;
use mchyper_world::chunk::ChunkColumn;
use mchyper_world::mca::{
    CHUNK_SLOTS, COMPRESSION_GZIP, COMPRESSION_NONE, COMPRESSION_ZLIB, RegionChunk, RegionFile,
    SECTOR_BYTES,
};
use mchyper_world::nbt::{NbtCompound, NbtList, NbtRoot, NbtTag, diff_compound_nbt, diff_nbt};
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
        "mchyper-cow-live-{tag}-{}-{nanos}-{seq}",
        std::process::id()
    ));
    std::fs::create_dir_all(&path).expect("create temp root");
    TempRoot(path)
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

fn snapshot_dir(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = Vec::new();
    walk_files(dir, &mut files);
    files.sort();
    files
        .into_iter()
        .map(|path| {
            let rel = path.strip_prefix(dir).expect("under dir").to_path_buf();
            let bytes = std::fs::read(&path).expect("read snapshot file");
            (rel, bytes)
        })
        .collect()
}

fn compound(entries: Vec<(&str, NbtTag)>) -> NbtTag {
    NbtTag::Compound(NbtCompound::from_entries(
        entries
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect(),
    ))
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

fn rich_modded_block_entities(chunk_x: i32, chunk_z: i32) -> NbtTag {
    let bx = chunk_x * 16 + 4;
    let bz = chunk_z * 16 + 9;
    let pipe = compound(vec![
        ("id", NbtTag::String("pipez:item_pipe".to_owned())),
        ("x", NbtTag::Int(bx)),
        ("y", NbtTag::Int(64)),
        ("z", NbtTag::Int(bz)),
        ("keepPacked", NbtTag::Byte(0)),
        ("Extracting", NbtTag::ByteArray(vec![1, 0, 1, 0, 1, 0])),
        (
            "Sides",
            NbtTag::List(NbtList::new(
                10,
                vec![compound(vec![
                    ("Side", NbtTag::String("north".to_owned())),
                    ("Speed", NbtTag::Double(3.25)),
                    ("FilterBits", NbtTag::LongArray(vec![-9_000_000_000_123, 42])),
                ])],
            )),
        ),
        (
            "PipeUpgrade",
            compound(vec![
                ("Tier", NbtTag::Int(4)),
                ("Energy", NbtTag::Float(f32::from_bits(0x4480_1234))),
                ("Whitelist", NbtTag::IntArray(vec![101, 202, -303])),
            ]),
        ),
    ]);
    NbtTag::List(NbtList::new(10, vec![pipe]))
}

fn rich_neoforge_data(chunk_x: i32, chunk_z: i32) -> NbtTag {
    compound(vec![(
        "NeoForgeData",
        compound(vec![
            (
                "neoforge:attachments",
                compound(vec![
                    (
                        "ars_nouveau:mana_chunk",
                        compound(vec![
                            ("flux", NbtTag::Double(128.5)),
                            ("owner", NbtTag::String(format!("chunk_{chunk_x}_{chunk_z}"))),
                        ]),
                    ),
                    (
                        "mekanism:radiation",
                        NbtTag::ByteArray(vec![0, 12, -5, 127]),
                    ),
                ]),
            ),
            ("CustomChecksum", NbtTag::Long(0x0123_4567_89AB_CDEF)),
        ]),
    )])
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

fn synthetic_chunk_root(chunk_x: i32, chunk_z: i32, sixteen_entry_y0: bool) -> NbtRoot {
    let sections = if sixteen_entry_y0 {
        let mut palette = Vec::with_capacity(16);
        palette.push(palette_entry_tag("minecraft:air", &[]));
        palette.push(palette_entry_tag("minecraft:stone", &[]));
        palette.push(palette_entry_tag("minecraft:dirt", &[]));
        for i in 3..16 {
            palette.push(palette_entry_tag(
                &format!("modded:conduit_{i}"),
                &[("tier", "basic")],
            ));
        }
        let mut indices = [0u16; SECTION_VOLUME];
        for (pos, slot) in indices.iter_mut().enumerate() {
            *slot = u16::try_from(pos % 16).unwrap_or(0);
        }
        vec![
            section_with_palette(0, palette, Some(indices)),
            section_with_palette(
                1,
                vec![palette_entry_tag("minecraft:air", &[])],
                None,
            ),
        ]
    } else {
        let mut indices = [0u16; SECTION_VOLUME];
        for (pos, slot) in indices.iter_mut().enumerate() {
            *slot = u16::from(pos % 2 == 0);
        }
        vec![
            section_with_palette(
                0,
                vec![
                    palette_entry_tag("minecraft:air", &[]),
                    palette_entry_tag("minecraft:stone", &[]),
                ],
                Some(indices),
            ),
            section_with_palette(
                1,
                vec![palette_entry_tag("minecraft:air", &[])],
                None,
            ),
        ]
    };

    let mut root = NbtCompound::new();
    root.insert("DataVersion", NbtTag::Int(3953));
    root.insert("xPos", NbtTag::Int(chunk_x));
    root.insert("yPos", NbtTag::Int(-4));
    root.insert("zPos", NbtTag::Int(chunk_z));
    root.insert("Status", NbtTag::String("minecraft:full".to_owned()));
    root.insert("InhabitedTime", NbtTag::Long(42_000));
    root.insert("sections", NbtTag::List(NbtList::new(10, sections)));
    root.insert("block_entities", rich_modded_block_entities(chunk_x, chunk_z));
    root.insert(
        "entities",
        NbtTag::List(NbtList::new(
            10,
            vec![compound(vec![(
                "id",
                NbtTag::String("ars_nouveau:starbuncle".to_owned()),
            )])],
        )),
    );
    root.insert(
        "Heightmaps",
        compound(vec![(
            "WORLD_SURFACE",
            NbtTag::LongArray(vec![123_456_789, -987_654_321]),
        )]),
    );
    root.insert("NeoForgeData", rich_neoforge_data(chunk_x, chunk_z));

    NbtRoot {
        name: String::new(),
        value: root,
    }
}

fn build_temp_world(world_dir: &Path) -> PathBuf {
    let region_dir = world_dir.join("region");
    std::fs::create_dir_all(&region_dir).expect("create region dir");

    let mut region = RegionFile::new();
    let specs = [
        (0usize, 0i32, 0i32, COMPRESSION_ZLIB, true),
        (1usize, 1i32, 0i32, COMPRESSION_ZLIB, false),
        (2usize, 2i32, 0i32, COMPRESSION_GZIP, true),
        (3usize, 3i32, 0i32, COMPRESSION_NONE, false),
    ];
    for &(slot, cx, cz, compression, sixteen) in &specs {
        let ts = 1_700_000_100 + u32::try_from(slot).expect("slot fits u32");
        region.chunks[slot] = Some(RegionChunk {
            index: slot,
            timestamp: ts,
            compression,
            root: synthetic_chunk_root(cx, cz, sixteen),
        });
        region.timestamps[slot] = ts;
    }

    let mca_path = region_dir.join("r.0.0.mca");
    let bytes = region.to_bytes().expect("encode initial .mca");
    std::fs::write(&mca_path, bytes).expect("write initial .mca");
    mca_path
}

fn build_synthetic_modpack(pack: &Path) {
    for sub in ["config", "mods"] {
        std::fs::create_dir_all(pack.join(sub)).expect("create pack dirs");
    }
    std::fs::write(
        pack.join("server.properties"),
        "motd=MC Hyper CoW Save E2E\nmax-players=24\nnetwork-compression-threshold=256\nlevel-name=world\nserver-port=25569\nonline-mode=false\n",
    )
    .expect("write server.properties");
    std::fs::write(pack.join("config/testmod.toml"), b"pipes=true\n").expect("write config");

    let mod_jar = stored_zip(&[
        (
            "fabric.mod.json",
            br#"{"id":"testmod","version":"1.0.0","name":"TestMod","depends":{"minecraft":"1.21.1"}}"#,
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
    ]);
    std::fs::write(pack.join("mods/testmod.jar"), mod_jar).expect("write testmod.jar");
}

fn raw_slot_payloads(mca_bytes: &[u8]) -> Vec<Option<(u8, Vec<u8>)>> {
    let mut out = vec![None; CHUNK_SLOTS];
    if mca_bytes.len() < 2 * SECTOR_BYTES {
        return out;
    }
    for (index, slot) in out.iter_mut().enumerate() {
        let loc = index * 4;
        let offset = (u32::from(mca_bytes[loc]) << 16)
            | (u32::from(mca_bytes[loc + 1]) << 8)
            | u32::from(mca_bytes[loc + 2]);
        let sector_count = mca_bytes[loc + 3];
        if offset == 0 && sector_count == 0 {
            continue;
        }
        let start = offset as usize * SECTOR_BYTES;
        let length = u32::from_be_bytes([
            mca_bytes[start],
            mca_bytes[start + 1],
            mca_bytes[start + 2],
            mca_bytes[start + 3],
        ]) as usize;
        let compression = mca_bytes[start + 4];
        let payload = mca_bytes[start + 5..start + 4 + length].to_vec();
        *slot = Some((compression, payload));
    }
    out
}

fn read_section_y(section: &NbtCompound) -> Option<i32> {
    match section.get("Y") {
        Some(NbtTag::Byte(v)) => Some(i32::from(*v)),
        Some(NbtTag::Short(v)) => Some(i32::from(*v)),
        Some(NbtTag::Int(v)) => Some(*v),
        Some(NbtTag::Long(v)) => i32::try_from(*v).ok(),
        _ => None,
    }
}

fn diff_modified_chunk_non_block_states(
    chunk_label: &str,
    before: &NbtRoot,
    after: &NbtRoot,
    mutated_section_ys: &BTreeSet<i32>,
) -> Vec<String> {
    let mut diffs = Vec::new();
    if before.name != after.name {
        diffs.push(format!(
            "{chunk_label}.name: {:?} vs {:?}",
            before.name, after.name
        ));
    }

    let mut before_non_sections = NbtCompound::new();
    for (k, v) in before.value.entries() {
        if k != "sections" {
            before_non_sections.insert(k, v.clone());
        }
    }
    let mut after_non_sections = NbtCompound::new();
    for (k, v) in after.value.entries() {
        if k != "sections" {
            after_non_sections.insert(k, v.clone());
        }
    }
    if let Some(diff) = diff_compound_nbt(&before_non_sections, &after_non_sections, chunk_label) {
        diffs.push(diff.to_string());
    }

    match (before.get("sections"), after.get("sections")) {
        (Some(NbtTag::List(b_secs)), Some(NbtTag::List(a_secs))) => {
            if b_secs.element_type != a_secs.element_type
                || b_secs.items.len() != a_secs.items.len()
            {
                diffs.push(format!("{chunk_label}/sections length or element_type changed"));
                return diffs;
            }
            for (idx, (b_item, a_item)) in
                b_secs.items.iter().zip(a_secs.items.iter()).enumerate()
            {
                let (NbtTag::Compound(b_sec), NbtTag::Compound(a_sec)) = (b_item, a_item) else {
                    if let Some(d) =
                        diff_nbt(b_item, a_item, &format!("{chunk_label}/sections[{idx}]"))
                    {
                        diffs.push(d.to_string());
                    }
                    continue;
                };
                let sec_y = read_section_y(b_sec);
                let is_mutated_section = sec_y.is_some_and(|y| mutated_section_ys.contains(&y));
                if !is_mutated_section {
                    if let Some(d) =
                        diff_compound_nbt(b_sec, a_sec, &format!("{chunk_label}/sections[{idx}]"))
                    {
                        diffs.push(d.to_string());
                    }
                    continue;
                }
                let mut b_rest = NbtCompound::new();
                for (k, v) in b_sec.entries() {
                    if k != "block_states" {
                        b_rest.insert(k, v.clone());
                    }
                }
                let mut a_rest = NbtCompound::new();
                for (k, v) in a_sec.entries() {
                    if k != "block_states" {
                        a_rest.insert(k, v.clone());
                    }
                }
                if let Some(d) =
                    diff_compound_nbt(&b_rest, &a_rest, &format!("{chunk_label}/sections[{idx}]"))
                {
                    diffs.push(d.to_string());
                }
            }
        }
        (None, None) => {}
        _ => diffs.push(format!("{chunk_label}/sections presence mismatch")),
    }
    diffs
}

struct LiveClient {
    stream: TcpStream,
    threshold: Option<i32>,
}

impl LiveClient {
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

    fn join_modded_play(&mut self, addr: SocketAddr, chunk_count: usize, player: &str) {
        self.send(&Handshake {
            protocol_version: ProtocolVersion::V1_21_1.get(),
            server_addr: "127.0.0.1".to_owned(),
            server_port: addr.port(),
            next_state: 2,
        });
        self.send(&LoginStart {
            name: player.to_owned(),
            uuid: [0x55u8; 16],
        });
        let compression: SetCompression = self.read_typed();
        self.threshold = Some(compression.threshold);
        let _success: LoginSuccess = self.read_typed();
        self.send(&LoginAcknowledged);

        let packs: SelectKnownPacksS2C = self.read_typed();
        let register = CustomPayloadPacket::new(
            CHANNEL_MINECRAFT_REGISTER,
            encode_register_channels(&[CHANNEL_NEOFORGE_REGISTER]),
        );
        self.send_raw(CONFIG_CUSTOM_PAYLOAD_C2S_ID, &register.encode());
        let ack_frame = self.read_raw();
        assert_eq!(ack_frame.packet_id, CONFIG_CUSTOM_PAYLOAD_S2C_ID);
        let sync_frame = self.read_raw();
        assert_eq!(sync_frame.packet_id, CONFIG_CUSTOM_PAYLOAD_S2C_ID);
        let sync = ModdedRegistrySyncPayload::from_custom_payload_bytes(&sync_frame.payload)
            .expect("decode ModdedRegistrySyncPayload");
        assert_eq!(sync.loader, SyncLoader::NeoForge);
        assert!(
            sync.snapshots
                .iter()
                .any(|s| s.entries.iter().any(|e| e.name == "testmod:copper_pipe"))
        );

        self.send(&SelectKnownPacksC2S { packs: packs.packs });
        for _ in 0..11 {
            let _reg: RegistryDataS2C = self.read_typed();
        }
        let _tags: UpdateTagsS2C = self.read_typed();
        let _finish: FinishConfiguration = self.read_typed();
        self.send(&AcknowledgeFinishConfiguration);

        let _login: VanillaPlayLoginS2C = self.read_typed();
        let _spawn: SetDefaultSpawnPositionS2C = self.read_typed();
        let _held: SetHeldItemS2C = self.read_typed();
        let _event: GameEventS2C = self.read_typed();
        let _center: SetCenterChunk = self.read_typed();
        let _bs: ChunkBatchStartS2C = self.read_typed();
        for _ in 0..chunk_count {
            let _c: ChunkDataPacket = self.read_typed();
        }
        let _bf: ChunkBatchFinishedS2C = self.read_typed();
        let sync_pos: SynchronizePlayerPosition = self.read_typed();
        let keep_alive: PlayKeepAliveS2C = self.read_typed();
        let recipes: UpdateRecipesS2C = self.read_typed();
        assert!(
            recipes
                .recipes
                .iter()
                .any(|r| r.id == "testmod:copper_pipe")
        );

        self.send(&ConfirmTeleportationC2S {
            teleport_id: sync_pos.teleport_id,
        });
        self.send(&ChunkBatchReceivedC2S {
            chunks_per_tick: 5.0,
        });
        self.send(&PlayKeepAliveC2S {
            keep_alive_id: keep_alive.keep_alive_id,
        });
    }
}

#[test]
fn cow_save_live_e2e_and_warm_registry_cache_reboot() {
    let root = temp_root("e2e");
    let pack = root.0.join("pack");
    let world = root.0.join("world");
    let cache = root.0.join("external-cache");
    build_synthetic_modpack(&pack);
    let mca_path = build_temp_world(&world);

    let pack_before = snapshot_dir(&pack);
    let initial_mca_bytes = std::fs::read(&mca_path).expect("read initial .mca");
    let initial_raw_slots = raw_slot_payloads(&initial_mca_bytes);
    let initial_region = RegionFile::from_bytes(&initial_mca_bytes).expect("parse initial .mca");
    let before_root_0 = initial_region
        .chunk(0)
        .expect("chunk (0,0) present")
        .root
        .clone();
    let before_col_0 = ChunkColumn::from_nbt(&before_root_0).expect("decode initial chunk (0,0)");

    // Block A at (1, 0, 0) in chunk (0,0): pos%16 == 1 -> minecraft:stone initially.
    // Block B at (0, 1, 0) in chunk (0,0): pos == 256, pos%16 == 0 -> minecraft:air initially.
    let block_a = WireBlockPos::new(1, 0, 0);
    let block_b = WireBlockPos::new(0, 1, 0);
    assert_eq!(
        before_col_0.get_block_at(1, 0, 0).map(|e| e.name.as_str()),
        Some("minecraft:stone")
    );
    assert_eq!(
        before_col_0.get_block_at(0, 1, 0).map(|e| e.name.as_str()),
        Some("minecraft:air")
    );

    // 1) Boot #1: save_world = true, cold MCHREG01 cache.
    let session = start_dropin_vanilla_with_options(
        &pack,
        DropInVanillaOptions {
            bind_override: Some("127.0.0.1:0".to_owned()),
            aot_cache_dir: Some(cache.clone()),
            world_override: Some(world.clone()),
            aot_compile_limit: 0,
            sync_content: true,
            save_world: true,
            mod_jars: Vec::new(),
            platform_lib_dirs: Vec::new(),
        },
    )
    .expect("boot #1 with save_world=true");

    assert!(
        !session.content_cache_hit,
        "first boot must be a cold MCHREG01 cache miss"
    );
    assert!(session.content_blocks >= 1);
    assert!(session.content_items >= 1);
    assert!(session.content_recipes >= 1);
    assert!(session.save_world);
    let banner1 = session.banner();
    assert!(
        banner1.contains("content_cache_hit=false")
            && banner1.contains(&format!("content_blocks={}", session.content_blocks))
            && banner1.contains(&format!("content_items={}", session.content_items))
            && banner1.contains(&format!("content_recipes={}", session.content_recipes))
            && banner1.contains("save_world=true"),
        "startup banner must report registry cache & save_world: {banner1}"
    );

    let (blocks1, items1, recipes1) = (
        session.content_blocks,
        session.content_items,
        session.content_recipes,
    );
    let addr = session.addr();
    let chunk_count = session.server().chunk_packets().len();
    assert_eq!(chunk_count, 4);

    let mut client = LiveClient::connect(addr);
    client.join_modded_play(addr, chunk_count, "CowSaver");

    // Verify /recipes works from cached content registry.
    client.send(&ChatCommandC2S {
        command: "recipes testmod:copper_pipe".to_owned(),
    });
    let recipe_reply: SystemChatMessageS2C = client.read_typed();
    let recipe_text = String::from_utf8_lossy(&recipe_reply.content_nbt);
    assert!(
        recipe_text.contains("testmod:copper_pipe") && recipe_text.contains("1 recipe(s)"),
        "unexpected /recipes reply: {recipe_text}"
    );

    // Break block A -> minecraft:air
    client.send(&PlayerActionC2S {
        status: 2,
        location: block_a,
        face: 1,
        sequence: 1,
    });
    let ack_a: AcknowledgeBlockChangeS2C = client.read_typed();
    assert_eq!(ack_a.sequence, 1);
    let upd_a: BlockUpdate = client.read_typed();
    assert_eq!((upd_a.pos, upd_a.block_state_id), (block_a, 0));

    // Place stone at block B -> minecraft:stone
    client.send(&UseItemOnC2S {
        hand: 0,
        location: block_b,
        face: 1,
        cursor_x: 0.5,
        cursor_y: 0.5,
        cursor_z: 0.5,
        inside_block: false,
        sequence: 2,
    });
    let ack_b: AcknowledgeBlockChangeS2C = client.read_typed();
    assert_eq!(ack_b.sequence, 2);
    let upd_b: BlockUpdate = client.read_typed();
    assert_eq!((upd_b.pos, upd_b.block_state_id), (block_b, 1));

    // Flush via live /save-all command.
    client.send(&ChatCommandC2S {
        command: "save-all".to_owned(),
    });
    let save_reply: SystemChatMessageS2C = client.read_typed();
    let save_text = String::from_utf8_lossy(&save_reply.content_nbt);
    assert!(
        save_text.contains("saved chunks=1 blocks=2"),
        "expected saved chunks=1 blocks=2 in /save-all reply, got: {save_text}"
    );

    drop(client);
    session.shutdown();

    // 2) Verify .mca directly via RegionFile + ChunkColumn::from_nbt.
    let saved_mca_bytes = std::fs::read(&mca_path).expect("read saved .mca");
    let saved_raw_slots = raw_slot_payloads(&saved_mca_bytes);
    let saved_region = RegionFile::from_bytes(&saved_mca_bytes).expect("parse saved .mca");
    let after_root_0 = &saved_region.chunk(0).expect("chunk (0,0) after save").root;
    let after_col_0 = ChunkColumn::from_nbt(after_root_0).expect("decode saved chunk (0,0)");

    assert_eq!(
        after_col_0.get_block_at(1, 0, 0).map(|e| e.name.as_str()),
        Some("minecraft:air"),
        "broken block A must persist as minecraft:air"
    );
    assert_eq!(
        after_col_0.get_block_at(0, 1, 0).map(|e| e.name.as_str()),
        Some("minecraft:stone"),
        "placed block B must persist as minecraft:stone"
    );

    // Every non-block_states tag in modified chunk (0,0) must be bit-identical
    // (including block_entities, NeoForgeData, entities, Heightmaps, BlockLight).
    let mutated_sections = BTreeSet::from([0i32]);
    let diffs = diff_modified_chunk_non_block_states(
        "chunk(0,0)",
        &before_root_0,
        after_root_0,
        &mutated_sections,
    );
    assert!(
        diffs.is_empty(),
        "modified chunk non-block_states tags changed: {diffs:#?}"
    );
    assert_eq!(
        after_root_0.get("block_entities"),
        before_root_0.get("block_entities"),
        "modded block_entities must be 100% bit-identical"
    );
    assert_eq!(
        after_root_0.get("NeoForgeData"),
        before_root_0.get("NeoForgeData"),
        "NeoForgeData must be 100% bit-identical"
    );

    // Untouched chunks (1,0), (2,0), (3,0) must have 100% bit-identical raw compressed payloads.
    for slot in 1..4 {
        assert_eq!(
            saved_raw_slots[slot], initial_raw_slots[slot],
            "untouched chunk slot {slot} raw compressed bytes must be 100% bit-identical"
        );
    }

    // Verify MCHREG01 cache file lives in external cache dir, NEVER in pack dir.
    assert_eq!(snapshot_dir(&pack), pack_before, "pack dir must remain byte-identical");
    let mut cache_files = Vec::new();
    walk_files(&cache, &mut cache_files);
    assert!(
        cache_files.iter().any(|p| {
            p.extension().is_some_and(|e| e == "mchreg")
                && std::fs::read(p).is_ok_and(|b| b.starts_with(b"MCHREG01"))
        }),
        "external cache dir must contain MCHREG01 file: {cache_files:?}"
    );

    // 3) Boot #2: default save_world = false, warm MCHREG01 cache hit on reboot.
    let session2 = start_dropin_vanilla_with_options(
        &pack,
        DropInVanillaOptions {
            bind_override: Some("127.0.0.1:0".to_owned()),
            aot_cache_dir: Some(cache.clone()),
            world_override: Some(world.clone()),
            aot_compile_limit: 0,
            sync_content: true,
            save_world: false,
            mod_jars: Vec::new(),
            platform_lib_dirs: Vec::new(),
        },
    )
    .expect("boot #2 warm read-only");

    assert!(
        session2.content_cache_hit,
        "reboot on same pack + external cache must hit MCHREG01 cache"
    );
    assert_eq!(session2.content_blocks, blocks1);
    assert_eq!(session2.content_items, items1);
    assert_eq!(session2.content_recipes, recipes1);
    assert!(!session2.save_world);
    assert!(session2.banner().contains("content_cache_hit=true"));
    assert!(session2.banner().contains("save_world=false"));

    let mca_before_ro = std::fs::read(&mca_path).expect("read .mca before read-only boot");
    let mut ro_client = LiveClient::connect(session2.addr());
    ro_client.join_modded_play(session2.addr(), chunk_count, "ReadOnlyPlayer");

    ro_client.send(&PlayerActionC2S {
        status: 2,
        location: WireBlockPos::new(2, 0, 0),
        face: 1,
        sequence: 10,
    });
    let _: AcknowledgeBlockChangeS2C = ro_client.read_typed();
    let _: BlockUpdate = ro_client.read_typed();

    ro_client.send(&UseItemOnC2S {
        hand: 0,
        location: WireBlockPos::new(3, 1, 0),
        face: 1,
        cursor_x: 0.5,
        cursor_y: 0.5,
        cursor_z: 0.5,
        inside_block: false,
        sequence: 11,
    });
    let _: AcknowledgeBlockChangeS2C = ro_client.read_typed();
    let _: BlockUpdate = ro_client.read_typed();

    ro_client.send(&ChatCommandC2S {
        command: "save-all".to_owned(),
    });
    let ro_reply: SystemChatMessageS2C = ro_client.read_typed();
    let ro_text = String::from_utf8_lossy(&ro_reply.content_nbt);
    assert!(
        ro_text.contains("read-only mode (pass --save-world to persist mutations)"),
        "expected read-only /save-all reply, got: {ro_text}"
    );

    drop(ro_client);
    session2.shutdown();

    assert_eq!(
        std::fs::read(&mca_path).expect("read .mca after read-only boot"),
        mca_before_ro,
        "save_world=false must leave .mca 100% byte-identical"
    );
    assert_eq!(snapshot_dir(&pack), pack_before, "pack dir must remain byte-identical");
}

#[test]
fn cow_save_flushes_automatically_on_clean_shutdown() {
    let root = temp_root("shutdown");
    let pack = root.0.join("pack");
    let world = root.0.join("world");
    let cache = root.0.join("external-cache");
    build_synthetic_modpack(&pack);
    let mca_path = build_temp_world(&world);

    let initial_bytes = std::fs::read(&mca_path).expect("read initial .mca");
    let initial_slots = raw_slot_payloads(&initial_bytes);

    let session = start_dropin_vanilla_with_options(
        &pack,
        DropInVanillaOptions {
            bind_override: Some("127.0.0.1:0".to_owned()),
            aot_cache_dir: Some(cache),
            world_override: Some(world),
            aot_compile_limit: 0,
            sync_content: true,
            save_world: true,
            mod_jars: Vec::new(),
            platform_lib_dirs: Vec::new(),
        },
    )
    .expect("boot with save_world=true");

    let chunk_count = session.server().chunk_packets().len();
    let mut client = LiveClient::connect(session.addr());
    client.join_modded_play(session.addr(), chunk_count, "ShutdownSaver");

    // Mutate without sending /save-all: clean shutdown() must auto-flush.
    let target = WireBlockPos::new(16, 1, 0); // chunk (1,0), initially air
    client.send(&UseItemOnC2S {
        hand: 0,
        location: target,
        face: 1,
        cursor_x: 0.5,
        cursor_y: 0.5,
        cursor_z: 0.5,
        inside_block: false,
        sequence: 1,
    });
    let _: AcknowledgeBlockChangeS2C = client.read_typed();
    let _: BlockUpdate = client.read_typed();

    drop(client);
    session.shutdown();

    let saved_bytes = std::fs::read(&mca_path).expect("read .mca after shutdown");
    let saved_slots = raw_slot_payloads(&saved_bytes);
    let saved_region = RegionFile::from_bytes(&saved_bytes).expect("parse .mca after shutdown");
    let col_1 = ChunkColumn::from_nbt(&saved_region.chunk(1).expect("chunk (1,0)").root)
        .expect("decode chunk (1,0)");
    assert_eq!(
        col_1.get_block_at(0, 1, 0).map(|e| e.name.as_str()),
        Some("minecraft:stone")
    );
    // Untouched chunks 0, 2, 3 remain bit-identical.
    for slot in [0usize, 2, 3] {
        assert_eq!(saved_slots[slot], initial_slots[slot]);
    }
}
