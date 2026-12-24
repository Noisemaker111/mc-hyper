//! Multi-era Anvil chunk proof: synthetic 1.7.10/1.12.2 legacy,
//! 1.15 stretched, 1.16 padded and 1.21/26.x modern chunks, plus a
//! real-world `.mca` corpus sweep (skips absent worlds, fails loudly
//! on a present world with zero decoded chunks or any failure).

use std::path::{Path, PathBuf};

use mchyper_world::SECTION_VOLUME;
use mchyper_world::chunk::{
    ChunkColumn, ChunkStorageEra, PaletteEntry, detect_chunk_era,
};
use mchyper_world::mca::RegionFile;
use mchyper_world::nbt::{NbtCompound, NbtList, NbtRoot, NbtTag};
use mchyper_world::palette::{
    PaletteError, pack_section_indices, pack_section_indices_stretched,
    unpack_section_indices_stretched,
};

fn set_nibble(bytes: &mut [i8], position: usize, nibble: u8) {
    if position.is_multiple_of(2) {
        bytes[position / 2] |= (nibble & 0x0F) as i8;
    } else {
        bytes[position / 2] |= ((nibble & 0x0F) << 4) as i8;
    }
}

fn get_nibble(bytes: &[i8], position: usize) -> u8 {
    let byte = bytes[position / 2] as u8;
    if position.is_multiple_of(2) {
        byte & 0x0F
    } else {
        (byte >> 4) & 0x0F
    }
}

fn compound(entries: Vec<(&str, NbtTag)>) -> NbtTag {
    NbtTag::Compound(NbtCompound::from_entries(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    ))
}

fn palette_entry(name: &str) -> NbtTag {
    compound(vec![("Name", NbtTag::String(name.to_string()))])
}

fn palette_list(names: &[String]) -> NbtTag {
    NbtTag::List(NbtList::new(
        10,
        names.iter().map(|name| palette_entry(name)).collect(),
    ))
}

fn level_root(data_version: i32, sections: Vec<NbtTag>) -> NbtRoot {
    let level = NbtCompound::from_entries(vec![
        ("xPos".to_string(), NbtTag::Int(3)),
        ("zPos".to_string(), NbtTag::Int(-2)),
        (
            "Sections".to_string(),
            NbtTag::List(NbtList::new(10, sections)),
        ),
    ]);
    NbtRoot {
        name: String::new(),
        value: NbtCompound::from_entries(vec![
            ("DataVersion".to_string(), NbtTag::Int(data_version)),
            ("Level".to_string(), NbtTag::Compound(level)),
        ]),
    }
}

fn state_id(name: &str) -> i32 {
    name.bytes().fold(0i32, |acc, byte| {
        acc.wrapping_mul(31).wrapping_add(i32::from(byte))
    })
}

