//! Phase 20 Wave 20D Full-Stack Drop-In E2E Proof:
//! Ties every MC Hyper subsystem together in one realistic modpack:
//! - `server.properties` (`motd=MC Hyper Full Stack`, `max-players=32`, compression 256)
//! - `mods/gameplay-mod.jar`: real compilable `.class`, `fullmod:solar_pipe`
//!   block/item/recipe, and `META-INF/accesstransformer.cfg`
//! - `mods/perf-bandaid.jar`: overlapping perf mixins superseded by MC Hyper
//!   Trumps (`12/12` active, `0` native symbols emitted for its perf mixins)
//! - `plugins/greet-plugin.jar`: Bukkit `plugin.yml` (`/greet`, alias `/yo`)
//! - `config/pack.toml` + `kubejs/server_scripts/tweaks.js`
//! - `world/`: real GZip `level.dat` at `(32, 70, -16)`, real `.mca`
//!   `r.0.-1.mca` chunk `(2, -1)` with custom modded `block_entities` &
//!   `NeoForgeData`, and `playerdata/<uuid_a>.dat` with `neoforge:attachments`
//!
//! Boot #1 (`save_world=true`, `multiplayer_visibility=true`, `sync_content=true`):
//! - `--doctor` read-only check (`ReadyMcHyperTrumps`, `12/12`, AT/config/KubeJS counts)
//! - O(1) `MCHAOT01` manifest (`aot_manifest_symbols >= 1`, `0` cache hits cold)
//! - `MCHREG01` registry extraction (`content_recipes >= 1`, `content_cache_hit == false`)
//! - 2 concurrent NeoForge clients (`PlayerA` & `PlayerB`), Tab + in-world spawn,
//!   live `TeleportEntityS2C`, broadcast chat, `/recipes fullmod:solar_pipe`,
//!   `/yo` plugin command, `/chest` GUI conservation (`dupes=0`), block
//!   break/place, `/save-all`, and clean shutdown
//!
//! Boot #2 (Warm Reboot on Same Pack + World + External Cache):
//! - `aot_cache_hits >= 1`, `content_cache_hit == true`, `aot_manifest_symbols >= 1`
//! - `.mca` mutations persisted with `unexpected_diffs == 0` on
//!   `block_entities` / `NeoForgeData` and untouched chunk bit-identical
//! - `playerdata/<uuid_a>.dat` coordinates persisted with `unexpected_diffs == 0`
//!   on `neoforge:attachments`
//! - `server.properties`, `mods/`, `plugins/`, `config/`, `kubejs/` 100% byte-identical
//!
//! Also exercises the `--serve --pack ... --multiplayer` and `--serve --vanilla --multiplayer`
//! CLI binary entry points.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use mchyper_proto::codec::{
    BlockPos as WireBlockPos, DEFAULT_MAX_PACKET_BYTES, RawFrame, encode_compressed_frame,
    encode_frame, read_compressed_frame_from, read_frame_from,
};
use mchyper_proto::gameplay_1_21_1::{
    ChatMessageC2S, ENTITY_TYPE_PLAYER, PlayerInfoRemoveS2C, PlayerInfoUpdateS2C,
    RemoveEntitiesS2C, SetExperienceS2C, SetHealthS2C, SetHeldItemC2S,
    SetPlayerPositionAndRotationC2S, SpawnEntityS2C, TeleportEntityS2C, UpdateTimeS2C,
};
use mchyper_proto::modded_sync::{
    ClickContainerC2S, CloseContainerC2S, ContainerSetSlotS2C, ModdedRegistrySyncPayload,
    OpenScreenS2C, SyncLoader, UpdateRecipesS2C,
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
    ChunkBatchStartS2C, ConfirmTeleportationC2S, GameEventS2C, PlayKeepAliveC2S, PlayKeepAliveS2C,
    PlayerActionC2S, RegistryDataS2C, SelectKnownPacksC2S, SelectKnownPacksS2C,
    SetDefaultSpawnPositionS2C, SetHeldItemS2C, SystemChatMessageS2C, UpdateTagsS2C, UseItemOnC2S,
    VanillaPlayLoginS2C,
};
use mchyper_server::pack_runner::{
    DropInVanillaOptions, format_dropin_report, inspect_pack_dir,
    start_dropin_vanilla_multiplayer,
};
use mchyper_server::vanilla_session::{
    CHANNEL_MINECRAFT_REGISTER, CHANNEL_NEOFORGE_REGISTER, CONFIG_CUSTOM_PAYLOAD_C2S_ID,
    CONFIG_CUSTOM_PAYLOAD_S2C_ID, PLAY_KEEP_ALIVE_ID,
};
use mchyper_world::SECTION_VOLUME;
use mchyper_world::chunk::ChunkColumn;
use mchyper_world::mca::{
    CHUNK_SLOTS, COMPRESSION_GZIP, COMPRESSION_ZLIB, RegionChunk, RegionFile, SECTOR_BYTES,
};
use mchyper_world::nbt::{
    NbtCompound, NbtList, NbtRoot, NbtTag, diff_compound_nbt, diff_nbt, encode_nbt,
};
use mchyper_world::palette::{bits_per_entry_for_palette, pack_section_indices};
use mchyper_world::playerdata::PlayerSave;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

struct TempRoot(PathBuf);

impl Drop for TempRoot {
    fn drop(&mut self) {
        if self.0.exists() && std::fs::remove_dir_all(&self.0).is_err() {
            eprintln!("temp dir cleanup failed: {}", self.0.display());
        }
    }
}

