//! BlockEntity NBT hydration & surgical CoW flush proofs:
//! 1. Synthetic modded chest + generator + fluid tank CoW round-trip proof:
//!    2 chunks, mutates chest Items (64 -> 32 + 32 conserving total), Energy
//!    (10_000 -> 25_000), and Fluid (1_000 -> 4_000), and proves `UpgradeModules`,
//!    `OwnerUUID`, `LockMode`, all `block_states`, and the untouched chunk stay
//!    100% bit-identical (`unexpected_diffs == 0`).
//! 2. Legacy 1.12.2 `Level.TileEntities` extraction + CoW proof verifying
//!    `Count: Byte` + `tag` items, lowercase `energy`, and `FluidName`+`Amount`.
//! 3. Negative controls: fail-closed on missing region/chunk/block entity and
//!    panic-free on malformed entries.
//! 4. Real ATM10 8.7 `.mca` BlockEntity audit on the Linux build host (skips gracefully
//!    when absent on Windows).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::time::Instant;

use mchyper_core::{BlockPos, ChunkPos};
use mchyper_world::SECTION_VOLUME;
use mchyper_world::block_entities::{
    BlockEntityError, BlockEntityItem, BlockEntityRecord, BlockEntityStore,
    extract_block_entities_from_chunk, flush_block_entities_cow,
};
use mchyper_world::mca::{
    CHUNK_SLOTS, COMPRESSION_ZLIB, RegionChunk, RegionFile, SECTOR_BYTES,
};
use mchyper_world::nbt::{NbtCompound, NbtList, NbtRoot, NbtTag, diff_compound_nbt, diff_nbt};
use mchyper_world::palette::{bits_per_entry_for_palette, pack_section_indices};

const ATM10_REGION_DIR: &str =
    concat!(env!("HOME"), "/.mmt/mc-hyper/worlds/pack-atm10-8.7-3c9667083d/world/region");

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
        "mchyper-be-proof-{tag}-{}-{nanos}-{unique}",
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

fn build_chunk_0_root() -> NbtRoot {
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
                            "minecraft:custom_name",
                            NbtTag::String("\"Reactor Feed\"".to_string()),
                        )]),
                    ),
                ])],
            )),
        ),
        (
            "UpgradeModules",
            NbtTag::List(NbtList::new(
                10,
                vec![
                    compound(vec![
                        ("module", NbtTag::String("stack_upgrade".to_string())),
                        ("tier", NbtTag::Int(4)),
                        ("multiplier", NbtTag::Float(f32::from_bits(0x4080_0001))),
                    ]),
                    compound(vec![
                        ("module", NbtTag::String("void_upgrade".to_string())),
                        ("enabled", NbtTag::Byte(1)),
                    ]),
                ],
            )),
        ),
    ]);

    let generator = compound(vec![
        (
            "id",
            NbtTag::String("mekanismgenerators:bio_generator".to_string()),
        ),
        ("x", NbtTag::Int(4)),
        ("y", NbtTag::Int(64)),
        ("z", NbtTag::Int(5)),
        ("Energy", NbtTag::Int(10_000)),
        (
            "OwnerUUID",
            NbtTag::String("550e8400-e29b-41d4-a716-446655440000".to_string()),
        ),
        ("BurnRate", NbtTag::Double(12.375)),
    ]);

    let fluid_tank = compound(vec![
        ("id", NbtTag::String("create:fluid_tank".to_string())),
        ("x", NbtTag::Int(5)),
        ("y", NbtTag::Int(64)),
        ("z", NbtTag::Int(5)),
        (
            "Fluid",
            compound(vec![
                ("id", NbtTag::String("minecraft:lava".to_string())),
                ("amount", NbtTag::Int(1_000)),
                ("ViscosityTag", NbtTag::Int(3000)),
            ]),
        ),
        ("LockMode", NbtTag::String("locked".to_string())),
        ("TankHeight", NbtTag::Int(3)),
    ]);

    let mut root = NbtCompound::new();
    root.insert("DataVersion", NbtTag::Int(3953));
    root.insert("xPos", NbtTag::Int(0));
    root.insert("yPos", NbtTag::Int(-4));
    root.insert("zPos", NbtTag::Int(0));
    root.insert("Status", NbtTag::String("minecraft:full".to_string()));
    root.insert("InhabitedTime", NbtTag::Long(99_001));
    root.insert(
        "sections",
        NbtTag::List(NbtList::new(
            10,
            vec![modern_section(4, "ironchest:diamond_chest", "create:fluid_tank")],
        )),
    );
    root.insert(
        "block_entities",
        NbtTag::List(NbtList::new(10, vec![chest, generator, fluid_tank])),
    );
    root.insert(
        "Heightmaps",
        compound(vec![(
            "WORLD_SURFACE",
            NbtTag::LongArray(vec![1122334455, -667788990]),
        )]),
    );
    root.insert(
        "NeoForgeData",
        compound(vec![(
            "neoforge:attachments",
            compound(vec![("custom_val", NbtTag::Long(0x0123_4567_89AB_CDEF))]),
        )]),
    );

    NbtRoot {
        name: String::new(),
        value: root,
    }
}

