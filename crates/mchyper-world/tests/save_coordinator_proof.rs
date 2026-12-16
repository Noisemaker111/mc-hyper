//! Transactional Multi-Dimension Copy-On-Write World Save Coordinator Proofs:
//! 1. Full 3-Dimension + BlockEntity + 2-Player Transactional Save Proof:
//!    - Overworld (`region/`), Nether (`DIM-1/region/`), and custom dimension
//!      (`dimensions/custom_ns/mining_dim/region/`), each containing populated
//!      `.mca` chunks (mutated + untouched control chunks) with custom modded
//!      `block_entities` (`UpgradeModules`, `LockMode`) and `NeoForgeData`, plus
//!      2 players in `playerdata/` with `neoforge:attachments`, `ForgeData`,
//!      `abilities`, and `recipeBook`.
//!    - Executes ONE `flush_world_atomic` call mutating blocks in all 3
//!      dimensions, updating a chest's `Items` + generator's `Energy`, and
//!      saving both players' updated positions/XP.
//!    - Re-opens ALL 3 dimensions + both `playerdata/*.dat` files from disk and
//!      proves every mutated block, updated BlockEntity, and updated player
//!      state persisted accurately while untouched chunks stay raw-byte
//!      identical, all custom modded tags stay bit-identical (`unexpected_diffs == 0`),
//!      and zero stray `.tmp.*` files remain.
//! 2. Path-Traversal Negative Control:
//!    - Passing `uuid_dashed = "../evil"` (along with other unsafe paths) fails
//!      closed with `SaveCoordinatorError::InvalidInput` and writes ZERO files.

use std::collections::BTreeSet;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

use flate2::Compression;
use flate2::write::GzEncoder;
use mchyper_core::{BlockPos, ChunkPos};
use mchyper_world::SECTION_VOLUME;
use mchyper_world::block_entities::{BlockEntityItem, BlockEntityStore};
use mchyper_world::chunk::{ChunkColumn, PaletteEntry};
use mchyper_world::chunk_save::BlockMutation;
use mchyper_world::dimension::DimensionId;
use mchyper_world::mca::{
    CHUNK_SLOTS, COMPRESSION_ZLIB, RegionChunk, RegionFile, SECTOR_BYTES,
};
use mchyper_world::nbt::{
    NbtCompound, NbtList, NbtRoot, NbtTag, diff_compound_nbt, diff_nbt, encode_nbt,
};
use mchyper_world::palette::{bits_per_entry_for_palette, pack_section_indices};
use mchyper_world::playerdata::PlayerSave;
use mchyper_world::save_coordinator::{
    DimensionSaveBatch, PlayerSaveEntry, SaveCoordinatorError, WorldSaveRequest,
    flush_world_atomic,
};

struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        if let Err(err) = std::fs::remove_dir_all(&self.0) {
            eprintln!("temp cleanup for {} failed: {err}", self.0.display());
        }
    }
}

fn temp_dir(tag: &str) -> TempDir {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let unique = COUNTER.fetch_add(1, AtomicOrdering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "mchyper-save-coord-{tag}-{}-{nanos}-{unique}",
        std::process::id()
    ));
    std::fs::create_dir_all(&path).expect("create temp dir");
    TempDir(path)
}

fn compound(entries: Vec<(&str, NbtTag)>) -> NbtTag {
    NbtTag::Compound(NbtCompound::from_entries(
        entries
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
    ))
}

fn palette_entry_tag(name: &str, props: &[(&str, &str)]) -> NbtTag {
    let mut c = NbtCompound::new();
    c.insert("Name", NbtTag::String(name.to_string()));
    if !props.is_empty() {
        let mut p = NbtCompound::new();
        for (k, v) in props {
            p.insert(k, NbtTag::String((*v).to_string()));
        }
        c.insert("Properties", NbtTag::Compound(p));
    }
    NbtTag::Compound(c)
}

