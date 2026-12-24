//! Surgical Copy-On-Write `.mca` block-mutation save proofs:
//! 1. Synthetic modded chunk CoW proof: 4 chunks with `pipez:item_pipe`
//!    `block_entities`, `NeoForgeData`, 6 block mutations across 2 chunks
//!    (including 4-bit -> 5-bit palette growth & single-valued -> indirect),
//!    proving untouched chunks stay raw-byte identical and modified chunks
//!    have `unexpected_diffs == 0` on every non-`block_states` tag.
//! 2. Negative controls: fail-closed on missing region/chunk/section without
//!    corrupting existing `.mca` bytes.
//! 3. Real ATM10 8.7 `.mca` surgical CoW proof on the Linux build host (copies ONE `.mca`
//!    into a temp dir, mutates 5 blocks across 3 real chunks, asserts
//!    `unexpected_diffs == 0`; skips gracefully if absent).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

use mchyper_core::{BlockPos, ChunkPos};
use mchyper_world::SECTION_VOLUME;
use mchyper_world::chunk::{ChunkColumn, PaletteEntry};
use mchyper_world::chunk_save::{
    BlockMutation, ChunkSaveError, apply_block_mutations_to_chunk_nbt, flush_mutations_cow,
};
use mchyper_world::mca::{
    CHUNK_SLOTS, COMPRESSION_GZIP, COMPRESSION_NONE, COMPRESSION_ZLIB, RegionChunk, RegionFile,
    SECTOR_BYTES,
};
use mchyper_world::nbt::{NbtCompound, NbtList, NbtRoot, NbtTag, diff_compound_nbt, diff_nbt};
use mchyper_world::palette::pack_section_indices;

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
        "mchyper-cow-save-{tag}-{}-{nanos}-{unique}",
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

