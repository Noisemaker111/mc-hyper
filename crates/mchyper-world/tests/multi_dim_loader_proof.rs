//! Phase 25 Wave 25C Proof Suite for `MultiDimWorld` (`multi_dim_loader.rs`):
//! 1. `three_dimension_portal_travel_and_atomic_cow_round_trip`:
//!    4-dimension world (Overworld + Nether + End + `custom_mod:mining`),
//!    exact portal coordinate transforms (8:1, End platform, 1:1 custom),
//!    lazy window hydration + skip-already-loaded, 3-dimension block + chest
//!    BlockEntity CoW flush, reopen verification with `unexpected_diffs == 0`,
//!    raw-byte identical untouched chunks, and zero `.tmp` files.
//! 2. `fail_closed_unknown_dimension_and_read_only_open`:
//!    Unknown dimension portal travel fails closed with `UnknownDimension`,
//!    absent `level.dat` defaults spawn to `(0, 80, 0)`, zero disk writes on
//!    open/reject, and failed flush preserves pending mutation queues.
//! 3. `real_atm10_world_multi_dim_discovery_and_window_load`:
//!    Read-only discovery + spawn radius-2 hydration on ATM10 when present
//!    (graceful skip on Windows / when absent).

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

use flate2::Compression;
use flate2::write::GzEncoder;
use mchyper_core::{BlockPos, ChunkPos};
use mchyper_world::SECTION_VOLUME;
use mchyper_world::block_entities::{BlockEntityItem, BlockEntityRecord};
use mchyper_world::chunk::PaletteEntry;
use mchyper_world::chunk_save::BlockMutation;
use mchyper_world::dimension::DimensionId;
use mchyper_world::mca::{
    CHUNK_SLOTS, COMPRESSION_ZLIB, RegionChunk, RegionFile, SECTOR_BYTES,
};
use mchyper_world::multi_dim_loader::{MultiDimError, MultiDimWorld};
use mchyper_world::nbt::{
    NbtCompound, NbtList, NbtRoot, NbtTag, diff_compound_nbt, diff_nbt, encode_nbt,
};
use mchyper_world::palette::{bits_per_entry_for_palette, pack_section_indices};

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
        "mchyper-multidim-{tag}-{}-{nanos}-{unique}",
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

struct ChunkSpec<'a> {
    dim_label: &'a str,
    chunk: ChunkPos,
    section_y: i8,
    block_a: &'a str,
    block_b: &'a str,
    chest_pos: BlockPos,
    initial_item_id: &'a str,
    initial_count: i32,
}