fn modern_section(y: i8, block_a: &str, block_b: &str) -> NbtTag {
    let palette = vec![
        palette_entry_tag("minecraft:air", &[]),
        palette_entry_tag(block_a, &[]),
        palette_entry_tag(block_b, &[("facing", "north")]),
    ];
    let mut indices = [0u16; SECTION_VOLUME];
    for (idx, slot) in indices.iter_mut().enumerate() {
        *slot = u16::try_from(idx % palette.len()).unwrap_or(0);
    }
    let bits = bits_per_entry_for_palette(palette.len());
    let mut block_states = NbtCompound::new();
    block_states.insert("palette", NbtTag::List(NbtList::new(10, palette)));
    block_states.insert(
        "data",
        NbtTag::LongArray(pack_section_indices(&indices, bits)),
    );

    let mut section = NbtCompound::new();
    section.insert("Y", NbtTag::Byte(y));
    section.insert("block_states", NbtTag::Compound(block_states));
    section.insert(
        "BlockLight",
        NbtTag::ByteArray(vec![0x5A; SECTION_VOLUME / 2]),
    );
    NbtTag::Compound(section)
}

fn neoforge_chunk_data(dim_label: &str, chunk_x: i32, chunk_z: i32) -> NbtTag {
    compound(vec![
        (
            "neoforge:attachments",
            compound(vec![
                (
                    "ars_nouveau:mana_chunk",
                    compound(vec![
                        ("flux", NbtTag::Double(256.75)),
                        (
                            "owner",
                            NbtTag::String(format!("{dim_label}_{chunk_x}_{chunk_z}")),
                        ),
                    ]),
                ),
                (
                    "mekanism:radiation",
                    NbtTag::ByteArray(vec![0, 7, -3, 127]),
                ),
            ]),
        ),
        ("CustomChecksum", NbtTag::Long(0x0123_4567_89AB_CDEF)),
    ])
}

fn build_chunk_root(
    dim_label: &str,
    chunk: ChunkPos,
    block_a: &str,
    block_b: &str,
    with_overworld_machines: bool,
) -> NbtRoot {
    let mut block_entities = Vec::new();
    if with_overworld_machines {
        let chest = compound(vec![
            ("id", NbtTag::String("ironchest:diamond_chest".to_string())),
            ("x", NbtTag::Int(3)),
            ("y", NbtTag::Int(64)),
            ("z", NbtTag::Int(5)),
            ("keepPacked", NbtTag::Byte(0)),
            (
                "Items",
                NbtTag::List(NbtList::new(
                    10,
                    vec![compound(vec![
                        ("Slot", NbtTag::Byte(0)),
                        ("id", NbtTag::String("mekanism:ingot_osmium".to_string())),
                        ("count", NbtTag::Int(64)),
                        (
                            "components",
                            compound(vec![(
                                "minecraft:custom_data",
                                compound(vec![("purity", NbtTag::Int(5))]),
                            )]),
                        ),
                    ])],
                )),
            ),
            (
                "UpgradeModules",
                NbtTag::List(NbtList::new(
                    10,
                    vec![compound(vec![
                        ("Type", NbtTag::String("speed".to_string())),
                        ("Level", NbtTag::Int(4)),
                    ])],
                )),
            ),
            ("LockMode", NbtTag::String("owner_only".to_string())),
        ]);

        let generator = compound(vec![
            (
                "id",
                NbtTag::String("mekanism:bio_generator".to_string()),
            ),
            ("x", NbtTag::Int(6)),
            ("y", NbtTag::Int(64)),
            ("z", NbtTag::Int(8)),
            ("keepPacked", NbtTag::Byte(0)),
            ("Energy", NbtTag::Int(10_000)),
            (
                "UpgradeModules",
                NbtTag::List(NbtList::new(
                    10,
                    vec![compound(vec![
                        ("Type", NbtTag::String("energy".to_string())),
                        ("Level", NbtTag::Int(8)),
                    ])],
                )),
            ),
            (
                "CustomCalibration",
                NbtTag::Double(f64::from_bits(0x4059_1234_5678_9ABC)),
            ),
        ]);
        block_entities.push(chest);
        block_entities.push(generator);
    } else {
        let bx = chunk.x * 16 + 4;
        let bz = chunk.z * 16 + 7;
        block_entities.push(compound(vec![
            ("id", NbtTag::String("pipez:item_pipe".to_string())),
            ("x", NbtTag::Int(bx)),
            ("y", NbtTag::Int(64)),
            ("z", NbtTag::Int(bz)),
            ("keepPacked", NbtTag::Byte(0)),
            (
                "UpgradeModules",
                NbtTag::List(NbtList::new(
                    10,
                    vec![compound(vec![("Tier", NbtTag::Int(3))])],
                )),
            ),
        ]));
    }

    let mut root = NbtCompound::new();
    root.insert("DataVersion", NbtTag::Int(3953));
    root.insert("xPos", NbtTag::Int(chunk.x));
    root.insert("zPos", NbtTag::Int(chunk.z));
    root.insert("yPos", NbtTag::Int(-4));
    root.insert("Status", NbtTag::String("minecraft:full".to_string()));
    root.insert(
        "sections",
        NbtTag::List(NbtList::new(10, vec![modern_section(4, block_a, block_b)])),
    );
    root.insert(
        "block_entities",
        NbtTag::List(NbtList::new(10, block_entities)),
    );
    root.insert(
        "NeoForgeData",
        neoforge_chunk_data(dim_label, chunk.x, chunk.z),
    );
    NbtRoot {
        name: String::new(),
        value: root,
    }
}