fn build_untouched_chunk_1_root() -> NbtRoot {
    let pipe = compound(vec![
        ("id", NbtTag::String("pipez:item_pipe".to_string())),
        ("x", NbtTag::Int(20)),
        ("y", NbtTag::Int(70)),
        ("z", NbtTag::Int(8)),
        ("Extracting", NbtTag::ByteArray(vec![1, 0, 1, 0, 0, 0])),
        ("OwnerUUID", NbtTag::String("untouched-owner".to_string())),
    ]);

    let mut root = NbtCompound::new();
    root.insert("DataVersion", NbtTag::Int(3953));
    root.insert("xPos", NbtTag::Int(1));
    root.insert("yPos", NbtTag::Int(-4));
    root.insert("zPos", NbtTag::Int(0));
    root.insert("Status", NbtTag::String("minecraft:full".to_string()));
    root.insert(
        "sections",
        NbtTag::List(NbtList::new(
            10,
            vec![modern_section(4, "minecraft:stone", "pipez:item_pipe")],
        )),
    );
    root.insert(
        "block_entities",
        NbtTag::List(NbtList::new(10, vec![pipe])),
    );
    NbtRoot {
        name: String::new(),
        value: root,
    }
}

fn strip_mutable_be_fields(be: &NbtCompound) -> NbtCompound {
    let mut out = NbtCompound::new();
    for (k, v) in be.entries() {
        if !matches!(
            k.as_str(),
            "Items" | "Energy" | "energy" | "Fluid" | "FluidName" | "Amount"
        ) {
            out.insert(k, v.clone());
        }
    }
    out
}

fn diff_chunk_preserving_only_mutated_be_fields(
    before: &NbtRoot,
    after: &NbtRoot,
) -> Vec<String> {
    let mut diffs = Vec::new();
    if before.name != after.name {
        diffs.push(format!("root.name: {:?} vs {:?}", before.name, after.name));
    }
    let mut b_rest = NbtCompound::new();
    for (k, v) in before.value.entries() {
        if k != "block_entities" {
            b_rest.insert(k, v.clone());
        }
    }
    let mut a_rest = NbtCompound::new();
    for (k, v) in after.value.entries() {
        if k != "block_entities" {
            a_rest.insert(k, v.clone());
        }
    }
    if let Some(d) = diff_compound_nbt(&b_rest, &a_rest, "chunk[0]") {
        diffs.push(d.to_string());
    }

    match (before.get("block_entities"), after.get("block_entities")) {
        (Some(NbtTag::List(b_list)), Some(NbtTag::List(a_list))) => {
            if b_list.items.len() != a_list.items.len() {
                diffs.push("chunk[0]/block_entities length changed".to_string());
                return diffs;
            }
            for (idx, (b_item, a_item)) in b_list.items.iter().zip(a_list.items.iter()).enumerate()
            {
                let (NbtTag::Compound(b_be), NbtTag::Compound(a_be)) = (b_item, a_item) else {
                    if let Some(d) =
                        diff_nbt(b_item, a_item, &format!("chunk[0]/block_entities[{idx}]"))
                    {
                        diffs.push(d.to_string());
                    }
                    continue;
                };
                if let Some(d) = diff_compound_nbt(
                    &strip_mutable_be_fields(b_be),
                    &strip_mutable_be_fields(a_be),
                    &format!("chunk[0]/block_entities[{idx}]"),
                ) {
                    diffs.push(d.to_string());
                }
            }
        }
        _ => diffs.push("chunk[0]/block_entities missing or non-list".to_string()),
    }
    diffs
}