#[test]
fn legacy_1_7_12_blocks_data_add_decode_and_roundtrip() {
    // Positions are pack_local indices: y*256 + z*16 + x.
    let mut blocks = vec![0i8; 4096];
    let mut data = vec![0i8; 2048];
    let mut add = vec![0i8; 2048];
    let place = |blocks: &mut [i8], data: &mut [i8], add: &mut [i8], pos: usize, id: u16, meta: u8| {
        blocks[pos] = (id & 0xFF) as i8;
        set_nibble(data, pos, meta);
        set_nibble(add, pos, ((id >> 8) & 0x0F) as u8);
    };
    place(&mut blocks, &mut data, &mut add, 0, 7, 0); // bedrock (0,0,0)
    place(&mut blocks, &mut data, &mut add, 1, 1, 0); // stone (1,0,0)
    place(&mut blocks, &mut data, &mut add, 2, 61, 3); // furnace meta 3
    place(&mut blocks, &mut data, &mut add, 3, 3077, 5); // modded via Add
    place(&mut blocks, &mut data, &mut add, 4, 9, 0); // water (alias id 9)
    place(&mut blocks, &mut data, &mut add, 4095, 56, 0); // diamond ore, last slot

    let section = compound(vec![
        ("Y", NbtTag::Byte(0)),
        ("Blocks", NbtTag::ByteArray(blocks.clone())),
        ("Data", NbtTag::ByteArray(data.clone())),
        ("Add", NbtTag::ByteArray(add.clone())),
    ]);
    let root = level_root(1343, vec![section]);
    assert_eq!(
        detect_chunk_era(&root).expect("era"),
        ChunkStorageEra::PreFlattening1_7_12
    );
    let (column, era) = ChunkColumn::from_nbt_with_era(&root).expect("decode legacy");
    assert_eq!(era, ChunkStorageEra::PreFlattening1_7_12);
    assert_eq!((column.pos.x, column.pos.z), (3, -2));
    assert_eq!(column.sections.len(), 1);
    let section = &column.sections[0];
    assert_eq!(section.non_air_count, 6);
    assert_eq!(
        column.get_block_at(0, 0, 0).expect("bedrock").name,
        "minecraft:bedrock"
    );
    assert_eq!(
        column.get_block_at(1, 0, 0).expect("stone").name,
        "minecraft:stone"
    );
    let furnace = column.get_block_at(2, 0, 0).expect("furnace").clone();
    assert_eq!(furnace.name, "minecraft:furnace");
    assert_eq!(furnace.properties, vec![("meta".to_string(), "3".to_string())]);
    let modded = column.get_block_at(3, 0, 0).expect("modded").clone();
    assert_eq!(modded.name, "legacy:id_3077_meta_5");
    assert_eq!(
        column.get_block_at(4, 0, 0).expect("water").name,
        "minecraft:water"
    );
    assert_eq!(
        column.get_block_at(15, 15, 15).expect("diamond ore").name,
        "minecraft:diamond_ore"
    );
    assert_eq!(
        column.get_block_at(5, 0, 0).expect("air").name,
        "minecraft:air"
    );

    // Re-encode to legacy NBT: Blocks/Data/Add nibbles round-trip.
    // (Alias id 9 encodes canonically as water id 8; every other
    // placed slot is byte-exact.)
    let NbtTag::Compound(encoded) = section.to_legacy_pre_flattening_nbt() else {
        panic!("legacy encode must be a compound");
    };
    let Some(NbtTag::ByteArray(enc_blocks)) = encoded.get("Blocks") else {
        panic!("Blocks missing");
    };
    let Some(NbtTag::ByteArray(enc_data)) = encoded.get("Data") else {
        panic!("Data missing");
    };
    let Some(NbtTag::ByteArray(enc_add)) = encoded.get("Add") else {
        panic!("Add missing");
    };
    assert_eq!(enc_blocks.len(), 4096);
    for pos in [0usize, 1, 2, 3, 4095] {
        assert_eq!(enc_blocks[pos], blocks[pos], "Blocks[{pos}]");
        assert_eq!(get_nibble(enc_data, pos), get_nibble(&data, pos), "Data[{pos}]");
        assert_eq!(get_nibble(enc_add, pos), get_nibble(&add, pos), "Add[{pos}]");
    }
    assert_eq!(enc_blocks[4] as u8, 8, "water canonicalizes to id 8");

    // Decode the re-encoded section back through the chunk decoder.
    let reroot = level_root(169, vec![NbtTag::Compound(encoded)]);
    let (roundtrip, _) = ChunkColumn::from_nbt_with_era(&reroot).expect("decode re-encoded");
    assert_eq!(roundtrip.sections[0].non_air_count, 6);
    assert_eq!(
        roundtrip.get_block_at(3, 0, 0).expect("modded").name,
        "legacy:id_3077_meta_5"
    );
    assert_eq!(
        roundtrip.get_block_at(2, 0, 0).expect("furnace").clone(),
        furnace
    );

    // Wire encoding is non-empty valid bytes.
    let wire = column.encode_all_sections_wire_1_21_1(state_id);
    assert!(!wire.is_empty());
    assert_eq!(u16::from_be_bytes([wire[0], wire[1]]), 6);
}

