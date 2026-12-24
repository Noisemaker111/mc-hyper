//! Proof tests: (1) paletted-container pack/unpack exactness incl.
//! negative controls, (2) synthetic 1.21.1 chunk NBT decode -> O(1)
//! mutate -> wire encode, (3) real Vanilla 1.21.1 world decode.

use std::path::Path;
use std::time::Instant;

use mchyper_world::SECTION_VOLUME;
use mchyper_world::chunk::{ChunkColumn, ChunkSection, PaletteEntry};
use mchyper_world::mca::RegionFile;
use mchyper_world::nbt::{NbtCompound, NbtList, NbtRoot, NbtTag};
use mchyper_world::palette::{
    PaletteError, bits_per_entry_for_palette, encode_paletted_blocks_wire, pack_section_indices,
    unpack_section_indices,
};

fn patterned_indices(palette_len: u16) -> [u16; SECTION_VOLUME] {
    let len = usize::from(palette_len.max(1));
    let mut indices = [0u16; SECTION_VOLUME];
    for (position, slot) in indices.iter_mut().enumerate() {
        // Deterministic pattern spanning the whole palette (37 is coprime
        // with every power-of-two palette length used at 4..=8 bits).
        *slot = u16::try_from((position * 37 + 11) % len).unwrap_or_default();
    }
    indices
}

#[test]
fn palette_bitpack_roundtrips_at_bits_4_through_8_with_negative_controls() {
    for bits in 4u8..=8 {
        let palette_len = 1usize << bits;
        assert_eq!(bits_per_entry_for_palette(palette_len), bits);
        let indices = patterned_indices(palette_len as u16);
        assert!(indices.iter().any(|&value| value != 0));
        assert!(
            indices
                .iter()
                .any(|&value| usize::from(value) == palette_len - 1)
        );
        let packed = pack_section_indices(&indices, bits);
        let expected_longs = SECTION_VOLUME.div_ceil(64 / usize::from(bits));
        assert_eq!(packed.len(), expected_longs, "bits={bits}");
        let unpacked =
            unpack_section_indices(palette_len, Some(&packed)).expect("unpack packed section");
        assert_eq!(*unpacked, indices, "bits={bits} round-trip");

        // Truncated data must fail closed.
        let short = &packed[..packed.len() - 1];
        assert!(matches!(
            unpack_section_indices(palette_len, Some(short)),
            Err(PaletteError::Truncated { .. })
        ));
        assert!(matches!(
            unpack_section_indices(palette_len, None),
            Err(PaletteError::Truncated {
                actual_longs: 0,
                ..
            })
        ));
    }

    // Non-power-of-two palette: 17 entries -> 5 bits.
    assert_eq!(bits_per_entry_for_palette(17), 5);
    let indices = patterned_indices(17);
    let packed = pack_section_indices(&indices, 5);
    let unpacked = unpack_section_indices(17, Some(&packed)).expect("unpack 17-entry palette");
    assert_eq!(*unpacked, indices);

    // Out-of-range palette index (17 in a 17-entry palette) must fail.
    let mut bad = [0u16; SECTION_VOLUME];
    bad[0] = 17;
    let bad_packed = pack_section_indices(&bad, 5);
    assert!(matches!(
        unpack_section_indices(17, Some(&bad_packed)),
        Err(PaletteError::IndexOutOfRange {
            position: 0,
            value: 17,
            palette_len: 17,
        })
    ));

    // Single-valued palette: data absent or empty, all entries index 0.
    let single = unpack_section_indices(1, None).expect("single without data");
    assert!(single.iter().all(|&value| value == 0));
    let single_empty = unpack_section_indices(1, Some(&[])).expect("single with empty data");
    assert_eq!(*single, *single_empty);
    assert!(pack_section_indices(&single, 0).is_empty());

    // Empty palette must fail.
    assert_eq!(
        unpack_section_indices(0, None),
        Err(PaletteError::EmptyPalette)
    );

    // Wire encoder: single-value form is exactly [0, VarInt(id), VarInt(0)].
    let wire = encode_paletted_blocks_wire(&[42], &single);
    assert_eq!(wire, vec![0u8, 42, 0]);

    // Wire encoder: indirect form size is exact at 5 bits (4096 values).
    let wire_indices = patterned_indices(20);
    let indirect = encode_paletted_blocks_wire(&(0..20).collect::<Vec<i32>>(), &wire_indices);
    assert_eq!(indirect[0], 5);
    let expected_longs = SECTION_VOLUME.div_ceil(64 / 5);
    // 1 bits byte + 1 palette-len varint + 20 one-byte varints
    // + 2 longs-len varint bytes (342 > 127) + 8 bytes/long.
    assert_eq!(indirect.len(), 1 + 1 + 20 + 2 + expected_longs * 8);
}