fn temp_root(tag: &str) -> TempRoot {
    let seq = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!(
        "mchyper-fullstack-{tag}-{}-{nanos}-{seq}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("create temp root");
    TempRoot(dir)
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

fn gzip_stored(data: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 255];
    let mut chunks: Vec<&[u8]> = data.chunks(65_535).collect();
    if chunks.is_empty() {
        chunks.push(&[]);
    }
    let last = chunks.len() - 1;
    for (i, chunk) in chunks.iter().enumerate() {
        out.push(u8::from(i == last));
        let len = u16::try_from(chunk.len()).expect("stored block fits u16");
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(chunk);
    }
    out.extend_from_slice(&crc32(data).to_le_bytes());
    out.extend_from_slice(
        &u32::try_from(data.len())
            .expect("level.dat fits u32")
            .to_le_bytes(),
    );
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

fn single_method_class(class_name: &str, method_name: &str, return_const: u8) -> Vec<u8> {
    assert!(return_const <= 5, "iconst_0..=5 only");
    let mut cp = CpBuilder::new();
    let this_idx = cp.class(class_name);
    let super_idx = cp.class("java/lang/Object");
    let code_idx = cp.utf8("Code");
    let m_name = cp.utf8(method_name);
    let m_desc = cp.utf8("()I");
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

fn snapshot_paths(base: &Path, subpaths: &[&str]) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    for sub in subpaths {
        let target = base.join(sub);
        if target.is_file() {
            let bytes = std::fs::read(&target).expect("read snapshot file");
            out.insert(PathBuf::from(sub), bytes);
        } else if target.is_dir() {
            let mut files = Vec::new();
            walk_files(&target, &mut files);
            files.sort();
            for path in files {
                let rel = path.strip_prefix(base).expect("under base").to_path_buf();
                let bytes = std::fs::read(&path).expect("read snapshot dir file");
                out.insert(rel, bytes);
            }
        }
    }
    out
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

fn build_chunk_root(chunk_x: i32, chunk_z: i32) -> NbtRoot {
    let mut palette = Vec::with_capacity(16);
    palette.push(palette_entry_tag("minecraft:air", &[]));
    palette.push(palette_entry_tag("minecraft:stone", &[]));
    palette.push(palette_entry_tag("minecraft:dirt", &[]));
    for i in 3..16 {
        palette.push(palette_entry_tag(
            &format!("fullmod:conduit_{i}"),
            &[("tier", "solar")],
        ));
    }
    let mut indices = [0u16; SECTION_VOLUME];
    for (pos, slot) in indices.iter_mut().enumerate() {
        *slot = u16::try_from(pos % 16).unwrap_or(0);
    }
    let sections = vec![
        section_with_palette(4, palette, Some(indices)),
        section_with_palette(
            5,
            vec![palette_entry_tag("minecraft:air", &[])],
            None,
        ),
    ];

    let bx = chunk_x * 16 + 2;
    let bz = chunk_z * 16 + 4;
    let block_entities = NbtTag::List(NbtList::new(
        10,
        vec![compound(vec![
            ("id", NbtTag::String("fullmod:solar_pipe".to_owned())),
            ("x", NbtTag::Int(bx)),
            ("y", NbtTag::Int(64)),
            ("z", NbtTag::Int(bz)),
            ("keepPacked", NbtTag::Byte(0)),
            ("Extracting", NbtTag::ByteArray(vec![1, 0, 1, 1])),
            (
                "SolarBuffer",
                compound(vec![
                    ("Tier", NbtTag::Int(3)),
                    ("Output", NbtTag::Float(f32::from_bits(0x4396_0000))),
                    ("ChannelBits", NbtTag::LongArray(vec![-42_000, 99])),
                ]),
            ),
        ])],
    ));
    let neoforge_data = compound(vec![
        (
            "neoforge:attachments",
            compound(vec![(
                "fullmod:solar_grid",
                compound(vec![
                    ("flux", NbtTag::Double(512.75)),
                    ("owner", NbtTag::String(format!("chunk_{chunk_x}_{chunk_z}"))),
                ]),
            )]),
        ),
        ("GridChecksum", NbtTag::Long(0x0123_4567_89AB_CDEF)),
    ]);

    let mut root = NbtCompound::new();
    root.insert("DataVersion", NbtTag::Int(3955));
    root.insert("xPos", NbtTag::Int(chunk_x));
    root.insert("yPos", NbtTag::Int(-4));
    root.insert("zPos", NbtTag::Int(chunk_z));
    root.insert("Status", NbtTag::String("minecraft:full".to_owned()));
    root.insert("InhabitedTime", NbtTag::Long(84_000));
    root.insert("sections", NbtTag::List(NbtList::new(10, sections)));
    root.insert("block_entities", block_entities);
    root.insert(
        "entities",
        NbtTag::List(NbtList::new(
            10,
            vec![compound(vec![(
                "id",
                NbtTag::String("fullmod:drone".to_owned()),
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
    root.insert("NeoForgeData", neoforge_data);
    NbtRoot {
        name: String::new(),
        value: root,
    }
}

fn write_gzip_level_dat(world_dir: &Path, spawn: (i32, i32, i32)) {
    let root = NbtRoot {
        name: String::new(),
        value: NbtCompound::from_entries(vec![(
            "Data".to_string(),
            NbtTag::Compound(NbtCompound::from_entries(vec![
                ("LevelName".to_string(), NbtTag::String("world".to_string())),
                ("SpawnX".to_string(), NbtTag::Int(spawn.0)),
                ("SpawnY".to_string(), NbtTag::Int(spawn.1)),
                ("SpawnZ".to_string(), NbtTag::Int(spawn.2)),
                ("DataVersion".to_string(), NbtTag::Int(3955)),
            ])),
        )]),
    };
    let gz = gzip_stored(&encode_nbt(&root));
    assert_eq!(&gz[..3], &[0x1f, 0x8b, 8], "level.dat must be real gzip");
    std::fs::write(world_dir.join("level.dat"), gz).expect("write level.dat");
}

fn format_uuid_dashed(uuid: &[u8; 16]) -> String {
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        uuid[0], uuid[1], uuid[2], uuid[3],
        uuid[4], uuid[5],
        uuid[6], uuid[7],
        uuid[8], uuid[9],
        uuid[10], uuid[11], uuid[12], uuid[13], uuid[14], uuid[15],
    )
}

fn build_modded_player_root(uuid: &[u8; 16]) -> NbtRoot {
    let mut root = NbtCompound::new();
    root.insert("DataVersion", NbtTag::Int(3955));
    root.insert(
        "UUID",
        NbtTag::IntArray(vec![
            i32::from_be_bytes([uuid[0], uuid[1], uuid[2], uuid[3]]),
            i32::from_be_bytes([uuid[4], uuid[5], uuid[6], uuid[7]]),
            i32::from_be_bytes([uuid[8], uuid[9], uuid[10], uuid[11]]),
            i32::from_be_bytes([uuid[12], uuid[13], uuid[14], uuid[15]]),
        ]),
    );
    root.insert(
        "Pos",
        NbtTag::List(NbtList::new(
            6,
            vec![
                NbtTag::Double(32.5),
                NbtTag::Double(70.0),
                NbtTag::Double(-15.5),
            ],
        )),
    );
    root.insert(
        "Rotation",
        NbtTag::List(NbtList::new(
            5,
            vec![NbtTag::Float(30.0), NbtTag::Float(-5.0)],
        )),
    );
    root.insert("Dimension", NbtTag::String("minecraft:overworld".to_owned()));
    root.insert("playerGameType", NbtTag::Int(0));
    root.insert("Health", NbtTag::Float(19.0));
    root.insert("foodLevel", NbtTag::Int(17));
    root.insert("XpLevel", NbtTag::Int(5));
    root.insert("XpP", NbtTag::Float(0.25));
    root.insert("SelectedItemSlot", NbtTag::Int(2));
    root.insert(
        "ForgeData",
        compound(vec![
            ("PlayerPersisted", compound(vec![("tier", NbtTag::Int(2))])),
            ("solar_charge", NbtTag::Double(420.5)),
        ]),
    );
    root.insert(
        "neoforge:attachments",
        compound(vec![(
            "fullmod:solar_pack",
            compound(vec![
                ("stored", NbtTag::Int(600)),
                ("capacity", NbtTag::Int(1000)),
            ]),
        )]),
    );
    root.insert(
        "abilities",
        compound(vec![
            ("flying", NbtTag::Byte(0)),
            ("walkSpeed", NbtTag::Float(0.1)),
        ]),
    );
    root.insert(
        "Inventory",
        NbtTag::List(NbtList::new(
            10,
            vec![compound(vec![
                ("Slot", NbtTag::Byte(2)),
                ("id", NbtTag::String("fullmod:solar_pipe".to_owned())),
                ("count", NbtTag::Int(4)),
            ])],
        )),
    );
    root.insert("EnderItems", NbtTag::List(NbtList::new(0, Vec::new())));
    NbtRoot {
        name: String::new(),
        value: root,
    }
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
        diffs.push(format!("{chunk_label}.name changed"));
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
    if let (Some(NbtTag::List(b_secs)), Some(NbtTag::List(a_secs))) =
        (before.get("sections"), after.get("sections"))
    {
        for (idx, (b_item, a_item)) in b_secs.items.iter().zip(a_secs.items.iter()).enumerate() {
            let (NbtTag::Compound(b_sec), NbtTag::Compound(a_sec)) = (b_item, a_item) else {
                continue;
            };
            let sec_y = read_section_y(b_sec);
            if sec_y.is_some_and(|y| mutated_section_ys.contains(&y)) {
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
            } else if let Some(d) =
                diff_compound_nbt(b_sec, a_sec, &format!("{chunk_label}/sections[{idx}]"))
            {
                diffs.push(d.to_string());
            }
        }
    }
    diffs
}

struct FullStackClient {
    stream: TcpStream,
    threshold: Option<i32>,
}

struct JoinedPlayer {
    entity_id: i32,
    held_slot: u8,
    spawn_pos: SetDefaultSpawnPositionS2C,
    center_chunk: SetCenterChunk,
    received_chunks: Vec<(i32, i32)>,
    sync_pos: SynchronizePlayerPosition,
    health: SetHealthS2C,
    xp: SetExperienceS2C,
    player_info: PlayerInfoUpdateS2C,
    spawned_peers: Vec<SpawnEntityS2C>,
}

impl FullStackClient {
    fn connect(addr: SocketAddr) -> Self {
        let stream = TcpStream::connect(addr).expect("connect FullStackClient");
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
        assert_eq!(
            frame.packet_id,
            P::ID,
            "expected packet id {:#x}, got {:#x}",
            P::ID,
            frame.packet_id
        );
        P::decode(&frame.payload).expect("decode packet")
    }

    fn read_until_packet<P: Packet>(&mut self, what: &str) -> P {
        let deadline = Instant::now() + Duration::from_secs(15);
        while Instant::now() < deadline {
            let frame = self.read_raw();
            if frame.packet_id == P::ID {
                return P::decode(&frame.payload).expect("decode target packet");
            }
        }
        panic!("timed out waiting for {what}");
    }

    fn join_neoforge_play(
        &mut self,
        addr: SocketAddr,
        username: &str,
        uuid: [u8; 16],
        expected_peers: usize,
    ) -> JoinedPlayer {
        self.send(&Handshake {
            protocol_version: ProtocolVersion::V1_21_1.get(),
            server_addr: "127.0.0.1".to_owned(),
            server_port: addr.port(),
            next_state: 2,
        });
        self.send(&LoginStart {
            name: username.to_owned(),
            uuid,
        });
        let compression: SetCompression = self.read_typed();
        assert_eq!(compression.threshold, 256);
        self.threshold = Some(compression.threshold);
        let login_ok: LoginSuccess = self.read_typed();
        assert_eq!((login_ok.uuid, login_ok.username.as_str()), (uuid, username));
        self.send(&LoginAcknowledged);

        let packs: SelectKnownPacksS2C = self.read_typed();
        assert!(!packs.packs.is_empty());

        let register = CustomPayloadPacket::new(
            CHANNEL_MINECRAFT_REGISTER,
            encode_register_channels(&[CHANNEL_NEOFORGE_REGISTER]),
        );
        self.send_raw(CONFIG_CUSTOM_PAYLOAD_C2S_ID, &register.encode());

        let ack_frame = self.read_raw();
        assert_eq!(ack_frame.packet_id, CONFIG_CUSTOM_PAYLOAD_S2C_ID);
        let ack_cp = CustomPayloadPacket::decode(&ack_frame.payload).expect("decode register ack");
        assert_eq!(
            decode_register_channels(&ack_cp.data).expect("decode ack channels"),
            vec![CHANNEL_NEOFORGE_REGISTER.to_owned()]
        );

        let sync_frame = self.read_raw();
        assert_eq!(sync_frame.packet_id, CONFIG_CUSTOM_PAYLOAD_S2C_ID);
        let sync = ModdedRegistrySyncPayload::from_custom_payload_bytes(&sync_frame.payload)
            .expect("decode ModdedRegistrySyncPayload");
        assert_eq!(sync.loader, SyncLoader::NeoForge);
        assert!(
            sync.snapshots
                .iter()
                .find(|s| s.registry_name == "minecraft:block")
                .is_some_and(|s| s.entries.iter().any(|e| e.name == "fullmod:solar_pipe")),
            "block registry snapshot must contain fullmod:solar_pipe"
        );
        assert!(
            sync.snapshots
                .iter()
                .find(|s| s.registry_name == "minecraft:item")
                .is_some_and(|s| s.entries.iter().any(|e| e.name == "fullmod:solar_pipe")),
            "item registry snapshot must contain fullmod:solar_pipe"
        );

        self.send(&SelectKnownPacksC2S { packs: packs.packs });
        for _ in 0..11 {
            let reg: RegistryDataS2C = self.read_typed();
            assert!(!reg.entries.is_empty());
        }
        let _tags: UpdateTagsS2C = self.read_typed();
        let _finish: FinishConfiguration = self.read_typed();
        self.send(&AcknowledgeFinishConfiguration);

        let play_login: VanillaPlayLoginS2C = self.read_typed();
        assert_eq!(play_login.max_players, 32);
        let spawn_pos: SetDefaultSpawnPositionS2C = self.read_typed();
        let held: SetHeldItemS2C = self.read_typed();
        let _event: GameEventS2C = self.read_typed();
        let center_chunk: SetCenterChunk = self.read_typed();
        let _bs: ChunkBatchStartS2C = self.read_typed();
        let mut received_chunks = Vec::new();
        loop {
            let frame = self.read_raw();
            if frame.packet_id == ChunkBatchFinishedS2C::ID {
                let _bf = ChunkBatchFinishedS2C::decode(&frame.payload).expect("ChunkBatchFinished");
                break;
            }
            assert_eq!(frame.packet_id, ChunkDataPacket::ID);
            let chunk = ChunkDataPacket::decode(&frame.payload).expect("ChunkDataPacket");
            assert!(!chunk.section_data.is_empty());
            received_chunks.push((chunk.chunk_x, chunk.chunk_z));
        }
        let sync_pos: SynchronizePlayerPosition = self.read_typed();
        let keep_alive: PlayKeepAliveS2C = self.read_typed();
        assert_eq!(keep_alive.keep_alive_id, PLAY_KEEP_ALIVE_ID);
        let recipes: UpdateRecipesS2C = self.read_typed();
        assert!(
            recipes
                .recipes
                .iter()
                .any(|r| r.id == "fullmod:solar_pipe" && r.result_item == "fullmod:solar_pipe"),
            "UpdateRecipesS2C must contain fullmod:solar_pipe"
        );
        let health: SetHealthS2C = self.read_typed();
        let xp: SetExperienceS2C = self.read_typed();
        let _time: UpdateTimeS2C = self.read_typed();
        let player_info: PlayerInfoUpdateS2C = self.read_typed();
        let mut spawned_peers = Vec::with_capacity(expected_peers);
        for _ in 0..expected_peers {
            spawned_peers.push(self.read_typed::<SpawnEntityS2C>());
        }

        self.send(&ConfirmTeleportationC2S {
            teleport_id: sync_pos.teleport_id,
        });
        self.send(&ChunkBatchReceivedC2S {
            chunks_per_tick: 5.0,
        });
        self.send(&PlayKeepAliveC2S {
            keep_alive_id: keep_alive.keep_alive_id,
        });

        JoinedPlayer {
            entity_id: play_login.entity_id,
            held_slot: held.slot,
            spawn_pos,
            center_chunk,
            received_chunks,
            sync_pos,
            health,
            xp,
            player_info,
            spawned_peers,
        }
    }

    fn disconnect(self) {
        if self.stream.shutdown(Shutdown::Both).is_err() {
            // Socket closes on drop.
        }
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

#[test]
fn full_stack_dropin_boot_multiplayer_cow_and_warm_reboot() {
    let root = temp_root("main");
    let pack = root.0.join("pack");
    let cache_dir = root.0.join("external-cache");
    for sub in [
        "mods",
        "plugins",
        "config",
        "kubejs/server_scripts",
        "world/region",
        "world/playerdata",
    ] {
        std::fs::create_dir_all(pack.join(sub)).expect("create pack dirs");
    }

    std::fs::write(
        pack.join("server.properties"),
        "motd=MC Hyper Full Stack\nmax-players=32\nnetwork-compression-threshold=256\nlevel-name=world\nserver-port=25575\nonline-mode=false\n",
    )
    .expect("write server.properties");

    let ticker_class = single_method_class("com/example/fullmod/SolarPipeTicker", "tick", 5);
    let gameplay_jar = stored_zip(&[
        (
            "META-INF/neoforge.mods.toml",
            b"modLoader=\"javafml\"\nloaderVersion=\"[4,)\"\nlicense=\"MIT\"\n[[mods]]\nmodId=\"fullmod\"\nversion=\"1.0.0\"\ndisplayName=\"Full Mod\"\n",
        ),
        (
            "META-INF/accesstransformer.cfg",
            b"public net.minecraft.server.level.ServerLevel f_8546_ # chunkSource\npublic net.minecraft.world.level.chunk.LevelChunk setLoaded(Z)V\n",
        ),
        (
            "assets/fullmod/blockstates/solar_pipe.json",
            br#"{"variants":{"":{"model":"fullmod:block/solar_pipe"}}}"#,
        ),
        (
            "assets/fullmod/models/item/solar_pipe.json",
            br#"{"parent":"fullmod:block/solar_pipe"}"#,
        ),
        (
            "data/fullmod/recipe/solar_pipe.json",
            br#"{"type":"minecraft:crafting_shaped","pattern":["III"],"key":{"I":{"item":"minecraft:copper_ingot"}},"result":{"id":"fullmod:solar_pipe","count":1}}"#,
        ),
        ("com/example/fullmod/SolarPipeTicker.class", &ticker_class),
    ]);
    std::fs::write(pack.join("mods/gameplay-mod.jar"), gameplay_jar).expect("write gameplay-mod.jar");

    let light_mixin_class =
        single_method_class("com/example/perfbandaid/mixin/LightingEngineMixin", "tick", 3);
    let ai_mixin_class =
        single_method_class("com/example/perfbandaid/mixin/EntityAiMixin", "tick", 4);
    let perf_jar = stored_zip(&[
        (
            "META-INF/neoforge.mods.toml",
            b"modLoader=\"javafml\"\nloaderVersion=\"[4,)\"\nlicense=\"MIT\"\n[[mods]]\nmodId=\"perfbandaid\"\nversion=\"1.0.0\"\ndisplayName=\"Perf Bandaid\"\n",
        ),
        (
            "perfbandaid.mixins.json",
            br#"{"required":true,"package":"com.example.perfbandaid.mixin","compatibilityLevel":"JAVA_21","mixins":["LightingEngineMixin","EntityAiMixin"]}"#,
        ),
        (
            "com/example/perfbandaid/mixin/LightingEngineMixin.class",
            &light_mixin_class,
        ),
        (
            "com/example/perfbandaid/mixin/EntityAiMixin.class",
            &ai_mixin_class,
        ),
    ]);
    std::fs::write(pack.join("mods/perf-bandaid.jar"), perf_jar).expect("write perf-bandaid.jar");

    let plugin_jar = stored_zip(&[(
        "plugin.yml",
        b"name: GreetPlugin\nversion: 1.0\nmain: example.GreetPlugin\ncommands:\n  greet:\n    description: Greetings from GreetPlugin\n    aliases:\n      - yo\n",
    )]);
    std::fs::write(pack.join("plugins/greet-plugin.jar"), plugin_jar).expect("write greet-plugin.jar");

    std::fs::write(
        pack.join("config/pack.toml"),
        b"[full_stack]\nenabled = true\nsolar_rate = 4\n",
    )
    .expect("write config/pack.toml");

    std::fs::write(
        pack.join("kubejs/server_scripts/tweaks.js"),
        b"ServerEvents.recipes(event => {\n  event.shaped('fullmod:solar_pipe', ['III'])\n})\n",
    )
    .expect("write kubejs script");

    let world_dir = pack.join("world");
    write_gzip_level_dat(&world_dir, (32, 70, -16));

    // Chunk (2, -1) and untouched chunk (3, -1) live in r.0.-1.mca.
    // Slot = (x.rem_euclid(32)) + (z.rem_euclid(32)) * 32 = x + 31 * 32.
    let slot_spawn = 2usize + 31 * 32; // 994
    let slot_untouched = 3usize + 31 * 32; // 995
    let mut region = RegionFile::new();
    let orig_chunk_2_neg1 = build_chunk_root(2, -1);
    region.chunks[slot_spawn] = Some(RegionChunk {
        index: slot_spawn,
        timestamp: 1_700_000_001,
        compression: COMPRESSION_ZLIB,
        root: orig_chunk_2_neg1.clone(),
    });
    region.timestamps[slot_spawn] = 1_700_000_001;
    region.chunks[slot_untouched] = Some(RegionChunk {
        index: slot_untouched,
        timestamp: 1_700_000_002,
        compression: COMPRESSION_GZIP,
        root: build_chunk_root(3, -1),
    });
    region.timestamps[slot_untouched] = 1_700_000_002;
    let mca_path = world_dir.join("region/r.0.-1.mca");
    let initial_mca_bytes = region.to_bytes().expect("encode r.0.-1.mca");
    std::fs::write(&mca_path, &initial_mca_bytes).expect("write r.0.-1.mca");
    let initial_raw_slots = raw_slot_payloads(&initial_mca_bytes);

    let uuid_a: [u8; 16] = [
        0x10, 0x11, 0x12, 0x13, 0x20, 0x21, 0x30, 0x31, 0x40, 0x41, 0x50, 0x51, 0x52, 0x53, 0x54,
        0x55,
    ];
    let uuid_b: [u8; 16] = [
        0xa0, 0xa1, 0xa2, 0xa3, 0xb0, 0xb1, 0xc0, 0xc1, 0xd0, 0xd1, 0xe0, 0xe1, 0xe2, 0xe3, 0xe4,
        0xe5,
    ];
    let orig_player_a = build_modded_player_root(&uuid_a);
    let player_a_path = world_dir
        .join("playerdata")
        .join(format!("{}.dat", format_uuid_dashed(&uuid_a)));
    PlayerSave::from_root(orig_player_a.clone())
        .expect("build PlayerSave A")
        .save_atomic(&player_a_path)
        .expect("write player_a.dat");

    let immutable_subpaths = ["server.properties", "mods", "plugins", "config", "kubejs"];
    let immutable_before = snapshot_paths(&pack, &immutable_subpaths);

    // 1) Read-only --doctor inspection (library + CLI binary).
    let doctor_report = inspect_pack_dir(&pack, None).expect("inspect_pack_dir");
    let doctor_text = format_dropin_report(&doctor_report);
    assert!(doctor_text.len() <= 2048, "doctor output <= 2 KB");
    assert!(doctor_text.contains("verdict=ReadyMcHyperTrumps"), "{doctor_text}");
    assert!(doctor_text.contains("active_families=12/12"), "{doctor_text}");
    assert!(doctor_report.access_plan.merged_rules.len() >= 2);
    assert!(doctor_report.config_inventory.config_files >= 1);
    assert!(doctor_report.config_inventory.total_kubejs_scripts() >= 1);
    assert!(doctor_report.config_inventory.kubejs_recipe_hooks >= 1);
    assert!(doctor_text.contains("details: at_rules="), "{doctor_text}");

    let doctor_cli = Command::new(env!("CARGO_BIN_EXE_mchyper-server"))
        .arg("--doctor")
        .arg(&pack)
        .output()
        .expect("run mchyper-server --doctor");
    assert!(doctor_cli.status.success(), "--doctor failed: {:?}", doctor_cli);
    let doctor_stdout = String::from_utf8_lossy(&doctor_cli.stdout);
    assert!(
        doctor_stdout.contains("verdict=ReadyMcHyperTrumps")
            && doctor_stdout.contains("active_families=12/12")
            && doctor_stdout.contains("at_rules=2")
            && doctor_stdout.contains("configs=1")
            && doctor_stdout.contains("kubejs_scripts=1")
            && doctor_stdout.contains("recipe_hooks=2"),
        "unexpected --doctor stdout:\n{doctor_stdout}"
    );
    assert_eq!(
        snapshot_paths(&pack, &immutable_subpaths),
        immutable_before,
        "--doctor must be strictly read-only"
    );

    // 2) Boot #1: cold AOT manifest + cold MCHREG01 + CoW save + multiplayer visibility.
    let mut session1 = start_dropin_vanilla_multiplayer(
        &pack,
        DropInVanillaOptions {
            bind_override: Some("127.0.0.1:0".to_owned()),
            aot_cache_dir: Some(cache_dir.clone()),
            world_override: None,
            aot_compile_limit: 4,
            sync_content: true,
            save_world: true,
            mod_jars: Vec::new(),
            platform_lib_dirs: Vec::new(),
        },
    )
    .expect("boot #1 start_dropin_vanilla_multiplayer");

    assert_eq!(session1.aot_cache_hits(), 0, "cold boot must miss AOT cache");
    assert!(
        session1.aot_manifest_symbols() >= 1,
        "cold boot must build non-empty O(1) manifest"
    );
    assert!(
        session1.aot_classes_suppressed() >= 2,
        "perf-bandaid mixins must be suppressed: {:?}",
        session1.aot_stats()
    );
    assert!(
        session1
            .aot_manifest()
            .lookup("com/example/fullmod/SolarPipeTicker", "tick")
            .is_some(),
        "gameplay-mod SolarPipeTicker::tick must be in O(1) manifest"
    );
    assert!(
        session1
            .aot_manifest()
            .lookup("com/example/perfbandaid/mixin/LightingEngineMixin", "tick")
            .is_none()
            && session1
                .aot_manifest()
                .lookup("com/example/perfbandaid/mixin/EntityAiMixin", "tick")
                .is_none(),
        "0 native symbols may be emitted for suppressed perf-bandaid mixins"
    );
    let manifest_bytes = std::fs::read(cache_dir.join("manifest.mchaot")).expect("read manifest");
    assert!(manifest_bytes.starts_with(b"MCHAOT01"));

    assert!(!session1.content_cache_hit, "cold boot must extract MCHREG01");
    assert!(session1.content_recipes >= 1);
    assert_eq!(session1.server().spawn_pos(), (32, 70, -16));
    assert_eq!(session1.native_executor().compiled_count(), 1);
    assert_eq!(session1.native_executor().suppressed_count(), 2);
    let tick_reports = session1.step_native_mod_ticks(2);
    assert_eq!(tick_reports[0].return_values, vec![5]);
    assert!(
        session1
            .banner()
            .contains(&format!("aot_manifest_symbols={}", session1.aot_manifest_symbols())),
        "banner missing aot_manifest_symbols: {}",
        session1.banner()
    );

    let (boot1_syms, boot1_methods, boot1_bytes, boot1_recipes) = (
        session1.aot_manifest_symbols(),
        session1.aot_methods_compiled(),
        session1.aot_total_o_bytes(),
        session1.content_recipes,
    );
    let addr = session1.addr();

    // Connect PlayerA and PlayerB concurrently.
    let mut client_a = FullStackClient::connect(addr);
    let snap_a = client_a.join_neoforge_play(addr, "PlayerA", uuid_a, 0);
    assert_eq!(snap_a.spawn_pos.location, WireBlockPos::new(32, 70, -16));
    assert_eq!((snap_a.center_chunk.chunk_x, snap_a.center_chunk.chunk_z), (2, -1));
    assert!(snap_a.received_chunks.contains(&(2, -1)));
    assert_eq!((snap_a.sync_pos.x, snap_a.sync_pos.y, snap_a.sync_pos.z), (32.5, 70.0, -15.5));
    assert_eq!(snap_a.held_slot, 2);
    assert_eq!(snap_a.health.health, 19.0);
    assert_eq!(snap_a.xp.level, 5);
    assert!(
        snap_a
            .player_info
            .entries
            .iter()
            .any(|e| e.uuid == uuid_a && e.name == "PlayerA")
    );

    let mut client_b = FullStackClient::connect(addr);
    let snap_b = client_b.join_neoforge_play(addr, "PlayerB", uuid_b, 1);
    assert!(
        snap_b
            .player_info
            .entries
            .iter()
            .any(|e| e.uuid == uuid_a && e.name == "PlayerA")
            && snap_b
                .player_info
                .entries
                .iter()
                .any(|e| e.uuid == uuid_b && e.name == "PlayerB"),
        "PlayerB Tab list must include both players"
    );
    assert_eq!(snap_b.spawned_peers.len(), 1);
    assert_eq!(snap_b.spawned_peers[0].entity_id, snap_a.entity_id);
    assert_eq!(snap_b.spawned_peers[0].entity_type, ENTITY_TYPE_PLAYER);

    let info_b_on_a: PlayerInfoUpdateS2C = client_a.read_until_packet("PlayerInfoUpdateS2C(B)");
    assert!(
        info_b_on_a
            .entries
            .iter()
            .any(|e| e.uuid == uuid_b && e.name == "PlayerB")
    );
    let spawn_b_on_a: SpawnEntityS2C = client_a.read_until_packet("SpawnEntityS2C(B)");
    assert_eq!(spawn_b_on_a.entity_id, snap_b.entity_id);

    // PlayerA moves -> PlayerB receives TeleportEntityS2C.
    client_a.send(&SetPlayerPositionAndRotationC2S {
        x: 36.25,
        y: 71.0,
        z: -11.75,
        yaw: 90.0,
        pitch: 0.0,
        on_ground: true,
    });
    client_a.send(&SetHeldItemC2S { slot: 4 });
    let tp: TeleportEntityS2C = client_b.read_until_packet("TeleportEntityS2C(PlayerA)");
    assert_eq!(tp.entity_id, snap_a.entity_id);
    assert_eq!((tp.x, tp.y, tp.z), (36.25, 71.0, -11.75));

    // PlayerA chats -> both PlayerA and PlayerB receive "<PlayerA> solar grid online!".
    client_a.send(&ChatMessageC2S {
        message: "solar grid online!".to_owned(),
        timestamp: 1_700_000_000_000,
        salt: 9,
        signature: None,
        message_count: 0,
        acknowledged: [0; 3],
    });
    let chat_a: SystemChatMessageS2C = client_a.read_until_packet("chat on A");
    let chat_b: SystemChatMessageS2C = client_b.read_until_packet("chat on B");
    assert!(String::from_utf8_lossy(&chat_a.content_nbt).contains("<PlayerA> solar grid online!"));
    assert!(String::from_utf8_lossy(&chat_b.content_nbt).contains("<PlayerA> solar grid online!"));

    // PlayerA queries /recipes fullmod:solar_pipe.
    client_a.send(&ChatCommandC2S {
        command: "recipes fullmod:solar_pipe".to_owned(),
    });
    let recipe_reply: SystemChatMessageS2C = client_a.read_until_packet("/recipes reply");
    let recipe_text = String::from_utf8_lossy(&recipe_reply.content_nbt);
    assert!(
        recipe_text.contains("fullmod:solar_pipe") && recipe_text.contains("1 recipe(s)"),
        "unexpected /recipes reply: {recipe_text}"
    );

    // PlayerA invokes plugin alias /yo.
    client_a.send(&ChatCommandC2S {
        command: "yo".to_owned(),
    });
    let plugin_reply: SystemChatMessageS2C = client_a.read_until_packet("/yo plugin reply");
    let plugin_text = String::from_utf8_lossy(&plugin_reply.content_nbt);
    assert!(
        plugin_text.contains("GreetPlugin") && plugin_text.contains("Greetings from GreetPlugin"),
        "unexpected /yo reply: {plugin_text}"
    );

    // PlayerA opens /chest and moves items with strict conservation (dupes=0).
    client_a.send(&ChatCommandC2S {
        command: "chest".to_owned(),
    });
    let open: OpenScreenS2C = client_a.read_until_packet("OpenScreenS2C");
    let window_id = u8::try_from(open.window_id).expect("window_id fits u8");
    let slot0: ContainerSetSlotS2C = client_a.read_typed();
    let slot1: ContainerSetSlotS2C = client_a.read_typed();
    let initial_total = i64::from(slot0.item_count + slot1.item_count);
    assert_eq!(initial_total, 24);
    client_a.send(&ClickContainerC2S {
        window_id,
        state_id: slot0.state_id,
        slot: 0,
        button: 0,
        mode: 0,
        changed_slots: Vec::new(),
        carried_count: 0,
        carried_item_id: None,
    });
    let cleared0: ContainerSetSlotS2C = client_a.read_typed();
    assert_eq!(cleared0.item_count, 0);
    client_a.send(&ClickContainerC2S {
        window_id,
        state_id: cleared0.state_id,
        slot: 5,
        button: 0,
        mode: 0,
        changed_slots: Vec::new(),
        carried_count: 0,
        carried_item_id: None,
    });
    let placed5: ContainerSetSlotS2C = client_a.read_typed();
    assert_eq!((placed5.slot, placed5.item_count), (5, 16));
    assert_eq!(session1.server().last_container_total_items(), Some(24));
    client_a.send(&CloseContainerC2S { window_id });
    wait_until("container close counted", || {
        session1.server().containers_closed() >= 1
    });

    // PlayerA breaks block (33, 64, -16) -> air, places stone at (32, 65, -16).
    let break_pos = WireBlockPos::new(33, 64, -16);
    let place_pos = WireBlockPos::new(32, 65, -16);
    client_a.send(&PlayerActionC2S {
        status: 2,
        location: break_pos,
        face: 1,
        sequence: 10,
    });
    let ack_break: AcknowledgeBlockChangeS2C = client_a.read_until_packet("ack break");
    assert_eq!(ack_break.sequence, 10);
    let upd_break: BlockUpdate = client_a.read_until_packet("BlockUpdate break");
    assert_eq!((upd_break.pos, upd_break.block_state_id), (break_pos, 0));

    client_a.send(&UseItemOnC2S {
        hand: 0,
        location: place_pos,
        face: 1,
        cursor_x: 0.5,
        cursor_y: 0.5,
        cursor_z: 0.5,
        inside_block: false,
        sequence: 11,
    });
    let ack_place: AcknowledgeBlockChangeS2C = client_a.read_until_packet("ack place");
    assert_eq!(ack_place.sequence, 11);
    let upd_place: BlockUpdate = client_a.read_until_packet("BlockUpdate place");
    assert_eq!((upd_place.pos, upd_place.block_state_id), (place_pos, 1));

    // /save-all flushes both .mca block mutations and playerdata atomically.
    client_a.send(&ChatCommandC2S {
        command: "save-all".to_owned(),
    });
    let save_reply: SystemChatMessageS2C = client_a.read_until_packet("/save-all reply");
    let save_text = String::from_utf8_lossy(&save_reply.content_nbt);
    assert!(
        save_text.contains("saved chunks=1 blocks=2"),
        "expected saved chunks=1 blocks=2, got: {save_text}"
    );

    client_a.disconnect();
    let _: RemoveEntitiesS2C = client_b.read_until_packet("RemoveEntitiesS2C(A)");
    let _: PlayerInfoRemoveS2C = client_b.read_until_packet("PlayerInfoRemoveS2C(A)");
    client_b.disconnect();
    session1.shutdown();

    // 3) Boot #2: Warm Reboot on the same pack + world + external cache.
    let session2 = start_dropin_vanilla_multiplayer(
        &pack,
        DropInVanillaOptions {
            bind_override: Some("127.0.0.1:0".to_owned()),
            aot_cache_dir: Some(cache_dir.clone()),
            world_override: None,
            aot_compile_limit: 4,
            sync_content: true,
            save_world: false,
            mod_jars: Vec::new(),
            platform_lib_dirs: Vec::new(),
        },
    )
    .expect("boot #2 warm reboot");

    assert!(
        session2.aot_cache_hits() >= 1 && session2.aot_cache_hits() == session2.aot_jars_compiled(),
        "warm reboot must hit AOT cache: {:?}",
        session2.aot_stats()
    );
    assert!(session2.content_cache_hit, "warm reboot must hit MCHREG01 cache");
    assert_eq!(session2.aot_manifest_symbols(), boot1_syms);
    assert_eq!(session2.aot_methods_compiled(), boot1_methods);
    assert_eq!(session2.aot_total_o_bytes(), boot1_bytes);
    let (boot2_hits, boot2_syms) = (session2.aot_cache_hits(), session2.aot_manifest_symbols());

    // Reconnect PlayerA on warm reboot and confirm saved coordinates + recipes + spawn chunks.
    let mut client_a2 = FullStackClient::connect(session2.addr());
    let snap_a2 = client_a2.join_neoforge_play(session2.addr(), "PlayerA", uuid_a, 0);
    assert_eq!(
        (snap_a2.sync_pos.x, snap_a2.sync_pos.y, snap_a2.sync_pos.z),
        (36.25, 71.0, -11.75),
        "warm reboot must restore PlayerA's saved coordinates"
    );
    assert_eq!(snap_a2.held_slot, 4);
    client_a2.disconnect();
    session2.shutdown();

    // 4) Direct disk verification of .mca + playerdata + immutable pack files.
    let saved_mca_bytes = std::fs::read(&mca_path).expect("read saved r.0.-1.mca");
    let saved_raw_slots = raw_slot_payloads(&saved_mca_bytes);
    assert_eq!(
        saved_raw_slots[slot_untouched], initial_raw_slots[slot_untouched],
        "untouched chunk (3,-1) raw compressed bytes must stay bit-identical"
    );
    let saved_region = RegionFile::from_bytes(&saved_mca_bytes).expect("parse saved r.0.-1.mca");
    let saved_chunk_2_neg1 = &saved_region
        .chunk(slot_spawn)
        .expect("chunk (2,-1) present")
        .root;
    let saved_col = ChunkColumn::from_nbt(saved_chunk_2_neg1).expect("decode chunk (2,-1)");
    assert_eq!(
        saved_col.get_block_at(1, 64, 0).map(|e| e.name.as_str()),
        Some("minecraft:air"),
        "broken block (33,64,-16) must persist as air"
    );
    assert_eq!(
        saved_col.get_block_at(0, 65, 0).map(|e| e.name.as_str()),
        Some("minecraft:stone"),
        "placed block (32,65,-16) must persist as stone"
    );

    let mca_diffs = diff_modified_chunk_non_block_states(
        "chunk(2,-1)",
        &orig_chunk_2_neg1,
        saved_chunk_2_neg1,
        &BTreeSet::from([4i32]),
    );
    assert_eq!(
        mca_diffs.len(),
        0,
        "expected unexpected_diffs == 0 on chunk(2,-1) metadata: {mca_diffs:#?}"
    );
    assert_eq!(
        saved_chunk_2_neg1.get("block_entities"),
        orig_chunk_2_neg1.get("block_entities")
    );
    assert_eq!(
        saved_chunk_2_neg1.get("NeoForgeData"),
        orig_chunk_2_neg1.get("NeoForgeData")
    );

    let reloaded_player = PlayerSave::read_from_file(&player_a_path).expect("reload player_a.dat");
    assert_eq!(reloaded_player.pos, [36.25, 71.0, -11.75]);
    assert_eq!(reloaded_player.selected_item_slot, 4);
    let mut player_diffs = Vec::new();
    for key in ["DataVersion", "UUID", "ForgeData", "neoforge:attachments", "Inventory"] {
        match (orig_player_a.get(key), reloaded_player.raw_root.get(key)) {
            (Some(exp), Some(act)) => {
                if let Some(d) = diff_nbt(exp, act, key) {
                    player_diffs.push(d.to_string());
                }
            }
            _ => player_diffs.push(format!("missing key {key}")),
        }
    }
    assert_eq!(
        player_diffs.len(),
        0,
        "expected unexpected_diffs == 0 on playerdata: {player_diffs:?}"
    );

    assert_eq!(
        snapshot_paths(&pack, &immutable_subpaths),
        immutable_before,
        "server.properties, mods/, plugins/, config/, and kubejs/ must be 100% byte-identical"
    );

    eprintln!(
        "full_stack_dropin_e2e: boot1(aot_syms={boot1_syms}, methods={boot1_methods}, o_bytes={boot1_bytes}, recipes={boot1_recipes}) boot2(aot_hits={boot2_hits}, aot_syms={boot2_syms}, content_hit=true) mca_diffs=0 player_diffs=0"
    );
}

#[test]
fn cli_multiplayer_flag_works_for_pack_and_vanilla() {
    let root = temp_root("cli");
    let pack = root.0.join("pack");
    std::fs::create_dir_all(pack.join("mods")).expect("create mods");
    std::fs::write(
        pack.join("server.properties"),
        "motd=CLI Multiplayer Smoke\nmax-players=16\nnetwork-compression-threshold=256\nlevel-name=world\nserver-port=25576\nonline-mode=false\n",
    )
    .expect("write server.properties");
    let ticker = single_method_class("com/example/clismoke/SmokeTicker", "tick", 2);
    let jar = stored_zip(&[
        (
            "META-INF/neoforge.mods.toml",
            b"modLoader=\"javafml\"\nloaderVersion=\"[4,)\"\n[[mods]]\nmodId=\"clismoke\"\nversion=\"1.0.0\"\n",
        ),
        ("com/example/clismoke/SmokeTicker.class", &ticker),
    ]);
    std::fs::write(pack.join("mods/smoke.jar"), jar).expect("write smoke.jar");

    // 1) --serve --pack <pack> --vanilla --multiplayer
    let pack_out = Command::new(env!("CARGO_BIN_EXE_mchyper-server"))
        .current_dir(&root.0)
        .args([
            "--serve",
            "--pack",
            pack.to_str().expect("utf8 pack"),
            "--vanilla",
            "--multiplayer",
            "--bind",
            "127.0.0.1:0",
            "--max-ticks",
            "1",
        ])
        .output()
        .expect("run --serve --pack --vanilla --multiplayer");
    assert!(pack_out.status.success(), "pack CLI failed: {:?}", pack_out);
    let pack_stdout = String::from_utf8_lossy(&pack_out.stdout);
    assert!(
        pack_stdout.contains("multiplayer=true")
            && pack_stdout.contains("aot_manifest_symbols=1")
            && pack_stdout.contains("details: at_rules="),
        "pack CLI stdout missing expected fields:\n{pack_stdout}"
    );

    // 2) --serve --vanilla --multiplayer
    let vanilla_world = root.0.join("vanilla-world");
    let vanilla_out = Command::new(env!("CARGO_BIN_EXE_mchyper-server"))
        .current_dir(&root.0)
        .args([
            "--serve",
            "--vanilla",
            "--multiplayer",
            "--world",
            vanilla_world.to_str().expect("utf8 world"),
            "--bind",
            "127.0.0.1:0",
            "--max-ticks",
            "1",
        ])
        .output()
        .expect("run --serve --vanilla --multiplayer");
    assert!(
        vanilla_out.status.success(),
        "vanilla CLI failed: {:?}",
        vanilla_out
    );
    let vanilla_stdout = String::from_utf8_lossy(&vanilla_out.stdout);
    assert!(
        vanilla_stdout.contains("multiplayer=true"),
        "vanilla CLI stdout missing multiplayer=true:\n{vanilla_stdout}"
    );
}