#[test]
fn synthetic_modded_chest_generator_fluid_cow_roundtrip_zero_tag_loss() {
    let tmp = temp_dir("cow");
    let region_dir = tmp.0.join("region");
    std::fs::create_dir_all(&region_dir).expect("create region dir");

    let mut region = RegionFile::new();
    region.chunks[0] = Some(RegionChunk {
        index: 0,
        timestamp: 1_700_000_010,
        compression: COMPRESSION_ZLIB,
        root: build_chunk_0_root(),
    });
    region.timestamps[0] = 1_700_000_010;
    region.chunks[1] = Some(RegionChunk {
        index: 1,
        timestamp: 1_700_000_020,
        compression: COMPRESSION_ZLIB,
        root: build_untouched_chunk_1_root(),
    });
    region.timestamps[1] = 1_700_000_020;

    let mca_path = region_dir.join("r.0.0.mca");
    let initial_bytes = region.to_bytes().expect("encode initial .mca");
    std::fs::write(&mca_path, &initial_bytes).expect("write initial .mca");
    let before_raw = raw_slot_payloads(&initial_bytes);
    let before_region = RegionFile::from_bytes(&initial_bytes).expect("parse initial .mca");

    let store =
        BlockEntityStore::load_from_region_dir(&region_dir, usize::MAX).expect("hydrate store");
    assert_eq!(store.chunks_scanned(), 2);
    assert_eq!(store.len(), 4);
    assert_eq!(store.unique_types(), 4);
    assert_eq!(store.by_chunk(ChunkPos::new(0, 0)).len(), 3);
    assert_eq!(store.by_chunk(ChunkPos::new(1, 0)).len(), 1);
    assert_eq!(store.total_items(), 64);
    assert_eq!(store.total_energy(), 10_000);

    let chest_pos = BlockPos::new(3, 64, 5);
    let gen_pos = BlockPos::new(4, 64, 5);
    let tank_pos = BlockPos::new(5, 64, 5);

    let mut chest = store.get(chest_pos).expect("chest").clone();
    assert_eq!(chest.items.len(), 1);
    let mut moved_stack = chest.items[0].clone();
    chest.items[0].count = 32;
    moved_stack.slot = 1;
    moved_stack.count = 32;
    chest.items.push(moved_stack);

    let mut generator = store.get(gen_pos).expect("generator").clone();
    assert_eq!(generator.energy, Some(10_000));
    generator.energy = Some(25_000);

    let mut tank = store.get(tank_pos).expect("tank").clone();
    assert_eq!(tank.fluid, Some(("minecraft:lava".to_string(), 1_000)));
    tank.fluid = Some(("minecraft:lava".to_string(), 4_000));

    let updates = vec![chest, generator, tank];
    let receipt = flush_block_entities_cow(&region_dir, &updates).expect("flush CoW");
    assert_eq!(receipt.region_files_written, 1);
    assert_eq!(receipt.chunks_modified, 1);
    assert_eq!(receipt.chunks_preserved_untouched, 1);
    assert_eq!(receipt.block_entities_updated, 3);

    let after_bytes = std::fs::read(&mca_path).expect("read flushed .mca");
    let after_raw = raw_slot_payloads(&after_bytes);
    let after_region = RegionFile::from_bytes(&after_bytes).expect("reparse flushed .mca");

    // Re-hydrate from disk and check mutated state + conservation.
    let rehydrated =
        BlockEntityStore::load_from_region_dir(&region_dir, usize::MAX).expect("rehydrate store");
    assert_eq!(rehydrated.total_items(), 64, "chest split must conserve items");
    assert_eq!(rehydrated.total_energy(), 25_000);

    let after_chest = rehydrated.get(chest_pos).expect("rehydrated chest");
    assert_eq!(after_chest.items.len(), 2);
    assert_eq!(after_chest.items[0].slot, 0);
    assert_eq!(after_chest.items[0].count, 32);
    assert_eq!(after_chest.items[1].slot, 1);
    assert_eq!(after_chest.items[1].count, 32);
    assert!(
        after_chest.items[1]
            .extra_tags
            .iter()
            .any(|(k, _)| k == "components")
    );
    assert!(after_chest.raw_compound.get("UpgradeModules").is_some());

    let after_gen = rehydrated.get(gen_pos).expect("rehydrated generator");
    assert_eq!(after_gen.energy, Some(25_000));
    assert_eq!(
        after_gen.raw_compound.get("OwnerUUID"),
        Some(&NbtTag::String(
            "550e8400-e29b-41d4-a716-446655440000".to_string()
        ))
    );

    let after_tank = rehydrated.get(tank_pos).expect("rehydrated tank");
    assert_eq!(after_tank.fluid, Some(("minecraft:lava".to_string(), 4_000)));
    assert_eq!(
        after_tank.raw_compound.get("LockMode"),
        Some(&NbtTag::String("locked".to_string()))
    );
    // Ensure sibling tag inside Fluid compound (`ViscosityTag`) survived!
    let Some(NbtTag::Compound(fluid_comp)) = after_tank.raw_compound.get("Fluid") else {
        panic!("Fluid compound missing after flush");
    };
    assert_eq!(fluid_comp.get("ViscosityTag"), Some(&NbtTag::Int(3000)));

    // Assert zero unexpected diffs across all custom tags, block states, and untouched chunk.
    let mut unexpected_diffs = diff_chunk_preserving_only_mutated_be_fields(
        &before_region.chunk(0).expect("before chunk 0").root,
        &after_region.chunk(0).expect("after chunk 0").root,
    );
    if before_raw[1] != after_raw[1] {
        unexpected_diffs.push("untouched chunk 1 raw compressed bytes differed".to_string());
    }
    if let Some(d) = diff_compound_nbt(
        &before_region.chunk(1).expect("before chunk 1").root.value,
        &after_region.chunk(1).expect("after chunk 1").root.value,
        "chunk[1]",
    ) {
        unexpected_diffs.push(d.to_string());
    }
    assert!(
        unexpected_diffs.is_empty(),
        "unexpected_diffs ({}) = {:?}",
        unexpected_diffs.len(),
        unexpected_diffs.first()
    );

    println!(
        "synthetic_be_cow: chunks_modified={} untouched={} be_updated={} total_items={} total_energy={} unexpected_diffs=0",
        receipt.chunks_modified,
        receipt.chunks_preserved_untouched,
        receipt.block_entities_updated,
        rehydrated.total_items(),
        rehydrated.total_energy()
    );
}