fn build_chunk_root(spec: ChunkSpec<'_>) -> NbtRoot {
    let chest = compound(vec![
        ("id", NbtTag::String("minecraft:chest".to_string())),
        ("x", NbtTag::Int(spec.chest_pos.x)),
        ("y", NbtTag::Int(spec.chest_pos.y)),
        ("z", NbtTag::Int(spec.chest_pos.z)),
        ("keepPacked", NbtTag::Byte(0)),
        (
            "Items",
            NbtTag::List(NbtList::new(
                10,
                vec![compound(vec![
                    ("Slot", NbtTag::Byte(0)),
                    ("id", NbtTag::String(spec.initial_item_id.to_string())),
                    ("count", NbtTag::Int(spec.initial_count)),
                    (
                        "components",
                        compound(vec![(
                            "minecraft:custom_data",
                            compound(vec![("tier", NbtTag::Int(2))]),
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
                    ("Level", NbtTag::Int(3)),
                ])],
            )),
        ),
        ("LockMode", NbtTag::String("owner_only".to_string())),
    ]);

    let neoforge_data = compound(vec![
        ("DimLabel", NbtTag::String(spec.dim_label.to_string())),
        ("ChunkChecksum", NbtTag::Long(0x0123_4567_89AB_CDEF)),
    ]);

    let mut root = NbtCompound::new();
    root.insert("DataVersion", NbtTag::Int(3953));
    root.insert("xPos", NbtTag::Int(spec.chunk.x));
    root.insert("zPos", NbtTag::Int(spec.chunk.z));
    root.insert("yPos", NbtTag::Int(-4));
    root.insert("Status", NbtTag::String("minecraft:full".to_string()));
    root.insert(
        "sections",
        NbtTag::List(NbtList::new(
            10,
            vec![modern_section(spec.section_y, spec.block_a, spec.block_b)],
        )),
    );
    root.insert("block_entities", NbtTag::List(NbtList::new(10, vec![chest])));
    root.insert("NeoForgeData", neoforge_data);
    NbtRoot {
        name: String::new(),
        value: root,
    }
}

fn write_region(region_dir: &Path, filename: &str, chunks: &[(ChunkPos, NbtRoot)]) -> PathBuf {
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
    let mca_path = region_dir.join(filename);
    std::fs::write(&mca_path, region.to_bytes().expect("encode region")).expect("write region");
    mca_path
}

fn write_level_dat(world_dir: &Path, spawn: BlockPos) {
    let data = compound(vec![
        ("LevelName", NbtTag::String("MultiDim Proof".to_string())),
        ("SpawnX", NbtTag::Int(spawn.x)),
        ("SpawnY", NbtTag::Int(spawn.y)),
        ("SpawnZ", NbtTag::Int(spawn.z)),
        ("DataVersion", NbtTag::Int(3953)),
    ]);
    let root = NbtRoot {
        name: String::new(),
        value: NbtCompound::from_entries(vec![("Data".to_string(), data)]),
    };
    let raw = encode_nbt(&root);
    let mut gz = GzEncoder::new(Vec::new(), Compression::default());
    gz.write_all(&raw).expect("gzip write");
    let compressed = gz.finish().expect("gzip finish");
    std::fs::write(world_dir.join("level.dat"), compressed).expect("write level.dat");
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
    mutated_section_y: i32,
) -> Vec<String> {
    let mut diffs = Vec::new();
    if before.name != after.name {
        diffs.push(format!("{label}.name mismatch"));
    }

    let mut b_top = NbtCompound::new();
    for (k, v) in before.value.entries() {
        if k != "sections" && k != "block_entities" {
            b_top.insert(k, v.clone());
        }
    }
    let mut a_top = NbtCompound::new();
    for (k, v) in after.value.entries() {
        if k != "sections" && k != "block_entities" {
            a_top.insert(k, v.clone());
        }
    }
    if let Some(d) = diff_compound_nbt(&b_top, &a_top, label) {
        diffs.push(d.to_string());
    }

    match (before.get("sections"), after.get("sections")) {
        (Some(NbtTag::List(b_secs)), Some(NbtTag::List(a_secs))) => {
            if b_secs.items.len() != a_secs.items.len() {
                diffs.push(format!("{label}/sections length mismatch"));
            } else {
                for (idx, (b_item, a_item)) in
                    b_secs.items.iter().zip(a_secs.items.iter()).enumerate()
                {
                    if let (NbtTag::Compound(bc), NbtTag::Compound(ac)) = (b_item, a_item) {
                        if read_section_y(bc) == Some(mutated_section_y) {
                            let mut b_clean = bc.clone();
                            let mut a_clean = ac.clone();
                            b_clean.entries_mut().retain(|(k, _)| k != "block_states");
                            a_clean.entries_mut().retain(|(k, _)| k != "block_states");
                            if let Some(d) = diff_compound_nbt(
                                &b_clean,
                                &a_clean,
                                &format!("{label}/sections[{idx}]"),
                            ) {
                                diffs.push(d.to_string());
                            }
                        } else if let Some(d) =
                            diff_nbt(b_item, a_item, &format!("{label}/sections[{idx}]"))
                        {
                            diffs.push(d.to_string());
                        }
                    }
                }
            }
        }
        _ => diffs.push(format!("{label}/sections missing")),
    }

    match (before.get("block_entities"), after.get("block_entities")) {
        (Some(NbtTag::List(b_bes)), Some(NbtTag::List(a_bes))) => {
            if b_bes.items.len() != a_bes.items.len() {
                diffs.push(format!("{label}/block_entities length mismatch"));
            } else {
                for (idx, (b_item, a_item)) in
                    b_bes.items.iter().zip(a_bes.items.iter()).enumerate()
                {
                    if let (NbtTag::Compound(bc), NbtTag::Compound(ac)) = (b_item, a_item) {
                        let mut b_clean = bc.clone();
                        let mut a_clean = ac.clone();
                        b_clean.entries_mut().retain(|(k, _)| k != "Items");
                        a_clean.entries_mut().retain(|(k, _)| k != "Items");
                        if let Some(d) = diff_compound_nbt(
                            &b_clean,
                            &a_clean,
                            &format!("{label}/block_entities[{idx}]"),
                        ) {
                            diffs.push(d.to_string());
                        }
                    }
                }
            }
        }
        _ => diffs.push(format!("{label}/block_entities missing")),
    }

    diffs
}

fn collect_all_files(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(dir: &Path, base: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .expect("read dir")
            .flatten()
            .collect();
        entries.sort_by_key(|e| e.path());
        for entry in entries {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, base, out);
            } else if path.is_file() {
                let rel = path.strip_prefix(base).expect("strip prefix").to_path_buf();
                let bytes = std::fs::read(&path).expect("read file");
                out.insert(rel, bytes);
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

fn find_tmp_files(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                found.extend(find_tmp_files(&path));
            } else if path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.contains(".tmp"))
            {
                found.push(path);
            }
        }
    }
    found
}

#[test]
fn three_dimension_portal_travel_and_atomic_cow_round_trip() {
    let temp = temp_dir("3dim-portal");
    let world_dir = temp.0.as_path();

    let overworld = DimensionId::overworld();
    let nether = DimensionId::the_nether();
    let end = DimensionId::the_end();
    let custom = DimensionId::new("custom_mod", "mining");

    write_level_dat(world_dir, BlockPos::new(16, 72, -16));

    // Overworld: r.0.0.mca -> mutated (0, 0) + untouched control (1, 0)
    let ow_chunk_0 = ChunkPos::new(0, 0);
    let ow_chunk_ctrl = ChunkPos::new(1, 0);
    let ow_chest_pos = BlockPos::new(4, 64, 4);
    let ow_root_0 = build_chunk_root(ChunkSpec {
        dim_label: "overworld",
        chunk: ow_chunk_0,
        section_y: 4,
        block_a: "minecraft:stone",
        block_b: "minecraft:oak_stairs",
        chest_pos: ow_chest_pos,
        initial_item_id: "minecraft:iron_ingot",
        initial_count: 12,
    });
    let ow_root_ctrl = build_chunk_root(ChunkSpec {
        dim_label: "overworld",
        chunk: ow_chunk_ctrl,
        section_y: 4,
        block_a: "minecraft:grass_block",
        block_b: "minecraft:chest",
        chest_pos: BlockPos::new(20, 64, 4),
        initial_item_id: "minecraft:coal",
        initial_count: 5,
    });
    let ow_mca = write_region(
        &world_dir.join("region"),
        "r.0.0.mca",
        &[(ow_chunk_0, ow_root_0.clone()), (ow_chunk_ctrl, ow_root_ctrl)],
    );

    // Nether: Overworld (800, 70, -160) -> (100, 70, -20) -> chunk (6, -2) in r.0.-1.mca
    let ne_chunk_dest = ChunkPos::new(6, -2);
    let ne_chunk_ctrl = ChunkPos::new(7, -2);
    let ne_chest_pos = BlockPos::new(100, 64, -20);
    let ne_root_dest = build_chunk_root(ChunkSpec {
        dim_label: "the_nether",
        chunk: ne_chunk_dest,
        section_y: 4,
        block_a: "minecraft:netherrack",
        block_b: "minecraft:quartz_ore",
        chest_pos: ne_chest_pos,
        initial_item_id: "minecraft:gold_nugget",
        initial_count: 24,
    });
    let ne_root_ctrl = build_chunk_root(ChunkSpec {
        dim_label: "the_nether",
        chunk: ne_chunk_ctrl,
        section_y: 4,
        block_a: "minecraft:basalt",
        block_b: "minecraft:blackstone",
        chest_pos: BlockPos::new(116, 64, -20),
        initial_item_id: "minecraft:blaze_rod",
        initial_count: 3,
    });
    let ne_mca = write_region(
        &world_dir.join("DIM-1").join("region"),
        "r.0.-1.mca",
        &[
            (ne_chunk_dest, ne_root_dest.clone()),
            (ne_chunk_ctrl, ne_root_ctrl),
        ],
    );

    // End: Any -> End -> (100, 49, 0) -> chunk (6, 0) in r.0.0.mca
    let end_chunk_dest = ChunkPos::new(6, 0);
    let end_chunk_ctrl = ChunkPos::new(7, 0);
    let end_chest_pos = BlockPos::new(101, 49, 2);
    let end_root_dest = build_chunk_root(ChunkSpec {
        dim_label: "the_end",
        chunk: end_chunk_dest,
        section_y: 3,
        block_a: "minecraft:end_stone",
        block_b: "minecraft:purpur_pillar",
        chest_pos: end_chest_pos,
        initial_item_id: "minecraft:ender_pearl",
        initial_count: 16,
    });
    let end_root_ctrl = build_chunk_root(ChunkSpec {
        dim_label: "the_end",
        chunk: end_chunk_ctrl,
        section_y: 3,
        block_a: "minecraft:obsidian",
        block_b: "minecraft:end_rod",
        chest_pos: BlockPos::new(115, 49, 2),
        initial_item_id: "minecraft:chorus_fruit",
        initial_count: 9,
    });
    let end_mca = write_region(
        &world_dir.join("DIM1").join("region"),
        "r.0.0.mca",
        &[(end_chunk_dest, end_root_dest), (end_chunk_ctrl, end_root_ctrl)],
    );

    // Custom modded dimension: End (100, 49, 0) -> custom_mod:mining -> (100, 49, 0) -> chunk (6, 0)
    let cu_chunk_dest = ChunkPos::new(6, 0);
    let cu_chunk_ctrl = ChunkPos::new(7, 0);
    let cu_chest_pos = BlockPos::new(102, 64, 3);
    let cu_root_dest = build_chunk_root(ChunkSpec {
        dim_label: "custom_mining",
        chunk: cu_chunk_dest,
        section_y: 4,
        block_a: "minecraft:deepslate",
        block_b: "custom_mod:crystal_pipe",
        chest_pos: cu_chest_pos,
        initial_item_id: "custom_mod:raw_mythril",
        initial_count: 10,
    });
    let cu_root_ctrl = build_chunk_root(ChunkSpec {
        dim_label: "custom_mining",
        chunk: cu_chunk_ctrl,
        section_y: 4,
        block_a: "minecraft:tuff",
        block_b: "custom_mod:crystal_pipe",
        chest_pos: BlockPos::new(118, 64, 3),
        initial_item_id: "minecraft:amethyst_shard",
        initial_count: 7,
    });
    let cu_mca = write_region(
        &world_dir
            .join("dimensions")
            .join("custom_mod")
            .join("mining")
            .join("region"),
        "r.0.0.mca",
        &[(cu_chunk_dest, cu_root_dest.clone()), (cu_chunk_ctrl, cu_root_ctrl)],
    );

    let ow_before_raw = raw_slot_payloads(&std::fs::read(&ow_mca).unwrap());
    let ne_before_raw = raw_slot_payloads(&std::fs::read(&ne_mca).unwrap());
    let end_before_raw = raw_slot_payloads(&std::fs::read(&end_mca).unwrap());
    let cu_before_raw = raw_slot_payloads(&std::fs::read(&cu_mca).unwrap());

    // Open world lazily via MultiDimWorld::open
    let mut world = MultiDimWorld::open(world_dir).expect("open 4-dim world");
    assert_eq!(world.spawn_pos(), BlockPos::new(16, 72, -16));
    let ids = world.dimension_ids();
    assert_eq!(
        ids,
        vec![overworld.clone(), end.clone(), nether.clone(), custom.clone()]
    );
    for id in &ids {
        let state = world.dimension(id).expect("dim state");
        assert!(state.chunks.is_empty(), "open must be lazy for {id}");
        assert!(state.block_entities.is_empty());
    }

    // Verify coordinate transforms directly too
    assert_eq!(
        MultiDimWorld::portal_coord_transform(&overworld, &nether, BlockPos::new(-1, 200, -9)),
        BlockPos::new(-1, 120, -2)
    );
    assert_eq!(
        MultiDimWorld::portal_coord_transform(&nether, &overworld, BlockPos::new(10, -80, -3)),
        BlockPos::new(80, -60, -24)
    );

    // 1. Travel Overworld (800, 70, -160) -> Nether
    let t_ne = world
        .travel_portal(&overworld, &nether, BlockPos::new(800, 70, -160), 1)
        .expect("travel overworld -> nether");
    assert_eq!(t_ne.dest_pos, BlockPos::new(100, 70, -20));
    assert_eq!(t_ne.dest_chunk, ne_chunk_dest);
    assert_eq!(t_ne.chunks_loaded, 2);
    assert_eq!(t_ne.block_entities_loaded, 2);
    // Re-requesting the same window skips already-loaded chunks
    assert_eq!(
        world
            .ensure_chunk_window(&nether, ne_chunk_dest, 1)
            .expect("repeat window"),
        (0, 0)
    );

    // 2. Travel Nether (100, 70, -20) -> End
    let t_end = world
        .travel_portal(&nether, &end, t_ne.dest_pos, 1)
        .expect("travel nether -> end");
    assert_eq!(t_end.dest_pos, BlockPos::new(100, 49, 0));
    assert_eq!(t_end.dest_chunk, end_chunk_dest);
    assert_eq!(t_end.chunks_loaded, 2);
    assert_eq!(t_end.block_entities_loaded, 2);

    // 3. Travel End -> custom_mod:mining
    let t_cu = world
        .travel_portal(&end, &custom, t_end.dest_pos, 1)
        .expect("travel end -> custom");
    assert_eq!(t_cu.dest_pos, BlockPos::new(100, 49, 0));
    assert_eq!(t_cu.dest_chunk, cu_chunk_dest);
    assert_eq!(t_cu.chunks_loaded, 2);
    assert_eq!(t_cu.block_entities_loaded, 2);

    // Load Overworld (0, 0) lazily with radius 0 so (1, 0) isn't even touched
    assert_eq!(
        world
            .ensure_chunk_window(&overworld, ow_chunk_0, 0)
            .expect("load ow (0, 0)"),
        (1, 1)
    );

    // Mutate blocks + chest BlockEntities across 3 dimensions: Overworld, Nether, custom_mod:mining
    let ow_mut_pos = BlockPos::new(5, 64, 5);
    world
        .record_block_mutation(
            &overworld,
            BlockMutation::plain(ow_mut_pos, "minecraft:diamond_block"),
        )
        .expect("ow block mut");
    let mut ow_chest = world
        .dimension(&overworld)
        .unwrap()
        .block_entities
        .get(ow_chest_pos)
        .expect("ow chest")
        .clone();
    ow_chest.items.push(BlockEntityItem {
        slot: 1,
        id: "minecraft:diamond".to_string(),
        count: 16,
        extra_tags: Vec::new(),
    });
    world
        .record_block_entity_update(&overworld, ow_chest)
        .expect("ow be update");

    let ne_mut_pos = BlockPos::new(101, 64, -20);
    world
        .record_block_mutation(
            &nether,
            BlockMutation::plain(ne_mut_pos, "minecraft:netherite_block"),
        )
        .expect("ne block mut");
    let mut ne_chest = world
        .dimension(&nether)
        .unwrap()
        .block_entities
        .get(ne_chest_pos)
        .expect("ne chest")
        .clone();
    ne_chest.items[0].count = 64;
    ne_chest.items.push(BlockEntityItem {
        slot: 2,
        id: "minecraft:ancient_debris".to_string(),
        count: 8,
        extra_tags: Vec::new(),
    });
    world
        .record_block_entity_update(&nether, ne_chest)
        .expect("ne be update");

    let cu_mut_pos = BlockPos::new(103, 64, 3);
    world
        .record_block_mutation(
            &custom,
            BlockMutation::with_properties(
                cu_mut_pos,
                "custom_mod:mythril_ore",
                vec![("lit".to_string(), "true".to_string())],
            ),
        )
        .expect("cu block mut");
    let mut cu_chest = world
        .dimension(&custom)
        .unwrap()
        .block_entities
        .get(cu_chest_pos)
        .expect("cu chest")
        .clone();
    cu_chest.items[0].id = "custom_mod:mythril_ingot".to_string();
    cu_chest.items[0].count = 32;
    world
        .record_block_entity_update(&custom, cu_chest)
        .expect("cu be update");

    // Atomic multi-dimension CoW flush
    let report = world.flush_all_atomic(Vec::new()).expect("flush_all_atomic");
    assert_eq!(report.dimensions_flushed, 3);
    assert_eq!(report.blocks_mutated, 3);
    assert_eq!(report.block_entities_updated, 3);

    // Queues cleared on Ok
    for id in &ids {
        let state = world.dimension(id).unwrap();
        assert!(state.pending_block_mutations.is_empty());
        assert!(state.dirty_block_entities.is_empty());
    }

    // Zero stray .tmp files anywhere
    assert!(find_tmp_files(world_dir).is_empty());

    // Untouched control chunks stay raw-byte identical across all 4 dimensions
    let ow_after_bytes = std::fs::read(&ow_mca).unwrap();
    let ne_after_bytes = std::fs::read(&ne_mca).unwrap();
    let end_after_bytes = std::fs::read(&end_mca).unwrap();
    let cu_after_bytes = std::fs::read(&cu_mca).unwrap();

    assert_eq!(
        raw_slot_payloads(&ow_after_bytes)[slot_of(ow_chunk_ctrl)],
        ow_before_raw[slot_of(ow_chunk_ctrl)]
    );
    assert_eq!(
        raw_slot_payloads(&ne_after_bytes)[slot_of(ne_chunk_ctrl)],
        ne_before_raw[slot_of(ne_chunk_ctrl)]
    );
    assert_eq!(
        raw_slot_payloads(&end_after_bytes)[slot_of(end_chunk_ctrl)],
        end_before_raw[slot_of(end_chunk_ctrl)]
    );
    assert_eq!(
        raw_slot_payloads(&cu_after_bytes)[slot_of(cu_chunk_ctrl)],
        cu_before_raw[slot_of(cu_chunk_ctrl)]
    );

    // Structural NBT diff on mutated chunks: unexpected_diffs == 0
    let ow_after_root = RegionFile::from_bytes(&ow_after_bytes)
        .unwrap()
        .chunk(slot_of(ow_chunk_0))
        .unwrap()
        .root
        .clone();
    let ne_after_root = RegionFile::from_bytes(&ne_after_bytes)
        .unwrap()
        .chunk(slot_of(ne_chunk_dest))
        .unwrap()
        .root
        .clone();
    let cu_after_root = RegionFile::from_bytes(&cu_after_bytes)
        .unwrap()
        .chunk(slot_of(cu_chunk_dest))
        .unwrap()
        .root
        .clone();

    let mut unexpected_diffs = Vec::new();
    unexpected_diffs.extend(diff_chunk_allowing("overworld(0,0)", &ow_root_0, &ow_after_root, 4));
    unexpected_diffs.extend(diff_chunk_allowing("nether(6,-2)", &ne_root_dest, &ne_after_root, 4));
    unexpected_diffs.extend(diff_chunk_allowing("custom(6,0)", &cu_root_dest, &cu_after_root, 4));
    assert!(
        unexpected_diffs.is_empty(),
        "unexpected NBT diffs: {unexpected_diffs:?}"
    );

    // Reopen from disk and verify ALL mutations persisted across all 3 dimensions
    let mut reopened = MultiDimWorld::open(world_dir).expect("reopen world");
    reopened
        .ensure_chunk_window(&overworld, ow_chunk_0, 0)
        .expect("reopen ow");
    reopened
        .ensure_chunk_window(&nether, ne_chunk_dest, 0)
        .expect("reopen ne");
    reopened
        .ensure_chunk_window(&custom, cu_chunk_dest, 0)
        .expect("reopen cu");

    let ow_re_col = reopened.dimension(&overworld).unwrap().chunks.get(&ow_chunk_0).unwrap();
    assert_eq!(
        ow_re_col.get_block_at(5, 64, 5),
        Some(&PaletteEntry::plain("minecraft:diamond_block"))
    );
    let ow_re_chest = reopened
        .dimension(&overworld)
        .unwrap()
        .block_entities
        .get(ow_chest_pos)
        .unwrap();
    assert_eq!(ow_re_chest.items.len(), 2);
    assert_eq!(ow_re_chest.items[1].id, "minecraft:diamond");
    assert_eq!(ow_re_chest.items[1].count, 16);

    let ne_re_col = reopened.dimension(&nether).unwrap().chunks.get(&ne_chunk_dest).unwrap();
    assert_eq!(
        ne_re_col.get_block_at(
            u8::try_from(ne_mut_pos.x.rem_euclid(16)).unwrap(),
            64,
            u8::try_from(ne_mut_pos.z.rem_euclid(16)).unwrap()
        ),
        Some(&PaletteEntry::plain("minecraft:netherite_block"))
    );
    let ne_re_chest = reopened
        .dimension(&nether)
        .unwrap()
        .block_entities
        .get(ne_chest_pos)
        .unwrap();
    assert_eq!(ne_re_chest.items.len(), 2);
    assert_eq!(ne_re_chest.items[0].count, 64);
    assert_eq!(ne_re_chest.items[1].id, "minecraft:ancient_debris");
    assert_eq!(ne_re_chest.items[1].count, 8);

    let cu_re_col = reopened.dimension(&custom).unwrap().chunks.get(&cu_chunk_dest).unwrap();
    assert_eq!(
        cu_re_col.get_block_at(
            u8::try_from(cu_mut_pos.x.rem_euclid(16)).unwrap(),
            64,
            u8::try_from(cu_mut_pos.z.rem_euclid(16)).unwrap()
        ),
        Some(&PaletteEntry {
            name: "custom_mod:mythril_ore".to_string(),
            properties: vec![("lit".to_string(), "true".to_string())],
        })
    );
    let cu_re_chest = reopened
        .dimension(&custom)
        .unwrap()
        .block_entities
        .get(cu_chest_pos)
        .unwrap();
    assert_eq!(cu_re_chest.items.len(), 1);
    assert_eq!(cu_re_chest.items[0].id, "custom_mod:mythril_ingot");
    assert_eq!(cu_re_chest.items[0].count, 32);
}

#[test]
fn fail_closed_unknown_dimension_and_read_only_open() {
    let temp = temp_dir("fail-closed");
    let world_dir = temp.0.as_path();

    let ow_chunk = ChunkPos::new(0, 0);
    let ow_root = build_chunk_root(ChunkSpec {
        dim_label: "overworld",
        chunk: ow_chunk,
        section_y: 4,
        block_a: "minecraft:stone",
        block_b: "minecraft:oak_stairs",
        chest_pos: BlockPos::new(2, 64, 2),
        initial_item_id: "minecraft:apple",
        initial_count: 4,
    });
    write_region(&world_dir.join("region"), "r.0.0.mca", &[(ow_chunk, ow_root)]);

    let before_files = collect_all_files(world_dir);

    assert!(matches!(
        MultiDimWorld::open(""),
        Err(MultiDimError::InvalidPath(_))
    ));

    let mut world = MultiDimWorld::open(world_dir).expect("open without level.dat");
    assert_eq!(world.spawn_pos(), BlockPos::new(0, 80, 0));
    assert_eq!(world.dimension_ids(), vec![DimensionId::overworld()]);

    let missing = DimensionId::new("unknown_mod", "void");
    let err = world
        .travel_portal(&DimensionId::overworld(), &missing, BlockPos::new(0, 64, 0), 1)
        .expect_err("unknown dimension must fail closed");
    assert!(matches!(err, MultiDimError::UnknownDimension(ref dim) if dim == &missing));

    assert!(matches!(
        world.ensure_chunk_window(&missing, ChunkPos::new(0, 0), 1),
        Err(MultiDimError::UnknownDimension(ref dim)) if dim == &missing
    ));
    assert!(matches!(
        world.record_block_mutation(&missing, BlockMutation::plain(BlockPos::new(0, 64, 0), "minecraft:stone")),
        Err(MultiDimError::UnknownDimension(ref dim)) if dim == &missing
    ));
    assert!(matches!(
        world.record_block_entity_update(
            &missing,
            BlockEntityRecord {
                id: "minecraft:chest".to_string(),
                pos: BlockPos::new(0, 64, 0),
                items: Vec::new(),
                energy: None,
                fluid: None,
                raw_compound: NbtCompound::new(),
            }
        ),
        Err(MultiDimError::UnknownDimension(ref dim)) if dim == &missing
    ));

    // Zero disk writes occurred during open and rejected operations
    assert_eq!(collect_all_files(world_dir), before_files);

    // Failed flush must preserve pending queues and write zero bytes
    world
        .record_block_mutation(
            &DimensionId::overworld(),
            BlockMutation::plain(BlockPos::new(3200, 64, 3200), "minecraft:stone"),
        )
        .expect("record mutation in missing region");
    let flush_err = world
        .flush_all_atomic(Vec::new())
        .expect_err("flush to missing region must fail");
    assert!(matches!(flush_err, MultiDimError::Save(_)));
    assert_eq!(
        world
            .dimension(&DimensionId::overworld())
            .unwrap()
            .pending_block_mutations
            .len(),
        1
    );
    assert_eq!(collect_all_files(world_dir), before_files);
}

#[test]
fn real_atm10_world_multi_dim_discovery_and_window_load() {
    let atm10_world = Path::new(concat!(env!("HOME"), "/.mmt/mc-hyper/worlds/pack-atm10-8.7-3c9667083d/world"));
    if !atm10_world.is_dir() {
        println!(
            "real_atm10_multidim: skipped=absent path={}",
            atm10_world.display()
        );
        return;
    }

    let mut world = MultiDimWorld::open(atm10_world).expect("open real ATM10 world");
    let dims = world.dimension_ids();
    assert!(!dims.is_empty(), "ATM10 world must have discovered dimensions");
    assert!(dims.contains(&DimensionId::overworld()));

    let spawn = world.spawn_pos();
    let (chunks_loaded, block_entities_loaded) = world
        .ensure_chunk_window(&DimensionId::overworld(), spawn.chunk(), 2)
        .expect("load ATM10 Overworld spawn radius 2");
    assert!(chunks_loaded > 0, "expected populated Overworld spawn chunks");

    let dim_names: BTreeSet<String> = dims.iter().map(ToString::to_string).collect();
    println!(
        "real_atm10_multidim: dims={}({:?}) spawn=({},{},{}) chunks={} block_entities={}",
        dims.len(),
        dim_names,
        spawn.x,
        spawn.y,
        spawn.z,
        chunks_loaded,
        block_entities_loaded
    );
}