fn write_region(region_dir: &Path, chunks: &[(ChunkPos, NbtRoot)]) -> PathBuf {
    std::fs::create_dir_all(region_dir).expect("create region dir");
    let mut region = RegionFile::new();
    for (idx, (pos, root)) in chunks.iter().enumerate() {
        let slot = (pos.x.rem_euclid(32) as usize) + 32 * (pos.z.rem_euclid(32) as usize);
        let timestamp = 1_700_000_000 + u32::try_from(idx).unwrap_or(0);
        region.timestamps[slot] = timestamp;
        region.chunks[slot] = Some(RegionChunk {
            index: slot,
            timestamp,
            compression: COMPRESSION_ZLIB,
            root: root.clone(),
        });
    }
    let mca_path = region_dir.join("r.0.0.mca");
    std::fs::write(&mca_path, region.to_bytes().expect("encode region")).expect("write region");
    mca_path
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

fn slot_of(pos: ChunkPos) -> usize {
    (pos.x.rem_euclid(32) as usize) + 32 * (pos.z.rem_euclid(32) as usize)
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

fn diff_chunk_allowing(
    label: &str,
    before: &NbtRoot,
    after: &NbtRoot,
    mutated_section_ys: &BTreeSet<i32>,
    allow_block_entities_change: bool,
) -> Vec<String> {
    let mut diffs = Vec::new();
    if before.name != after.name {
        diffs.push(format!("{label}.name mismatch"));
    }

    let mut b_top = NbtCompound::new();
    for (k, v) in before.value.entries() {
        if k != "sections" && !(allow_block_entities_change && k == "block_entities") {
            b_top.insert(k, v.clone());
        }
    }
    let mut a_top = NbtCompound::new();
    for (k, v) in after.value.entries() {
        if k != "sections" && !(allow_block_entities_change && k == "block_entities") {
            a_top.insert(k, v.clone());
        }
    }
    if let Some(d) = diff_compound_nbt(&b_top, &a_top, label) {
        diffs.push(d.to_string());
    }

    match (before.get("sections"), after.get("sections")) {
        (Some(NbtTag::List(b_secs)), Some(NbtTag::List(a_secs))) => {
            if b_secs.element_type != a_secs.element_type
                || b_secs.items.len() != a_secs.items.len()
            {
                diffs.push(format!("{label}/sections shape changed"));
                return diffs;
            }
            for (idx, (b_item, a_item)) in
                b_secs.items.iter().zip(a_secs.items.iter()).enumerate()
            {
                let (NbtTag::Compound(b_sec), NbtTag::Compound(a_sec)) = (b_item, a_item) else {
                    if let Some(d) = diff_nbt(b_item, a_item, &format!("{label}/sections[{idx}]")) {
                        diffs.push(d.to_string());
                    }
                    continue;
                };
                let is_mutated = read_section_y(b_sec).is_some_and(|y| mutated_section_ys.contains(&y));
                if !is_mutated {
                    if let Some(d) =
                        diff_compound_nbt(b_sec, a_sec, &format!("{label}/sections[{idx}]"))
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
                    diff_compound_nbt(&b_rest, &a_rest, &format!("{label}/sections[{idx}]"))
                {
                    diffs.push(d.to_string());
                }
            }
        }
        (None, None) => {}
        _ => diffs.push(format!("{label}/sections presence mismatch")),
    }
    diffs
}

fn expected_palette_entry(name: &str, properties: &[(&str, &str)]) -> PaletteEntry {
    let mut props: Vec<(String, String)> = properties
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect();
    props.sort_by(|a, b| a.0.cmp(&b.0));
    PaletteEntry {
        name: name.to_string(),
        properties: props,
    }
}

fn gzip_bytes(raw: &[u8]) -> Vec<u8> {
    let mut enc = GzEncoder::new(Vec::new(), Compression::default());
    enc.write_all(raw).expect("gzip write");
    enc.finish().expect("gzip finish")
}

fn build_player_root(dimension: &str, x: f64, y: f64, z: f64, xp_level: i32, tag_seed: &str) -> NbtRoot {
    let mut root = NbtCompound::new();
    root.insert("DataVersion", NbtTag::Int(3953));
    root.insert(
        "Pos",
        NbtTag::List(NbtList::new(
            6,
            vec![NbtTag::Double(x), NbtTag::Double(y), NbtTag::Double(z)],
        )),
    );
    root.insert(
        "Rotation",
        NbtTag::List(NbtList::new(5, vec![NbtTag::Float(45.0), NbtTag::Float(0.0)])),
    );
    root.insert("Dimension", NbtTag::String(dimension.to_string()));
    root.insert("playerGameType", NbtTag::Int(0));
    root.insert("Health", NbtTag::Float(20.0));
    root.insert("foodLevel", NbtTag::Int(20));
    root.insert("XpLevel", NbtTag::Int(xp_level));
    root.insert("XpP", NbtTag::Float(0.25));
    root.insert("SelectedItemSlot", NbtTag::Int(0));
    root.insert(
        "Inventory",
        NbtTag::List(NbtList::new(
            10,
            vec![compound(vec![
                ("Slot", NbtTag::Byte(0)),
                ("id", NbtTag::String("mekanism:meka_tool".to_string())),
                ("count", NbtTag::Int(1)),
                (
                    "components",
                    compound(vec![(
                        "mekanism:energy",
                        compound(vec![("stored", NbtTag::Long(5_000_000))]),
                    )]),
                ),
            ])],
        )),
    );
    root.insert("EnderItems", NbtTag::List(NbtList::new(0, Vec::new())));
    root.insert(
        "neoforge:attachments",
        compound(vec![
            (
                "curios:inventory",
                compound(vec![("owner_tag", NbtTag::String(tag_seed.to_string()))]),
            ),
            (
                "ars_nouveau:mana",
                compound(vec![("current", NbtTag::Double(777.5))]),
            ),
        ]),
    );
    root.insert(
        "ForgeData",
        compound(vec![("quest_stage", NbtTag::Int(9))]),
    );
    root.insert(
        "abilities",
        compound(vec![("flySpeed", NbtTag::Float(0.05))]),
    );
    root.insert(
        "recipeBook",
        compound(vec![("isGuiOpen", NbtTag::Byte(0))]),
    );
    NbtRoot {
        name: String::new(),
        value: root,
    }
}

fn write_player_file(world_dir: &Path, uuid_dashed: &str, root: &NbtRoot) -> PathBuf {
    let dir = world_dir.join("playerdata");
    std::fs::create_dir_all(&dir).expect("create playerdata dir");
    let path = dir.join(format!("{uuid_dashed}.dat"));
    std::fs::write(&path, gzip_bytes(&encode_nbt(root))).expect("write player dat");
    path
}

fn find_tmp_files(dir: &Path) -> Vec<PathBuf> {
    let mut hits = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return hits;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            hits.extend(find_tmp_files(&path));
        } else if let Some(name) = path.file_name().and_then(|n| n.to_str())
            && name.contains(".tmp.")
        {
            hits.push(path);
        }
    }
    hits
}

fn snapshot_tree(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    fn walk(cur: &Path, base: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
        let mut entries: Vec<_> = std::fs::read_dir(cur)
            .expect("read dir")
            .map(|e| e.expect("dir entry"))
            .collect();
        entries.sort_by_key(|e| e.path());
        for entry in entries {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, base, out);
            } else {
                let rel = path.strip_prefix(base).expect("rel path").to_path_buf();
                let bytes = std::fs::read(&path).expect("read file");
                out.push((rel, bytes));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out
}

#[test]
fn three_dimension_block_entity_and_two_player_transactional_save_proof() {
    let tmp = temp_dir("3dim-2player");
    let world_dir = tmp.0.join("world");
    std::fs::create_dir_all(&world_dir).expect("create world dir");

    let ow_region_dir = world_dir.join("region");
    let nether_region_dir = world_dir.join("DIM-1").join("region");
    let custom_region_dir = world_dir
        .join("dimensions")
        .join("custom_ns")
        .join("mining_dim")
        .join("region");

    let c00 = ChunkPos::new(0, 0);
    let c10 = ChunkPos::new(1, 0);
    let c01 = ChunkPos::new(0, 1);
    let c20 = ChunkPos::new(2, 0);

    let ow_c00_before = build_chunk_root("overworld", c00, "minecraft:stone", "pipez:item_pipe", true);
    let ow_c10_before = build_chunk_root("overworld", c10, "minecraft:dirt", "minecraft:oak_log", false);
    let ow_mca = write_region(&ow_region_dir, &[(c00, ow_c00_before.clone()), (c10, ow_c10_before)]);

    let ne_c00_before = build_chunk_root("the_nether", c00, "minecraft:netherrack", "minecraft:basalt", false);
    let ne_c01_before = build_chunk_root("the_nether", c01, "minecraft:soul_sand", "minecraft:blackstone", false);
    let ne_mca = write_region(&nether_region_dir, &[(c00, ne_c00_before.clone()), (c01, ne_c01_before)]);

    let cu_c00_before = build_chunk_root("mining_dim", c00, "minecraft:deepslate", "custom_ns:crusher", false);
    let cu_c20_before = build_chunk_root("mining_dim", c20, "minecraft:tuff", "minecraft:copper_ore", false);
    let cu_mca = write_region(&custom_region_dir, &[(c00, cu_c00_before.clone()), (c20, cu_c20_before)]);

    let ow_untouched_raw = raw_slot_payloads(&std::fs::read(&ow_mca).expect("read ow"))[slot_of(c10)].clone();
    let ne_untouched_raw = raw_slot_payloads(&std::fs::read(&ne_mca).expect("read ne"))[slot_of(c01)].clone();
    let cu_untouched_raw = raw_slot_payloads(&std::fs::read(&cu_mca).expect("read cu"))[slot_of(c20)].clone();

    let p1_uuid = "11111111-1111-4111-8111-111111111111";
    let p2_uuid = "22222222-2222-4222-8222-222222222222";
    let p1_root_before = build_player_root("minecraft:overworld", 10.5, 64.0, -20.25, 12, "alpha");
    let p2_root_before = build_player_root("custom_ns:mining_dim", 128.0, 72.0, 256.5, 42, "beta");
    let p1_path = write_player_file(&world_dir, p1_uuid, &p1_root_before);
    let p2_path = write_player_file(&world_dir, p2_uuid, &p2_root_before);

    // Hydrate Overworld block entities and mutate chest Items + generator Energy.
    let be_store = BlockEntityStore::load_from_region_dir(&ow_region_dir, 16).expect("load be");
    let mut chest = be_store.get(BlockPos::new(3, 64, 5)).expect("chest").clone();
    chest.items[0].count = 40;
    chest.items.push(BlockEntityItem {
        slot: 1,
        id: "mekanism:ingot_osmium".to_string(),
        count: 24,
        extra_tags: Vec::new(),
    });
    let mut generator = be_store.get(BlockPos::new(6, 64, 8)).expect("generator").clone();
    generator.energy = Some(85_000);

    // Hydrate both players and mutate positions + XP.
    let mut p1_save = PlayerSave::read_from_file(&p1_path).expect("read p1");
    p1_save.pos = [312.25, 70.0, -918.75];
    p1_save.xp_level = 37;
    p1_save.xp_progress = 0.875;

    let mut p2_save = PlayerSave::read_from_file(&p2_path).expect("read p2");
    p2_save.pos = [-48.5, 112.0, 512.125];
    p2_save.xp_level = 99;
    p2_save.xp_progress = 0.5;

    // Issue ONE coordinated flush across all 3 dimensions + 2 players (passed unsorted to test determinism).
    let req = WorldSaveRequest {
        world_dir: world_dir.clone(),
        dimensions: vec![
            DimensionSaveBatch {
                dimension: DimensionId::new("custom_ns", "mining_dim"),
                block_mutations: vec![
                    BlockMutation::plain(BlockPos::new(4, 64, 4), "custom_ns:mythril_ore"),
                    BlockMutation::plain(BlockPos::new(5, 64, 5), "minecraft:diamond_block"),
                ],
                block_entity_updates: Vec::new(),
            },
            DimensionSaveBatch {
                dimension: DimensionId::the_nether(),
                block_mutations: vec![BlockMutation::plain(
                    BlockPos::new(2, 64, 2),
                    "minecraft:ancient_debris",
                )],
                block_entity_updates: Vec::new(),
            },
            DimensionSaveBatch {
                dimension: DimensionId::overworld(),
                block_mutations: vec![
                    BlockMutation::plain(BlockPos::new(0, 64, 0), "mekanism:steel_casing"),
                    BlockMutation::with_properties(
                        BlockPos::new(1, 64, 1),
                        "pipez:item_pipe",
                        vec![("facing".to_string(), "east".to_string())],
                    ),
                ],
                block_entity_updates: vec![chest, generator],
            },
        ],
        players: vec![
            PlayerSaveEntry {
                uuid_dashed: p2_uuid.to_string(),
                save: p2_save,
            },
            PlayerSaveEntry {
                uuid_dashed: p1_uuid.to_string(),
                save: p1_save,
            },
        ],
    };

    let report = flush_world_atomic(&req).expect("flush_world_atomic succeeds");
    assert_eq!(report.dimensions_flushed, 3);
    assert_eq!(report.blocks_mutated, 5);
    assert_eq!(report.block_entities_updated, 2);
    assert_eq!(report.players_saved, 2);
    assert_eq!(report.region_files_written, 4);
    assert_eq!(report.chunks_modified, 4);

    // Verify ZERO stray .tmp.* files anywhere in world_dir.
    assert!(
        find_tmp_files(&world_dir).is_empty(),
        "stray .tmp files found after flush: {:?}",
        find_tmp_files(&world_dir)
    );

    // Re-open all 3 dimensions from disk and verify block states, untouched chunks, and NBT preservation.
    let mut mutated_sections = BTreeSet::new();
    mutated_sections.insert(4);

    // 1) Overworld
    let ow_bytes_after = std::fs::read(&ow_mca).expect("read ow after");
    assert_eq!(
        raw_slot_payloads(&ow_bytes_after)[slot_of(c10)],
        ow_untouched_raw,
        "Overworld untouched chunk must stay raw-byte identical"
    );
    let ow_region_after = RegionFile::from_bytes(&ow_bytes_after).expect("parse ow after");
    let ow_c00_after = &ow_region_after.chunk(slot_of(c00)).expect("ow c00").root;
    let (ow_col, _) = ChunkColumn::from_nbt_with_era(ow_c00_after).expect("decode ow c00");
    assert_eq!(
        ow_col.get_block_at(0, 64, 0),
        Some(&expected_palette_entry("mekanism:steel_casing", &[]))
    );
    assert_eq!(
        ow_col.get_block_at(1, 64, 1),
        Some(&expected_palette_entry("pipez:item_pipe", &[("facing", "east")]))
    );
    let ow_diffs = diff_chunk_allowing("overworld/c00", &ow_c00_before, ow_c00_after, &mutated_sections, true);
    assert!(ow_diffs.is_empty(), "unexpected Overworld diffs: {ow_diffs:?}");

    // Verify Overworld BlockEntities + preserved UpgradeModules / LockMode / CustomCalibration.
    let be_after = BlockEntityStore::load_from_region_dir(&ow_region_dir, 16).expect("reload be");
    let chest_after = be_after.get(BlockPos::new(3, 64, 5)).expect("chest after");
    assert_eq!(chest_after.items.len(), 2);
    assert_eq!(chest_after.items[0].count, 40);
    assert_eq!(chest_after.items[1].count, 24);
    assert_eq!(chest_after.items[0].extra_tags, vec![(
        "components".to_string(),
        compound(vec![(
            "minecraft:custom_data",
            compound(vec![("purity", NbtTag::Int(5))]),
        )]),
    )]);
    assert_eq!(
        chest_after.raw_compound.get("LockMode"),
        Some(&NbtTag::String("owner_only".to_string()))
    );
    assert!(chest_after.raw_compound.get("UpgradeModules").is_some());

    let gen_after = be_after.get(BlockPos::new(6, 64, 8)).expect("gen after");
    assert_eq!(gen_after.energy, Some(85_000));
    assert_eq!(
        gen_after.raw_compound.get("CustomCalibration"),
        Some(&NbtTag::Double(f64::from_bits(0x4059_1234_5678_9ABC)))
    );
    assert!(gen_after.raw_compound.get("UpgradeModules").is_some());

    // 2) Nether
    let ne_bytes_after = std::fs::read(&ne_mca).expect("read ne after");
    assert_eq!(
        raw_slot_payloads(&ne_bytes_after)[slot_of(c01)],
        ne_untouched_raw,
        "Nether untouched chunk must stay raw-byte identical"
    );
    let ne_region_after = RegionFile::from_bytes(&ne_bytes_after).expect("parse ne after");
    let ne_c00_after = &ne_region_after.chunk(slot_of(c00)).expect("ne c00").root;
    let (ne_col, _) = ChunkColumn::from_nbt_with_era(ne_c00_after).expect("decode ne c00");
    assert_eq!(
        ne_col.get_block_at(2, 64, 2),
        Some(&expected_palette_entry("minecraft:ancient_debris", &[]))
    );
    let ne_diffs = diff_chunk_allowing("the_nether/c00", &ne_c00_before, ne_c00_after, &mutated_sections, false);
    assert!(ne_diffs.is_empty(), "unexpected Nether diffs: {ne_diffs:?}");

    // 3) Custom dimension (custom_ns:mining_dim)
    let cu_bytes_after = std::fs::read(&cu_mca).expect("read cu after");
    assert_eq!(
        raw_slot_payloads(&cu_bytes_after)[slot_of(c20)],
        cu_untouched_raw,
        "Custom dim untouched chunk must stay raw-byte identical"
    );
    let cu_region_after = RegionFile::from_bytes(&cu_bytes_after).expect("parse cu after");
    let cu_c00_after = &cu_region_after.chunk(slot_of(c00)).expect("cu c00").root;
    let (cu_col, _) = ChunkColumn::from_nbt_with_era(cu_c00_after).expect("decode cu c00");
    assert_eq!(
        cu_col.get_block_at(4, 64, 4),
        Some(&expected_palette_entry("custom_ns:mythril_ore", &[]))
    );
    assert_eq!(
        cu_col.get_block_at(5, 64, 5),
        Some(&expected_palette_entry("minecraft:diamond_block", &[]))
    );
    let cu_diffs = diff_chunk_allowing("mining_dim/c00", &cu_c00_before, cu_c00_after, &mutated_sections, false);
    assert!(cu_diffs.is_empty(), "unexpected custom_dim diffs: {cu_diffs:?}");

    // 4) Re-open both players and verify Pos/XpLevel/XpP + 100% custom tag preservation.
    let p1_after = PlayerSave::read_from_file(&p1_path).expect("reload p1");
    assert_eq!(p1_after.pos, [312.25, 70.0, -918.75]);
    assert_eq!(p1_after.xp_level, 37);
    assert_eq!(p1_after.xp_progress, 0.875);

    let p2_after = PlayerSave::read_from_file(&p2_path).expect("reload p2");
    assert_eq!(p2_after.pos, [-48.5, 112.0, 512.125]);
    assert_eq!(p2_after.xp_level, 99);
    assert_eq!(p2_after.xp_progress, 0.5);

    for (label, before, after) in [
        ("p1", &p1_root_before, &p1_after.raw_root),
        ("p2", &p2_root_before, &p2_after.raw_root),
    ] {
        let mut b_rest = NbtCompound::new();
        for (k, v) in before.value.entries() {
            if !matches!(k.as_str(), "Pos" | "XpLevel" | "XpP") {
                b_rest.insert(k, v.clone());
            }
        }
        let mut a_rest = NbtCompound::new();
        for (k, v) in after.value.entries() {
            if !matches!(k.as_str(), "Pos" | "XpLevel" | "XpP") {
                a_rest.insert(k, v.clone());
            }
        }
        let diff = diff_compound_nbt(&b_rest, &a_rest, label);
        assert!(
            diff.is_none(),
            "unexpected player NBT diff for {label}: {diff:?}"
        );
    }
}

#[test]
fn path_traversal_negative_control_fails_closed_and_writes_zero_files() {
    let tmp = temp_dir("neg-traversal");
    let world_dir = tmp.0.join("world");
    let ow_region_dir = world_dir.join("region");

    let c00 = ChunkPos::new(0, 0);
    let ow_c00 = build_chunk_root("overworld", c00, "minecraft:stone", "pipez:item_pipe", false);
    write_region(&ow_region_dir, &[(c00, ow_c00)]);

    let dummy_player = PlayerSave::from_root(build_player_root(
        "minecraft:overworld",
        0.0,
        64.0,
        0.0,
        1,
        "neg",
    ))
    .expect("build dummy player");

    let before_snapshot = snapshot_tree(&tmp.0);

    for evil_uuid in ["../evil", "..\\evil", "sub/evil", "sub\\evil", "", ".", "a:b"] {
        let req = WorldSaveRequest {
            world_dir: world_dir.clone(),
            dimensions: vec![DimensionSaveBatch {
                dimension: DimensionId::overworld(),
                block_mutations: vec![BlockMutation::plain(
                    BlockPos::new(0, 64, 0),
                    "minecraft:diamond_block",
                )],
                block_entity_updates: Vec::new(),
            }],
            players: vec![PlayerSaveEntry {
                uuid_dashed: evil_uuid.to_string(),
                save: dummy_player.clone(),
            }],
        };

        let err = flush_world_atomic(&req).expect_err("must reject unsafe uuid_dashed");
        assert!(
            matches!(err, SaveCoordinatorError::InvalidInput(_)),
            "expected InvalidInput for {evil_uuid:?}, got {err:?}"
        );
        assert!(
            !tmp.0.join("evil.dat").exists(),
            "evil.dat must not be created outside world_dir"
        );
        assert!(
            !world_dir.join("playerdata").exists(),
            "playerdata dir must not be created on pre-flight failure"
        );
    }

    let after_snapshot = snapshot_tree(&tmp.0);
    assert_eq!(
        before_snapshot, after_snapshot,
        "fail-closed validation must write ZERO files on disk"
    );
    assert!(find_tmp_files(&tmp.0).is_empty());
}