fn palette_entry(name: &str) -> NbtTag {
    NbtTag::Compound(NbtCompound::from_entries(vec![(
        "Name".to_string(),
        NbtTag::String(name.to_string()),
    )]))
}

fn section_nbt(y: i8, names: &[&str], data: Option<Vec<i64>>) -> NbtTag {
    let mut block_states = NbtCompound::new();
    block_states.insert(
        "palette",
        NbtTag::List(NbtList::new(
            10,
            names.iter().map(|name| palette_entry(name)).collect(),
        )),
    );
    if let Some(data) = data {
        block_states.insert("data", NbtTag::LongArray(data));
    }
    let mut section = NbtCompound::new();
    section.insert("Y", NbtTag::Byte(y));
    section.insert("block_states", NbtTag::Compound(block_states));
    NbtTag::Compound(section)
}

fn synthetic_chunk_root() -> NbtRoot {
    // Y=4 section: palette [air, stone]; first 10 slots air, rest stone.
    let mut indices = [1u16; SECTION_VOLUME];
    for slot in indices.iter_mut().take(10) {
        *slot = 0;
    }
    let packed = pack_section_indices(&indices, 4);
    // Deliberately out of order, plus a light-only section (Y=-5, no
    // block_states) that must be skipped, plus a single-valued bedrock
    // section (Y=-4, no data array).
    let mut light_only = NbtCompound::new();
    light_only.insert("Y", NbtTag::Byte(-5));

    let mut root = NbtCompound::new();
    root.insert("DataVersion", NbtTag::Int(3953));
    root.insert("xPos", NbtTag::Int(0));
    root.insert("zPos", NbtTag::Int(0));
    root.insert(
        "sections",
        NbtTag::List(NbtList::new(
            10,
            vec![
                section_nbt(4, &["minecraft:air", "minecraft:stone"], Some(packed)),
                NbtTag::Compound(light_only),
                section_nbt(-4, &["minecraft:bedrock"], None),
            ],
        )),
    );
    NbtRoot {
        name: String::new(),
        value: root,
    }
}

fn state_id(name: &str) -> i32 {
    match name {
        "minecraft:air" => 0,
        "minecraft:stone" => 1,
        "minecraft:bedrock" => 2,
        "minecraft:diamond_block" => 3,
        other => 100 + other.len() as i32,
    }
}

#[test]
fn synthetic_chunk_decode_mutate_and_wire_encode() {
    let column = ChunkColumn::from_nbt(&synthetic_chunk_root()).expect("decode synthetic chunk");
    assert_eq!(column.pos.x, 0);
    assert_eq!(column.pos.z, 0);
    assert_eq!(column.data_version, 3953);
    // Light-only section skipped; remaining sorted ascending.
    let section_ys: Vec<i8> = column.sections.iter().map(|s| s.section_y).collect();
    assert_eq!(section_ys, vec![-4, 4]);

    let bedrock = &column.sections[0];
    assert_eq!(bedrock.non_air_count, 4096);
    let stone_section = &column.sections[1];
    assert_eq!(stone_section.non_air_count, 4096 - 10);
    assert_eq!(
        column
            .get_block_at(0, -64, 0)
            .expect("bedrock at y=-64")
            .name,
        "minecraft:bedrock"
    );
    assert_eq!(
        column.get_block_at(0, 64, 0).expect("air at origin").name,
        "minecraft:air"
    );
    assert_eq!(
        column.get_block_at(3, 64, 9).expect("stone").name,
        "minecraft:stone"
    );
    assert!(column.get_block_at(0, 500, 0).is_none());

    let mut column = column;
    // Stone -> diamond_block: non-air count unchanged, palette grows.
    assert!(column.set_block_at(3, 64, 9, "minecraft:diamond_block"));
    assert_eq!(
        column.get_block_at(3, 64, 9).expect("diamond").name,
        "minecraft:diamond_block"
    );
    let section = column
        .sections
        .iter()
        .find(|s| s.section_y == 4)
        .expect("section 4");
    assert_eq!(section.non_air_count, 4096 - 10);
    assert_eq!(section.palette.len(), 3);
    assert_eq!(section.palette[2].name, "minecraft:diamond_block");

    // Air -> stone reuses the existing entry and bumps the count by one.
    assert!(column.set_block_at(0, 64, 0, "minecraft:stone"));
    let section = column
        .sections
        .iter()
        .find(|s| s.section_y == 4)
        .expect("section 4");
    assert_eq!(section.non_air_count, 4096 - 9);
    assert_eq!(section.palette.len(), 3);

    // Missing section: mutation reports false, no panic.
    assert!(!column.set_block_at(0, 500, 0, "minecraft:stone"));

    let wire = column.encode_all_sections_wire_1_21_1(state_id);
    assert!(!wire.is_empty());
    // First section (Y=-4 bedrock): non_air 4096 BE, single-value bits=0,
    // VarInt(2), VarInt(0), biome bits=0, VarInt(0), VarInt(0).
    assert_eq!(
        &wire[..8],
        &[0x10, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00]
    );
    assert!(wire.len() > 8);

    // Section-level API agrees with the column API.
    let mut direct = ChunkSection::new(
        0,
        vec![PaletteEntry::plain("minecraft:air")],
        Box::new([0u16; SECTION_VOLUME]),
    );
    assert_eq!(direct.non_air_count, 0);
    direct
        .set_block_name(1, 2, 3, "minecraft:stone")
        .expect("set stone");
    assert_eq!(direct.non_air_count, 1);
    assert_eq!(
        direct.get_block(1, 2, 3).expect("get").name,
        "minecraft:stone"
    );
    assert!(direct.get_block(16, 0, 0).is_err());
    assert!(!direct.encode_wire_1_21_1(state_id).is_empty());
}