#[test]
fn stretched_1_15_unpack_crosses_long_boundaries_with_negative_controls() {
    // palette_len 33 -> 6 bits/entry, which does not divide 64: entries
    // at positions 10, 21, 32, ... span two longs.
    let palette_len = 33usize;
    let mut indices = [0u16; SECTION_VOLUME];
    for (position, slot) in indices.iter_mut().enumerate() {
        *slot = ((position * 37 + 11) % palette_len) as u16;
    }
    // Distinct sentinel values at the boundary-crossing positions.
    indices[10] = 32;
    indices[21] = 31;
    indices[32] = 30;
    indices[4095] = 29;
    let packed = pack_section_indices_stretched(&indices, 6);
    assert_eq!(packed.len(), (4096usize * 6).div_ceil(64));
    let unpacked =
        unpack_section_indices_stretched(palette_len, Some(&packed)).expect("stretched unpack");
    assert_eq!(*unpacked, indices);
    for pos in [10usize, 21, 32, 4095] {
        assert_eq!(unpacked[pos], indices[pos], "crossing position {pos}");
    }

    // Negative controls: truncated, missing, out-of-range, empty.
    let short = &packed[..packed.len() - 1];
    assert!(matches!(
        unpack_section_indices_stretched(palette_len, Some(short)),
        Err(PaletteError::Truncated { .. })
    ));
    assert!(matches!(
        unpack_section_indices_stretched(palette_len, None),
        Err(PaletteError::Truncated {
            actual_longs: 0,
            ..
        })
    ));
    let mut bad = [0u16; SECTION_VOLUME];
    bad[10] = 33; // out of range for a 33-entry palette, at a crossing slot
    let bad_packed = pack_section_indices_stretched(&bad, 6);
    assert!(matches!(
        unpack_section_indices_stretched(palette_len, Some(&bad_packed)),
        Err(PaletteError::IndexOutOfRange {
            position: 10,
            value: 33,
            palette_len: 33,
        })
    ));
    assert_eq!(
        unpack_section_indices_stretched(0, Some(&packed)),
        Err(PaletteError::EmptyPalette)
    );

    // Chunk-level: 1.15 Level.Sections with Palette + BlockStates.
    let names: Vec<String> = (0..palette_len)
        .map(|i| format!("minecraft:block_{i}"))
        .collect();
    let section = compound(vec![
        ("Y", NbtTag::Byte(0)),
        ("Palette", palette_list(&names)),
        ("BlockStates", NbtTag::LongArray(packed.clone())),
    ]);
    let root = level_root(2230, vec![section]);
    assert_eq!(
        detect_chunk_era(&root).expect("era"),
        ChunkStorageEra::FlattenedStretched1_13_15
    );
    let (column, _) = ChunkColumn::from_nbt_with_era(&root).expect("decode 1.15");
    let decoded = &column.sections[0];
    assert_eq!(*decoded.blocks, indices);
    assert!(decoded.non_air_count > 0);
    assert!(!column.encode_all_sections_wire_1_21_1(state_id).is_empty());
}

#[test]
fn padded_1_16_level_sections_and_empty_air_section() {
    let names = vec![
        "minecraft:air".to_string(),
        "minecraft:stone".to_string(),
        "minecraft:dirt".to_string(),
    ];
    let mut indices = [0u16; SECTION_VOLUME];
    for (position, slot) in indices.iter_mut().enumerate() {
        *slot = (position % 3) as u16;
    }
    let packed = pack_section_indices(&indices, 4);
    let main = compound(vec![
        ("Y", NbtTag::Byte(0)),
        ("Palette", palette_list(&names)),
        ("BlockStates", NbtTag::LongArray(packed)),
    ]);
    // Empty section: Y only, no Palette/BlockStates -> air section.
    let empty = compound(vec![("Y", NbtTag::Byte(1))]);
    let root = level_root(2567, vec![main, empty]);
    assert_eq!(
        detect_chunk_era(&root).expect("era"),
        ChunkStorageEra::FlattenedPadded1_16_17
    );
    let (column, era) = ChunkColumn::from_nbt_with_era(&root).expect("decode 1.16");
    assert_eq!(era, ChunkStorageEra::FlattenedPadded1_16_17);
    assert_eq!(column.sections.len(), 2);
    assert_eq!(*column.sections[0].blocks, indices);
    assert!(column.sections[0].non_air_count > 0);
    let air = &column.sections[1];
    assert_eq!(air.section_y, 1);
    assert_eq!(air.non_air_count, 0);
    assert_eq!(air.palette, vec![PaletteEntry::plain("minecraft:air")]);
    assert!(air.blocks.iter().all(|&slot| slot == 0));
}

fn modern_root(data_version: i32, names: &[&str], indices: &[u16; SECTION_VOLUME]) -> NbtRoot {
    let packed = pack_section_indices(indices, 4);
    let owned: Vec<String> = names.iter().map(|name| name.to_string()).collect();
    let block_states = compound(vec![
        ("palette", palette_list(&owned)),
        ("data", NbtTag::LongArray(packed)),
    ]);
    let bedrock_section = compound(vec![
        ("Y", NbtTag::Byte(-4)),
        ("block_states", block_states),
    ]);
    // Light-only section (no block_states): skipped, as before.
    let light_only = compound(vec![("Y", NbtTag::Byte(-5))]);
    NbtRoot {
        name: String::new(),
        value: NbtCompound::from_entries(vec![
            ("DataVersion".to_string(), NbtTag::Int(data_version)),
            ("xPos".to_string(), NbtTag::Int(0)),
            ("zPos".to_string(), NbtTag::Int(0)),
            (
                "sections".to_string(),
                NbtTag::List(NbtList::new(10, vec![bedrock_section, light_only])),
            ),
        ]),
    }
}