fn rich_modded_block_entities(chunk_x: i32, chunk_z: i32) -> NbtTag {
    let bx = chunk_x * 16 + 4;
    let bz = chunk_z * 16 + 9;
    let pipe = compound(vec![
        ("id", NbtTag::String("pipez:item_pipe".to_string())),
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
                    ("Side", NbtTag::String("north".to_string())),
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
        let bits = mchyper_world::palette::bits_per_entry_for_palette(len);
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
        let mut neg_indices = [0u16; SECTION_VOLUME];
        for (pos, slot) in neg_indices.iter_mut().enumerate() {
            *slot = u16::from(pos % 2 == 0);
        }
        vec![
            section_with_palette(
                -1,
                vec![
                    palette_entry_tag("minecraft:deepslate", &[]),
                    palette_entry_tag("minecraft:bedrock", &[]),
                ],
                Some(neg_indices),
            ),
            section_with_palette(
                0,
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
    root.insert("Status", NbtTag::String("minecraft:full".to_string()));
    root.insert("InhabitedTime", NbtTag::Long(42_000));
    root.insert("sections", NbtTag::List(NbtList::new(10, sections)));
    root.insert("block_entities", rich_modded_block_entities(chunk_x, chunk_z));
    root.insert(
        "entities",
        NbtTag::List(NbtList::new(
            10,
            vec![compound(vec![(
                "id",
                NbtTag::String("ars_nouveau:starbuncle".to_string()),
            )])],
        )),
    );
    root.insert(
        "Heightmaps",
        compound(vec![(
            "WORLD_SURFACE",
            NbtTag::LongArray(vec![123456789, -987654321]),
        )]),
    );
    root.insert("NeoForgeData", rich_neoforge_data(chunk_x, chunk_z));

    NbtRoot {
        name: String::new(),
        value: root,
    }
}

/// Extracts `(compression, raw_compressed_payload)` for every slot directly from
/// raw `.mca` bytes so we can assert zero-recompression byte identity on untouched chunks.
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

/// Compares two `NbtCompound`s except for mutated sections' `block_states`.
/// Returns a list of unexpected diff descriptions.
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
                    if let Some(d) = diff_nbt(b_item, a_item, &format!("{chunk_label}/sections[{idx}]")) {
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

#[test]
fn synthetic_modded_chunk_cow_flush_preserves_all_unmodified_nbt_and_grows_palette() {
    let tmp = temp_dir("synth");
    let region_dir = tmp.0.join("region");
    std::fs::create_dir_all(&region_dir).expect("create region dir");

    let mut region = RegionFile::new();
    let specs = [
        (0usize, 0i32, 0i32, COMPRESSION_ZLIB, true),
        (1usize, 1i32, 0i32, COMPRESSION_ZLIB, false),
        (2usize, 2i32, 0i32, COMPRESSION_GZIP, true),
        (3usize, 3i32, 0i32, COMPRESSION_NONE, false),
    ];
    for &(slot, cx, cz, compression, sixteen) in &specs {
        let ts = 1_700_000_100 + slot as u32;
        region.chunks[slot] = Some(RegionChunk {
            index: slot,
            timestamp: ts,
            compression,
            root: synthetic_chunk_root(cx, cz, sixteen),
        });
        region.timestamps[slot] = ts;
    }

    let region_path = region_dir.join("r.0.0.mca");
    let initial_bytes = region.to_bytes().expect("encode initial region");
    std::fs::write(&region_path, &initial_bytes).expect("write initial .mca");

    let before_raw = raw_slot_payloads(&initial_bytes);
    let before_region = RegionFile::from_bytes(&initial_bytes).expect("parse baseline region");
    let before_col_0 = ChunkColumn::from_nbt(&before_region.chunk(0).expect("slot 0").root)
        .expect("decode col 0");
    let before_col_1 = ChunkColumn::from_nbt(&before_region.chunk(1).expect("slot 1").root)
        .expect("decode col 1");

    // 6 mutations across chunks (0,0) and (1,0), leaving (2,0) and (3,0) untouched:
    // - (1, 2, 3) introduces 17th entry in chunk (0,0) Y=0 -> forces 4-bit -> 5-bit palette growth!
    // - (4, 5, 6) reuses existing `minecraft:dirt` in chunk (0,0) Y=0
    // - (7, 8, 9) introduces 18th entry `ae2:controller` with properties in chunk (0,0) Y=0
    // - (16, 0, 0) grows chunk (1,0) Y=0 from single-valued (no `data`) to 2 entries
    // - (21, 10, 12) adds `minecraft:chest` with unsorted input properties to chunk (1,0) Y=0
    // - (18, -10, 3) adds `minecraft:diamond_ore` to chunk (1,0) Y=-1
    let mutations = vec![
        BlockMutation::with_properties(
            BlockPos::new(1, 2, 3),
            "mekanism:basic_universal_cable",
            vec![
                ("redstone".to_string(), "disabled".to_string()),
                ("north".to_string(), "normal".to_string()),
            ],
        ),
        BlockMutation::plain(BlockPos::new(4, 5, 6), "minecraft:dirt"),
        BlockMutation::with_properties(
            BlockPos::new(7, 8, 9),
            "ae2:controller",
            vec![("state".to_string(), "online".to_string())],
        ),
        BlockMutation::with_properties(
            BlockPos::new(16, 0, 0),
            "pipez:item_pipe",
            vec![("has_data".to_string(), "true".to_string())],
        ),
        BlockMutation::with_properties(
            BlockPos::new(21, 10, 12),
            "minecraft:chest",
            vec![
                ("waterlogged".to_string(), "false".to_string()),
                ("facing".to_string(), "west".to_string()),
            ],
        ),
        BlockMutation::plain(BlockPos::new(18, -10, 3), "minecraft:diamond_ore"),
    ];

    let receipt = flush_mutations_cow(&region_dir, &mutations).expect("cow flush");
    assert_eq!(receipt.region_files_written, 1);
    assert_eq!(receipt.chunks_modified, 2);
    assert_eq!(receipt.chunks_preserved_untouched, 2);
    assert_eq!(receipt.blocks_mutated, 6);

    // Ensure no leftover .tmp files exist.
    let leftover_tmp: Vec<_> = std::fs::read_dir(&region_dir)
        .expect("read region dir")
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
        .collect();
    assert!(leftover_tmp.is_empty(), "leftover tmp files: {leftover_tmp:?}");

    let after_bytes = std::fs::read(&region_path).expect("read flushed .mca");
    let after_raw = raw_slot_payloads(&after_bytes);
    // Untouched chunks (slots 2 and 3) MUST have bit-identical raw compressed bytes!
    for untouched_slot in [2usize, 3usize] {
        assert_eq!(
            after_raw[untouched_slot], before_raw[untouched_slot],
            "untouched slot {untouched_slot} compressed bytes changed"
        );
    }

    let after_region = RegionFile::from_bytes(&after_bytes).expect("reparse flushed region");
    for untouched_slot in [2usize, 3usize] {
        let b = before_region.chunk(untouched_slot).expect("before untouched");
        let a = after_region.chunk(untouched_slot).expect("after untouched");
        assert_eq!(a.compression, b.compression);
        assert_eq!(a.timestamp, b.timestamp);
        assert_eq!(
            diff_compound_nbt(&b.root.value, &a.root.value, &format!("chunk[{untouched_slot}]")),
            None
        );
    }

    // Check palette growth 4-bit (256 longs) -> 5-bit (342 longs) in chunk (0,0) Y=0.
    let after_chunk_0 = after_region.chunk(0).expect("slot 0");
    let after_col_0 = ChunkColumn::from_nbt(&after_chunk_0.root).expect("decode after col 0");
    let sec0 = after_col_0
        .sections
        .iter()
        .find(|s| s.section_y == 0)
        .expect("sec 0");
    assert_eq!(sec0.palette.len(), 18);
    if let Some(NbtTag::List(secs)) = after_chunk_0.root.get("sections")
        && let Some(NbtTag::Compound(s0)) = secs.items.first()
        && let Some(NbtTag::Compound(bs)) = s0.get("block_states")
        && let Some(NbtTag::LongArray(data)) = bs.get("data")
    {
        assert_eq!(data.len(), 342, "5-bit packing requires 342 longs");
    } else {
        panic!("missing expected block_states.data in chunk 0 section 0");
    }

    let after_chunk_1 = after_region.chunk(1).expect("slot 1");
    let after_col_1 = ChunkColumn::from_nbt(&after_chunk_1.root).expect("decode after col 1");

    // Verify all 6 mutated blocks decode back accurately.
    assert_eq!(
        after_col_0.get_block_at(1, 2, 3),
        Some(&expected_palette_entry(
            "mekanism:basic_universal_cable",
            &[("north", "normal"), ("redstone", "disabled")]
        ))
    );
    assert_eq!(
        after_col_0.get_block_at(4, 5, 6),
        Some(&expected_palette_entry("minecraft:dirt", &[]))
    );
    assert_eq!(
        after_col_0.get_block_at(7, 8, 9),
        Some(&expected_palette_entry("ae2:controller", &[("state", "online")]))
    );
    assert_eq!(
        after_col_1.get_block_at(0, 0, 0),
        Some(&expected_palette_entry("pipez:item_pipe", &[("has_data", "true")]))
    );
    assert_eq!(
        after_col_1.get_block_at(5, 10, 12),
        Some(&expected_palette_entry(
            "minecraft:chest",
            &[("facing", "west"), ("waterlogged", "false")]
        ))
    );
    assert_eq!(
        after_col_1.get_block_at(2, -10, 3),
        Some(&expected_palette_entry("minecraft:diamond_ore", &[]))
    );

    // Verify EVERY unmutated block in both modified chunks is unchanged.
    for x in 0..16u8 {
        for y in 0..16i32 {
            for z in 0..16u8 {
                if ![(1u8, 2i32, 3u8), (4, 5, 6), (7, 8, 9)].contains(&(x, y, z)) {
                    assert_eq!(
                        after_col_0.get_block_at(x, y, z),
                        before_col_0.get_block_at(x, y, z),
                        "unmutated block ({x},{y},{z}) in chunk (0,0) changed"
                    );
                }
                if ![(0u8, 0i32, 0u8), (5, 10, 12)].contains(&(x, y, z)) {
                    assert_eq!(
                        after_col_1.get_block_at(x, y, z),
                        before_col_1.get_block_at(x, y, z),
                        "unmutated block ({x},{y},{z}) in chunk (1,0) Y=0 changed"
                    );
                }
            }
        }
    }
    for x in 0..16u8 {
        for y in -16..0i32 {
            for z in 0..16u8 {
                if (x, y, z) != (2, -10, 3) {
                    assert_eq!(
                        after_col_1.get_block_at(x, y, z),
                        before_col_1.get_block_at(x, y, z),
                        "unmutated block ({x},{y},{z}) in chunk (1,0) Y=-1 changed"
                    );
                }
            }
        }
    }

    // Verify zero unexpected diffs across all non-block_states tags in the 2 modified chunks.
    let mut unexpected_diffs = Vec::new();
    let sec_ys_0 = BTreeSet::from([0]);
    unexpected_diffs.extend(diff_modified_chunk_non_block_states(
        "chunk[0]",
        &before_region.chunk(0).expect("b0").root,
        &after_chunk_0.root,
        &sec_ys_0,
    ));
    let sec_ys_1 = BTreeSet::from([-1, 0]);
    unexpected_diffs.extend(diff_modified_chunk_non_block_states(
        "chunk[1]",
        &before_region.chunk(1).expect("b1").root,
        &after_chunk_1.root,
        &sec_ys_1,
    ));
    assert!(
        unexpected_diffs.is_empty(),
        "unexpected_diffs={unexpected_diffs:?}"
    );
    println!(
        "synthetic_cow_flush: chunks_modified={} untouched={} blocks_mutated={} unexpected_diffs=0",
        receipt.chunks_modified, receipt.chunks_preserved_untouched, receipt.blocks_mutated
    );
}

#[test]
fn cow_flusher_negative_controls_and_single_valued_palette_behavior() {
    // 1. Single-valued palette stays single-valued (no `data` tag) when mutated to same block.
    let mut single_root = synthetic_chunk_root(0, 0, false);
    let applied = apply_block_mutations_to_chunk_nbt(
        &mut single_root,
        &[BlockMutation::plain(BlockPos::new(3, 5, 7), "minecraft:air")],
    )
    .expect("no-op single valued");
    assert_eq!(applied, 1);
    if let Some(NbtTag::List(secs)) = single_root.get("sections")
        && let Some(NbtTag::Compound(s1)) = secs.items.get(1)
        && let Some(NbtTag::Compound(bs)) = s1.get("block_states")
    {
        assert!(bs.get("data").is_none(), "single-valued palette must omit data");
    } else {
        panic!("missing Y=0 section");
    }

    // 2. Missing section fails closed without mutating anything.
    let before_err = single_root.clone();
    let err = apply_block_mutations_to_chunk_nbt(
        &mut single_root,
        &[BlockMutation::plain(BlockPos::new(0, 200, 0), "minecraft:stone")],
    )
    .expect_err("missing section must error");
    assert!(matches!(err, ChunkSaveError::SectionNotFound { section_y: 12 }));
    assert_eq!(single_root, before_err);

    // 3. Missing region / missing chunk slot fail closed without modifying disk.
    let tmp = temp_dir("neg");
    let region_dir = tmp.0.join("region");
    std::fs::create_dir_all(&region_dir).expect("mkdir");
    let missing_reg = flush_mutations_cow(
        &region_dir,
        &[BlockMutation::plain(BlockPos::new(0, 64, 0), "minecraft:stone")],
    )
    .expect_err("missing region must error");
    assert!(matches!(missing_reg, ChunkSaveError::RegionNotFound(_)));

    let mut reg = RegionFile::new();
    reg.chunks[0] = Some(RegionChunk {
        index: 0,
        timestamp: 1,
        compression: COMPRESSION_ZLIB,
        root: synthetic_chunk_root(0, 0, true),
    });
    let r_path = region_dir.join("r.0.0.mca");
    let orig = reg.to_bytes().expect("encode");
    std::fs::write(&r_path, &orig).expect("write");
    let missing_chunk = flush_mutations_cow(
        &region_dir,
        &[BlockMutation::plain(BlockPos::new(80, 5, 0), "minecraft:stone")],
    )
    .expect_err("empty chunk slot must fail");
    assert_eq!(
        missing_chunk,
        ChunkSaveError::ChunkNotFound {
            chunk: ChunkPos::new(5, 0)
        }
    );
    assert_eq!(std::fs::read(&r_path).expect("read back"), orig);
}

const ATM10_WORLDS_ROOT: &str = concat!(env!("HOME"), "/.mmt/mc-hyper/worlds");
const ATM10_REGION_CANDIDATES: &[&str] = &[
    concat!(env!("HOME"), "/.mmt/mc-hyper/worlds/pack-atm10-8.7-3c9667083d/world/region"),
    concat!(env!("HOME"), "/.mmt/mc-hyper/worlds/pack-atm10-8.7-3c9667083d/region"),
];

fn find_atm10_region_dir() -> Option<PathBuf> {
    for candidate in ATM10_REGION_CANDIDATES {
        let path = Path::new(candidate);
        if path.is_dir() {
            return Some(path.to_path_buf());
        }
    }
    let worlds_root = Path::new(ATM10_WORLDS_ROOT);
    let entries = std::fs::read_dir(worlds_root).ok()?;
    let mut pack_dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_dir()
                && path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|name| name.starts_with("pack-atm10-8.7-"))
        })
        .collect();
    pack_dirs.sort();
    for pack_dir in pack_dirs {
        let world_region = pack_dir.join("world").join("region");
        if world_region.is_dir() {
            return Some(world_region);
        }
        let flat_region = pack_dir.join("region");
        if flat_region.is_dir() {
            return Some(flat_region);
        }
    }
    None
}

fn parse_region_coords(file_name: &str) -> Option<(i32, i32)> {
    let rest = file_name.strip_prefix("r.")?.strip_suffix(".mca")?;
    let (rx, rz) = rest.split_once('.')?;
    Some((rx.parse().ok()?, rz.parse().ok()?))
}

#[test]
fn real_atm10_8_7_mca_surgical_cow_proof() {
    let Some(src_region_dir) = find_atm10_region_dir() else {
        println!("real_atm10_cow_flush skipped=absent root={ATM10_WORLDS_ROOT}");
        return;
    };

    let mut mca_files: Vec<PathBuf> = std::fs::read_dir(&src_region_dir)
        .expect("read ATM10 region dir")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension().is_some_and(|ext| ext == "mca")
                && path.metadata().is_ok_and(|meta| meta.len() > (2 * SECTOR_BYTES) as u64)
        })
        .collect();
    mca_files.sort();

    // Prefer r.0.0.mca if it has >= 3 populated modern chunks, else first matching file.
    if let Some(pos) = mca_files
        .iter()
        .position(|p| p.file_name().is_some_and(|n| n == "r.0.0.mca"))
    {
        let r00 = mca_files.remove(pos);
        mca_files.insert(0, r00);
    }

    struct ChosenAtm10Region {
        src_path: PathBuf,
        before_region: RegionFile,
        picked_chunks: Vec<(usize, ChunkColumn)>,
    }

    struct Atm10TargetSpec {
        pick_idx: usize,
        lx: u8,
        ly: u8,
        lz: u8,
        block_name: &'static str,
        props: &'static [(&'static str, &'static str)],
    }

    let mut chosen: Option<ChosenAtm10Region> = None;
    for path in mca_files {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some((rx, rz)) = parse_region_coords(name) else {
            continue;
        };
        let bytes = std::fs::read(&path).expect("read source .mca");
        let region = match RegionFile::from_bytes(&bytes) {
            Ok(r) => r,
            Err(_) => continue,
        };
        let mut candidates = Vec::new();
        for chunk in region.chunks.iter().flatten() {
            if chunk.root.get("sections").is_none() {
                continue;
            }
            if let Ok(col) = ChunkColumn::from_nbt(&chunk.root)
                && !col.sections.is_empty()
            {
                let expected_cx = rx * 32 + (chunk.index % 32) as i32;
                let expected_cz = rz * 32 + (chunk.index / 32) as i32;
                if col.pos == ChunkPos::new(expected_cx, expected_cz) {
                    candidates.push((chunk.index, col));
                }
            }
            if candidates.len() >= 3 {
                break;
            }
        }
        if candidates.len() >= 3 {
            chosen = Some(ChosenAtm10Region {
                src_path: path,
                before_region: region,
                picked_chunks: candidates,
            });
            break;
        }
    }

    let ChosenAtm10Region {
        src_path,
        before_region,
        picked_chunks,
    } = chosen.expect("expected at least one ATM10 .mca with 3 modern populated chunks");
    let file_name = src_path
        .file_name()
        .and_then(|n| n.to_str())
        .expect("file name")
        .to_string();

    // Copy ONE .mca file into a TEMP directory; NEVER write to the real world dir.
    let tmp = temp_dir("atm10");
    let tmp_region_dir = tmp.0.join("region");
    std::fs::create_dir_all(&tmp_region_dir).expect("create temp region dir");
    let copied_path = tmp_region_dir.join(&file_name);
    std::fs::copy(&src_path, &copied_path).expect("copy single .mca into temp dir");

    let before_bytes = std::fs::read(&copied_path).expect("read copied .mca");
    let before_raw = raw_slot_payloads(&before_bytes);

    // Pick 5 block mutations across the 3 real chunks (2 + 2 + 1).
    let target_specs = [
        Atm10TargetSpec {
            pick_idx: 0,
            lx: 2,
            ly: 5,
            lz: 7,
            block_name: "mekanism:basic_universal_cable",
            props: &[("redstone", "disabled")],
        },
        Atm10TargetSpec {
            pick_idx: 0,
            lx: 11,
            ly: 9,
            lz: 13,
            block_name: "minecraft:diamond_block",
            props: &[],
        },
        Atm10TargetSpec {
            pick_idx: 1,
            lx: 3,
            ly: 4,
            lz: 8,
            block_name: "pipez:item_pipe",
            props: &[("has_data", "true")],
        },
        Atm10TargetSpec {
            pick_idx: 1,
            lx: 14,
            ly: 12,
            lz: 1,
            block_name: "minecraft:emerald_block",
            props: &[],
        },
        Atm10TargetSpec {
            pick_idx: 2,
            lx: 6,
            ly: 7,
            lz: 10,
            block_name: "ae2:fluix_block",
            props: &[],
        },
    ];

    let mut mutations = Vec::with_capacity(5);
    let mut mutated_sections_by_slot: BTreeMap<usize, BTreeSet<i32>> = BTreeMap::new();
    let mut expected_reads: Vec<(usize, u8, i32, u8, PaletteEntry)> = Vec::with_capacity(5);

    for spec in &target_specs {
        let (slot_idx, col) = &picked_chunks[spec.pick_idx];
        let sec = col
            .sections
            .iter()
            .find(|s| s.section_y >= 0)
            .unwrap_or(&col.sections[0]);
        let world_y = i32::from(sec.section_y) * 16 + i32::from(spec.ly);
        let world_x = col.pos.x * 16 + i32::from(spec.lx);
        let world_z = col.pos.z * 16 + i32::from(spec.lz);
        let pos = BlockPos::new(world_x, world_y, world_z);
        let owned_props: Vec<(String, String)> = spec
            .props
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        let entry = expected_palette_entry(spec.block_name, spec.props);
        mutations.push(BlockMutation::with_properties(pos, spec.block_name, owned_props));
        mutated_sections_by_slot
            .entry(*slot_idx)
            .or_default()
            .insert(i32::from(sec.section_y));
        expected_reads.push((*slot_idx, spec.lx, world_y, spec.lz, entry));
    }

    let receipt = flush_mutations_cow(&tmp_region_dir, &mutations).expect("ATM10 CoW flush");
    assert_eq!(receipt.region_files_written, 1);
    assert_eq!(receipt.chunks_modified, 3);
    assert_eq!(receipt.blocks_mutated, 5);

    let after_bytes = std::fs::read(&copied_path).expect("read flushed ATM10 .mca");
    let after_raw = raw_slot_payloads(&after_bytes);
    let after_region = RegionFile::from_bytes(&after_bytes).expect("reparse ATM10 .mca");

    // 1. Verify all 5 mutated blocks read back identically.
    for (slot_idx, lx, world_y, lz, expected_entry) in &expected_reads {
        let chunk = after_region.chunk(*slot_idx).expect("modified chunk present");
        let col = ChunkColumn::from_nbt(&chunk.root).expect("decode modified ATM10 chunk");
        assert_eq!(
            col.get_block_at(*lx, *world_y, *lz),
            Some(expected_entry),
            "mutated block mismatch in slot {slot_idx} at ({lx},{world_y},{lz})"
        );
    }

    // 2. Full NBT diff across EVERY non-block_states tag in the 3 modified chunks
    //    AND every tag + raw compressed payload in all untouched chunks.
    let mut unexpected_diffs = Vec::new();
    let mut untouched_checked = 0usize;
    for slot_idx in 0..CHUNK_SLOTS {
        if let Some(mutated_secs) = mutated_sections_by_slot.get(&slot_idx) {
            let b_chunk = before_region.chunk(slot_idx).expect("before modified");
            let a_chunk = after_region.chunk(slot_idx).expect("after modified");
            if b_chunk.compression != a_chunk.compression {
                unexpected_diffs.push(format!("slot {slot_idx} compression changed"));
            }
            if b_chunk.timestamp != a_chunk.timestamp {
                unexpected_diffs.push(format!("slot {slot_idx} timestamp changed"));
            }
            unexpected_diffs.extend(diff_modified_chunk_non_block_states(
                &format!("chunk[{slot_idx}]"),
                &b_chunk.root,
                &a_chunk.root,
                mutated_secs,
            ));
        } else {
            if before_raw[slot_idx] != after_raw[slot_idx] {
                unexpected_diffs.push(format!("untouched slot {slot_idx} raw compressed bytes differed"));
            }
            match (before_region.chunk(slot_idx), after_region.chunk(slot_idx)) {
                (None, None) => {
                    if before_region.timestamps[slot_idx] != after_region.timestamps[slot_idx] {
                        unexpected_diffs.push(format!("empty slot {slot_idx} timestamp differed"));
                    }
                }
                (Some(b), Some(a)) => {
                    untouched_checked += 1;
                    if b.timestamp != a.timestamp {
                        unexpected_diffs.push(format!("untouched slot {slot_idx} timestamp differed"));
                    }
                    if let Some(d) =
                        diff_compound_nbt(&b.root.value, &a.root.value, &format!("chunk[{slot_idx}]"))
                    {
                        unexpected_diffs.push(d.to_string());
                    }
                }
                _ => unexpected_diffs.push(format!("slot {slot_idx} population state changed")),
            }
        }
    }

    assert_eq!(untouched_checked, receipt.chunks_preserved_untouched);
    assert!(
        unexpected_diffs.is_empty(),
        "unexpected_diffs ({}) = {:?}",
        unexpected_diffs.len(),
        unexpected_diffs.first()
    );

    println!(
        "atm10_cow_flush: region={file_name} chunks_modified={} untouched={} blocks_mutated={} unexpected_diffs=0 elapsed_ms={}",
        receipt.chunks_modified,
        receipt.chunks_preserved_untouched,
        receipt.blocks_mutated,
        receipt.elapsed_ms
    );
}