#[test]
fn legacy_1_12_2_tile_entities_extraction_and_cow_roundtrip() {
    let tmp = temp_dir("legacy");
    let region_dir = tmp.0.join("region");
    std::fs::create_dir_all(&region_dir).expect("create region dir");

    let legacy_chest = compound(vec![
        ("id", NbtTag::String("minecraft:chest".to_string())),
        ("x", NbtTag::Int(7)),
        ("y", NbtTag::Int(63)),
        ("z", NbtTag::Int(9)),
        (
            "Items",
            NbtTag::List(NbtList::new(
                10,
                vec![
                    compound(vec![
                        ("Slot", NbtTag::Byte(2)),
                        ("id", NbtTag::String("minecraft:diamond_sword".to_string())),
                        ("Count", NbtTag::Byte(1)),
                        ("Damage", NbtTag::Short(12)),
                        (
                            "tag",
                            compound(vec![(
                                "display",
                                compound(vec![(
                                    "Name",
                                    NbtTag::String("Legacy Blade".to_string()),
                                )]),
                            )]),
                        ),
                    ]),
                    compound(vec![
                        ("Slot", NbtTag::Byte(5)),
                        ("id", NbtTag::String("minecraft:coal".to_string())),
                        ("Count", NbtTag::Byte(48)),
                    ]),
                ],
            )),
        ),
        ("CustomName", NbtTag::String("Old Vault".to_string())),
    ]);

    let legacy_machine = compound(vec![
        ("id", NbtTag::String("thermalexpansion:machine".to_string())),
        ("x", NbtTag::Int(8)),
        ("y", NbtTag::Int(63)),
        ("z", NbtTag::Int(9)),
        ("energy", NbtTag::Int(5_000)),
        ("FluidName", NbtTag::String("minecraft:water".to_string())),
        ("Amount", NbtTag::Int(2_500)),
        ("SideCache", NbtTag::ByteArray(vec![1, 2, 3, 4, 5, 6])),
    ]);

    let mut level = NbtCompound::new();
    level.insert("xPos", NbtTag::Int(0));
    level.insert("zPos", NbtTag::Int(0));
    level.insert(
        "Sections",
        NbtTag::List(NbtList::new(
            10,
            vec![compound(vec![
                ("Y", NbtTag::Byte(3)),
                ("Blocks", NbtTag::ByteArray(vec![1; SECTION_VOLUME])),
            ])],
        )),
    );
    level.insert(
        "TileEntities",
        NbtTag::List(NbtList::new(10, vec![legacy_chest, legacy_machine])),
    );

    let mut root_comp = NbtCompound::new();
    root_comp.insert("DataVersion", NbtTag::Int(1343));
    root_comp.insert("Level", NbtTag::Compound(level));
    let root = NbtRoot {
        name: String::new(),
        value: root_comp,
    };

    // 1. Direct chunk extraction proof.
    let extracted = extract_block_entities_from_chunk(&root);
    assert_eq!(extracted.len(), 2);
    assert_eq!(extracted[0].id, "minecraft:chest");
    assert_eq!(extracted[0].items.len(), 2);
    assert_eq!(extracted[0].items[0].slot, 2);
    assert_eq!(extracted[0].items[0].count, 1);
    assert!(
        extracted[0].items[0]
            .extra_tags
            .iter()
            .any(|(k, v)| k == "Damage" && *v == NbtTag::Short(12))
    );
    assert!(
        extracted[0].items[0]
            .extra_tags
            .iter()
            .any(|(k, _)| k == "tag")
    );
    assert_eq!(extracted[0].items[1].count, 48);

    assert_eq!(extracted[1].energy, Some(5_000));
    assert_eq!(
        extracted[1].fluid,
        Some(("minecraft:water".to_string(), 2_500))
    );

    // 2. Round-trip CoW flush on legacy `Level.TileEntities` preserving `Count: Byte` + `tag`.
    let mut region = RegionFile::new();
    region.chunks[0] = Some(RegionChunk {
        index: 0,
        timestamp: 1_500_000_000,
        compression: COMPRESSION_ZLIB,
        root: root.clone(),
    });
    let mca_path = region_dir.join("r.0.0.mca");
    std::fs::write(&mca_path, region.to_bytes().expect("encode legacy .mca"))
        .expect("write legacy .mca");

    let store =
        BlockEntityStore::load_from_region_dir(&region_dir, usize::MAX).expect("load legacy");
    assert_eq!(store.total_items(), 49);
    assert_eq!(store.total_energy(), 5_000);

    let mut chest = store
        .get(BlockPos::new(7, 63, 9))
        .expect("legacy chest")
        .clone();
    chest.items[1].count = 24;
    let mut moved_coal = BlockEntityItem {
        slot: 6,
        id: "minecraft:coal".to_string(),
        count: 24,
        extra_tags: Vec::new(),
    };
    moved_coal.slot = 6;
    chest.items.push(moved_coal);

    let mut machine = store
        .get(BlockPos::new(8, 63, 9))
        .expect("legacy machine")
        .clone();
    machine.energy = Some(12_000);
    machine.fluid = Some(("minecraft:water".to_string(), 6_000));

    let receipt =
        flush_block_entities_cow(&region_dir, &[chest, machine]).expect("legacy CoW flush");
    assert_eq!(receipt.block_entities_updated, 2);

    let reparsed = RegionFile::from_bytes(&std::fs::read(&mca_path).expect("read legacy"))
        .expect("reparse legacy");
    let level_after = match reparsed.chunk(0).expect("chunk 0").root.get("Level") {
        Some(NbtTag::Compound(c)) => c,
        _ => panic!("missing Level"),
    };
    let NbtTag::List(tile_entities) = level_after.get("TileEntities").expect("TileEntities")
    else {
        panic!("expected TileEntities list");
    };
    let NbtTag::Compound(chest_after) = &tile_entities.items[0] else {
        panic!("expected chest compound");
    };
    assert_eq!(
        chest_after.get("CustomName"),
        Some(&NbtTag::String("Old Vault".to_string()))
    );
    let NbtTag::List(items_after) = chest_after.get("Items").expect("Items") else {
        panic!("expected Items list");
    };
    let NbtTag::Compound(sword_after) = &items_after.items[0] else {
        panic!("expected sword");
    };
    assert_eq!(sword_after.get("Count"), Some(&NbtTag::Byte(1)));
    assert!(sword_after.get("tag").is_some());

    let NbtTag::Compound(machine_after) = &tile_entities.items[1] else {
        panic!("expected machine compound");
    };
    assert_eq!(machine_after.get("energy"), Some(&NbtTag::Int(12_000)));
    assert_eq!(machine_after.get("Amount"), Some(&NbtTag::Int(6_000)));
    assert_eq!(
        machine_after.get("SideCache"),
        Some(&NbtTag::ByteArray(vec![1, 2, 3, 4, 5, 6]))
    );
}