#[test]
fn modern_1_21_and_26_3_decode_preserved() {
    let mut indices = [1u16; SECTION_VOLUME];
    for slot in indices.iter_mut().take(10) {
        *slot = 0;
    }
    for (version, label) in [(3953, "1.21.1"), (5000, "26.3-synthetic")] {
        let root = modern_root(version, &["minecraft:air", "minecraft:bedrock"], &indices);
        assert_eq!(
            detect_chunk_era(&root).expect("era"),
            ChunkStorageEra::Modern1_18Plus,
            "{label}"
        );
        let (column, era) = ChunkColumn::from_nbt_with_era(&root).expect("decode modern");
        assert_eq!(era, ChunkStorageEra::Modern1_18Plus, "{label}");
        assert_eq!(column.data_version, version, "{label}");
        assert_eq!(column.sections.len(), 1, "{label}: light-only skipped");
        let section = &column.sections[0];
        assert_eq!(section.section_y, -4, "{label}");
        assert_eq!(section.non_air_count, 4096 - 10, "{label}");
        assert_eq!(
            column.get_block_at(15, -64, 15).expect("bedrock").name,
            "minecraft:bedrock",
            "{label}"
        );
        assert!(!column.encode_all_sections_wire_1_21_1(state_id).is_empty());
    }
}

#[test]
fn modern_26_3_string_palette_entries() {
    // 26.3 (DataVersion 5023) writes palette entries as plain strings,
    // with block-state properties in `name[k=v]` form.
    let names = [
        "minecraft:air",
        "minecraft:oak_log[axis=y]",
        "minecraft:stone",
    ];
    let mut indices = [0u16; SECTION_VOLUME];
    indices[0] = 1;
    indices[1] = 2;
    let packed = pack_section_indices(&indices, 4);
    let block_states = compound(vec![
        (
            "palette",
            NbtTag::List(NbtList::new(
                8,
                names
                    .iter()
                    .map(|name| NbtTag::String(name.to_string()))
                    .collect(),
            )),
        ),
        ("data", NbtTag::LongArray(packed)),
    ]);
    let section = compound(vec![
        ("Y", NbtTag::Byte(-4)),
        ("block_states", block_states),
    ]);
    let root = NbtRoot {
        name: String::new(),
        value: NbtCompound::from_entries(vec![
            ("DataVersion".to_string(), NbtTag::Int(5023)),
            ("xPos".to_string(), NbtTag::Int(0)),
            ("zPos".to_string(), NbtTag::Int(0)),
            (
                "sections".to_string(),
                NbtTag::List(NbtList::new(10, vec![section])),
            ),
        ]),
    };
    let (column, era) = ChunkColumn::from_nbt_with_era(&root).expect("decode 26.3 strings");
    assert_eq!(era, ChunkStorageEra::Modern1_18Plus);
    let section = &column.sections[0];
    assert_eq!(section.palette[0], PaletteEntry::plain("minecraft:air"));
    assert_eq!(
        section.palette[1],
        PaletteEntry {
            name: "minecraft:oak_log".to_string(),
            properties: vec![("axis".to_string(), "y".to_string())],
        }
    );
    assert_eq!(section.non_air_count, 2);
    assert_eq!(
        column.get_block_at(0, -64, 0).expect("oak log").name,
        "minecraft:oak_log"
    );
}

const REAL_WORLDS: &[&str] = &[
    concat!(env!("HOME"), "/.mmt/packs/fingerprint-worlds/1.15-0"),
    concat!(env!("HOME"), "/.mmt/packs/fingerprint-worlds/1.16-0"),
    concat!(env!("HOME"), "/.mmt/packs/fingerprint-worlds/1.18-0"),
    concat!(env!("HOME"), "/.mmt/packs/fingerprint-worlds/1.21-0"),
    concat!(env!("HOME"), "/.mmt/packs/fingerprint-worlds/26.1-0"),
    concat!(env!("HOME"), "/.mmt/packs/fingerprint-worlds/26.3-0"),
    concat!(env!("HOME"), "/.mmt/mc-hyper/worlds/forge-1.20.1-d2a58043ce"),
    concat!(env!("HOME"), "/.mmt/packs/rlcraft-2.9.3/server/world"),
];