const VANILLA_REGION_DIR: &str =
    concat!(env!("HOME"), "/.mmt/mc-hyper/worlds/vanilla-1.21.1-8ba0ab394f/world/region");

#[test]
fn real_vanilla_1_21_1_world_decodes_all_chunks() {
    let region_dir = Path::new(VANILLA_REGION_DIR);
    if !region_dir.is_dir() {
        eprintln!("skipping real-world proof: {VANILLA_REGION_DIR} absent");
        return;
    }
    let started = Instant::now();
    let mut files: Vec<_> = std::fs::read_dir(region_dir)
        .expect("read region dir")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "mca"))
        .collect();
    files.sort();

    let mut decoded_chunks = 0usize;
    let mut total_sections = 0usize;
    let mut total_non_air_blocks = 0u64;
    let mut wire_bytes_sample = 0usize;
    let mut bedrock_at_minus64_in_chunk_0_0 = false;
    let mut bedrock_at_minus64_in_first_r0_chunk = false;
    let mut saw_first_r0_chunk = false;

    for path in &files {
        let bytes = std::fs::read(path).expect("read region file");
        let region = RegionFile::from_bytes(&bytes).expect("parse region file");
        for chunk in region.chunks.iter().flatten() {
            // Decode fully into a flat SoA column, then drop it before
            // the next chunk to bound peak memory across 2,809 chunks.
            let column = ChunkColumn::from_nbt(&chunk.root).expect("decode real chunk");
            decoded_chunks += 1;
            total_sections += column.sections.len();
            total_non_air_blocks += u64::from(
                column
                    .sections
                    .iter()
                    .map(|s| u32::from(s.non_air_count))
                    .sum::<u32>(),
            );
            if wire_bytes_sample == 0 {
                let lookup = |name: &str| -> i32 {
                    name.bytes().fold(0i32, |acc, byte| {
                        acc.wrapping_mul(31).wrapping_add(i32::from(byte))
                    })
                };
                wire_bytes_sample = column.encode_all_sections_wire_1_21_1(lookup).len();
            }
            let has_bedrock_layer = (0..16u8).any(|x| {
                (0..16u8).any(|z| {
                    column
                        .get_block_at(x, -64, z)
                        .is_some_and(|entry| entry.name == "minecraft:bedrock")
                })
            });
            if column.pos.x == 0 && column.pos.z == 0 {
                bedrock_at_minus64_in_chunk_0_0 = has_bedrock_layer;
            }
            if path.file_name().is_some_and(|name| name == "r.0.0.mca") && !saw_first_r0_chunk {
                saw_first_r0_chunk = true;
                bedrock_at_minus64_in_first_r0_chunk = has_bedrock_layer;
            }
        }
    }

    let elapsed_ms = started.elapsed().as_millis();
    println!(
        "decoded_chunks={decoded_chunks} total_sections={total_sections} \
         total_non_air_blocks={total_non_air_blocks} wire_bytes_sample={wire_bytes_sample} \
         elapsed_ms={elapsed_ms}"
    );
    assert_eq!(decoded_chunks, 2809);
    assert!(
        total_non_air_blocks > 1_000_000,
        "total_non_air_blocks={total_non_air_blocks}"
    );
    assert!(
        bedrock_at_minus64_in_chunk_0_0 || bedrock_at_minus64_in_first_r0_chunk,
        "expected bedrock at y=-64 in chunk (0,0) or first r.0.0.mca chunk"
    );
    assert!(wire_bytes_sample > 0);
}