#[test]
fn negative_controls_fail_closed_and_ignore_malformed_entries() {
    let tmp = temp_dir("neg");
    let region_dir = tmp.0.join("region");
    std::fs::create_dir_all(&region_dir).expect("create region dir");

    let missing_record = BlockEntityRecord {
        id: "minecraft:chest".to_string(),
        pos: BlockPos::new(1, 64, 1),
        items: Vec::new(),
        energy: Some(100),
        fluid: None,
        raw_compound: NbtCompound::new(),
    };

    // 1. Missing region `.mca`.
    let err = flush_block_entities_cow(&region_dir, std::slice::from_ref(&missing_record))
        .expect_err("must fail on missing region");
    assert!(matches!(err, BlockEntityError::RegionNotFound(_)));

    // 2. Populated chunk 0 without the target block entity -> fails closed, bytes unchanged.
    let mut region = RegionFile::new();
    region.chunks[0] = Some(RegionChunk {
        index: 0,
        timestamp: 42,
        compression: COMPRESSION_ZLIB,
        root: build_chunk_0_root(),
    });
    let mca_path = region_dir.join("r.0.0.mca");
    let baseline_bytes = region.to_bytes().expect("encode");
    std::fs::write(&mca_path, &baseline_bytes).expect("write");

    let err = flush_block_entities_cow(&region_dir, std::slice::from_ref(&missing_record))
        .expect_err("must fail when block entity pos is absent");
    assert_eq!(
        err,
        BlockEntityError::BlockEntityNotFound {
            pos: BlockPos::new(1, 64, 1)
        }
    );
    assert_eq!(std::fs::read(&mca_path).expect("read"), baseline_bytes);

    // 3. Empty chunk slot -> fails closed.
    let empty_chunk_record = BlockEntityRecord {
        id: "minecraft:chest".to_string(),
        pos: BlockPos::new(35, 64, 5),
        items: Vec::new(),
        energy: None,
        fluid: None,
        raw_compound: NbtCompound::new(),
    };
    let err = flush_block_entities_cow(&region_dir, &[empty_chunk_record])
        .expect_err("must fail on empty chunk slot");
    assert_eq!(
        err,
        BlockEntityError::ChunkNotFound {
            chunk: ChunkPos::new(2, 0)
        }
    );
    assert_eq!(std::fs::read(&mca_path).expect("read"), baseline_bytes);

    // A complete newly serialized entity can supply its own raw tags.
    let mut raw = NbtCompound::new();
    raw.insert("id", NbtTag::String("fixture:machine".to_owned()));
    raw.insert("x", NbtTag::Int(1));
    raw.insert("y", NbtTag::Int(64));
    raw.insert("z", NbtTag::Int(1));
    raw.insert("CustomProgress", NbtTag::Int(8));
    let new = BlockEntityRecord::from_compound(&raw).unwrap();
    for _ in 0..2 {
        flush_block_entities_cow(&region_dir, std::slice::from_ref(&new)).unwrap();
    }
    let loaded = BlockEntityStore::load_from_region_dir(&region_dir, usize::MAX).unwrap();
    assert_eq!(loaded.get(new.pos), Some(&new));

    // Malformed entries inside `block_entities` do not panic.
    let mut bad_root = NbtCompound::new();
    bad_root.insert(
        "block_entities",
        NbtTag::List(NbtList::new(
            10,
            vec![
                compound(vec![("x", NbtTag::Int(1))]), // missing id/y/z
                NbtTag::String("not-a-compound".to_string()),
            ],
        )),
    );
    let extracted = extract_block_entities_from_chunk(&NbtRoot {
        name: String::new(),
        value: bad_root,
    });
    assert!(extracted.is_empty());
}

#[test]
fn real_atm10_8_7_mca_block_entities_audit() {
    let region_dir = Path::new(ATM10_REGION_DIR);
    if !region_dir.is_dir() {
        println!(
            "real_atm10_block_entities skipped=absent path={ATM10_REGION_DIR}"
        );
        return;
    }

    let started = Instant::now();
    let store =
        BlockEntityStore::load_from_region_dir(region_dir, 512).expect("audit ATM10 block entities");
    let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

    assert!(store.chunks_scanned() > 0, "expected populated chunks in ATM10");
    println!(
        "atm10_block_entities: chunks={} block_entities={} unique_types={} total_items={} elapsed_ms={}",
        store.chunks_scanned(),
        store.len(),
        store.unique_types(),
        store.total_items(),
        elapsed_ms
    );
}