const MAX_CHUNKS_PER_WORLD: usize = 256;

/// Finds `region` directories containing `.mca` files at depth <= 5.
fn find_region_dirs(world: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack: Vec<(PathBuf, usize)> = vec![(world.to_path_buf(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        if dir.file_name().is_some_and(|name| name == "region") {
            let has_mca = std::fs::read_dir(&dir).is_ok_and(|entries| {
                entries.flatten().any(|entry| {
                    entry.path().extension().is_some_and(|ext| ext == "mca")
                })
            });
            if has_mca {
                found.push(dir);
            }
            continue;
        }
        if depth >= 5 {
            continue;
        }
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push((path, depth + 1));
                }
            }
        }
    }
    found.sort();
    found
}

#[test]
fn real_world_multi_era_corpus_decodes_cleanly() {
    let mut present_worlds = 0usize;
    for world_str in REAL_WORLDS {
        let world = Path::new(world_str);
        if !world.is_dir() {
            println!("era_world={world_str} skipped=absent");
            continue;
        }
        let region_dirs = find_region_dirs(world);
        let mut mca_files: Vec<PathBuf> = Vec::new();
        for dir in &region_dirs {
            if let Ok(entries) = std::fs::read_dir(dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().is_some_and(|ext| ext == "mca") {
                        mca_files.push(path);
                    }
                }
            }
        }
        mca_files.sort();
        let world_name = world
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| world_str.to_string());
        if mca_files.is_empty() {
            panic!("present world {world_str} has no .mca region files");
        }
        present_worlds += 1;

        let mut chunks = 0usize;
        let mut sections_total = 0usize;
        let mut non_air_total = 0u64;
        let mut wire_bytes_sample = 0usize;
        let mut failures = 0usize;
        let mut detected: Option<ChunkStorageEra> = None;
        // Per-file cap: the 256-chunk budget is spread across every
        // region file, so a world whose alphabetically-first region
        // holds only ungenerated (all-air) chunks still gets sampled
        // in its generated regions near spawn.
        let per_file_cap = MAX_CHUNKS_PER_WORLD.div_ceil(mca_files.len().max(1));
        'files: for path in &mca_files {
            let mut file_chunks = 0usize;
            let bytes = match std::fs::read(path) {
                Ok(bytes) => bytes,
                Err(_) => {
                    failures += 1;
                    continue;
                }
            };
            let region = match RegionFile::from_bytes(&bytes) {
                Ok(region) => region,
                Err(_) => {
                    failures += 1;
                    continue;
                }
            };
            for chunk in region.chunks.iter().flatten() {
                match ChunkColumn::from_nbt_with_era(&chunk.root) {
                    Ok((column, era)) => {
                        if detected.is_none() {
                            detected = Some(era);
                        }
                        chunks += 1;
                        file_chunks += 1;
                        sections_total += column.sections.len();
                        non_air_total += u64::from(
                            column
                                .sections
                                .iter()
                                .map(|s| u32::from(s.non_air_count))
                                .sum::<u32>(),
                        );
                        if wire_bytes_sample == 0 {
                            wire_bytes_sample =
                                column.encode_all_sections_wire_1_21_1(state_id).len();
                        }
                        if file_chunks >= per_file_cap {
                            break;
                        }
                        if chunks >= MAX_CHUNKS_PER_WORLD {
                            break 'files;
                        }
                    }
                    Err(err) => {
                        if failures < 3 {
                            eprintln!("decode failure in {}: {err}", path.display());
                        }
                        failures += 1;
                    }
                }
            }
        }
        let era = detected.unwrap_or(ChunkStorageEra::Modern1_18Plus);
        println!(
            "era_world={world_name} detected_era={era} chunks={chunks} \
             sections={sections_total} non_air={non_air_total} \
             wire_bytes_sample={wire_bytes_sample} failures={failures}"
        );
        assert!(
            chunks > 0 && non_air_total > 0 && failures == 0,
            "world {world_str}: chunks={chunks} non_air={non_air_total} failures={failures}"
        );
    }
    // On build host the fingerprint/forge worlds exist; on machines
    // without them every world skips gracefully and this stays 0.
    println!("present_worlds={present_worlds}");
}
