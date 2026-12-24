//! `level.dat` reader + spawn-window proof: synthetic modern (1.21.1)
//! and legacy (1.12.2) `level.dat` round-trips (gzip and raw), garbage
//! rejection, a synthetic radius-1 spawn window at a non-zero spawn,
//! and a real build host world proof over live `level.dat` + `.mca`
//! windows (graceful skip only when the worlds are absent).

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

use flate2::write::GzEncoder;
use flate2::Compression;
use mchyper_core::ChunkPos;
use mchyper_world::SECTION_VOLUME;
use mchyper_world::level_dat::{LevelDat, load_spawn_chunk_window};
use mchyper_world::mca::{COMPRESSION_ZLIB, RegionChunk, RegionFile};
use mchyper_world::nbt::{NbtCompound, NbtList, NbtRoot, NbtTag, encode_nbt};
use mchyper_world::palette::pack_section_indices;

fn compound(entries: Vec<(&str, NbtTag)>) -> NbtTag {
    NbtTag::Compound(NbtCompound::from_entries(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    ))
}

fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(bytes).expect("gzip write");
    encoder.finish().expect("gzip finish")
}

fn modern_level_dat() -> NbtRoot {
    let world_gen = compound(vec![("seed", NbtTag::Long(1234567890123))]);
    let version = compound(vec![("Name", NbtTag::String("1.21.1".to_string()))]);
    let datapacks = compound(vec![(
        "Enabled",
        NbtTag::List(NbtList::new(
            8,
            vec![
                NbtTag::String("vanilla".to_string()),
                NbtTag::String("fabric".to_string()),
            ],
        )),
    )]);
    let data = compound(vec![
        ("LevelName", NbtTag::String("Modern World".to_string())),
        ("SpawnX", NbtTag::Int(48)),
        ("SpawnY", NbtTag::Int(64)),
        ("SpawnZ", NbtTag::Int(-32)),
        ("RandomSeed", NbtTag::Long(-111)),
        ("WorldGenSettings", world_gen),
        ("GameType", NbtTag::Int(1)),
        ("Time", NbtTag::Long(10000)),
        ("DayTime", NbtTag::Long(6000)),
        ("DataVersion", NbtTag::Int(3953)),
        ("Version", version),
        ("hardcore", NbtTag::Byte(1)),
        ("Difficulty", NbtTag::Byte(3)),
        ("DataPacks", datapacks),
    ]);
    NbtRoot {
        name: String::new(),
        value: NbtCompound::from_entries(vec![("Data".to_string(), data)]),
    }
}

fn legacy_level_dat() -> NbtRoot {
    let data = compound(vec![
        ("LevelName", NbtTag::String("Legacy World".to_string())),
        ("SpawnX", NbtTag::Int(-100)),
        ("SpawnY", NbtTag::Int(70)),
        ("SpawnZ", NbtTag::Int(200)),
        ("RandomSeed", NbtTag::Long(-987654321)),
        ("GameType", NbtTag::Int(0)),
        ("Time", NbtTag::Long(500)),
        ("DayTime", NbtTag::Long(1000)),
        ("DataVersion", NbtTag::Int(1343)),
        ("hardcore", NbtTag::Byte(0)),
        ("Difficulty", NbtTag::Byte(2)),
    ]);
    NbtRoot {
        name: String::new(),
        value: NbtCompound::from_entries(vec![("Data".to_string(), data)]),
    }
}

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
        "mchyper-leveldat-{tag}-{}-{nanos}-{unique}",
        std::process::id()
    ));
    std::fs::create_dir_all(&path).expect("create temp dir");
    TempDir(path)
}

#[test]
fn synthetic_modern_and_legacy_level_dat_roundtrip() {
    let modern_raw = encode_nbt(&modern_level_dat());
    // Raw 0x0A form.
    let modern = LevelDat::from_gzip_bytes(&modern_raw).expect("modern raw");
    assert_eq!(modern.level_name, "Modern World");
    assert_eq!((modern.spawn_x, modern.spawn_y, modern.spawn_z), (48, 64, -32));
    assert_eq!(modern.seed, Some(1234567890123), "WorldGenSettings wins");
    assert_eq!(modern.game_type, 1);
    assert_eq!(modern.time, 10000);
    assert_eq!(modern.day_time, 6000);
    assert_eq!(modern.data_version, Some(3953));
    assert_eq!(modern.version_name.as_deref(), Some("1.21.1"));
    assert!(modern.hardcore);
    assert_eq!(modern.difficulty, 3);
    assert_eq!(modern.enabled_datapacks, ["vanilla", "fabric"]);
    assert_eq!(modern.spawn_chunk(), ChunkPos::new(3, -2));

    // GZip form + read_from_file.
    let modern_gz = gzip(&modern_raw);
    assert_eq!(LevelDat::from_gzip_bytes(&modern_gz).expect("modern gz"), modern);
    let tmp = temp_dir("modern");
    let dat_path = tmp.0.join("level.dat");
    std::fs::write(&dat_path, &modern_gz).expect("write level.dat");
    assert_eq!(LevelDat::read_from_file(&dat_path).expect("read file"), modern);
    assert_eq!(LevelDat::read_from_file(&tmp.0).expect("read dir"), modern);

    let legacy = LevelDat::from_gzip_bytes(&gzip(&encode_nbt(&legacy_level_dat())))
        .expect("legacy gz");
    assert_eq!(legacy.level_name, "Legacy World");
    assert_eq!((legacy.spawn_x, legacy.spawn_y, legacy.spawn_z), (-100, 70, 200));
    assert_eq!(legacy.seed, Some(-987654321), "RandomSeed fallback");
    assert_eq!(legacy.game_type, 0);
    assert_eq!(legacy.data_version, Some(1343));
    assert_eq!(legacy.version_name, None);
    assert!(!legacy.hardcore);
    assert_eq!(legacy.difficulty, 2);
    assert!(legacy.enabled_datapacks.is_empty());
    assert_eq!(legacy.spawn_chunk(), ChunkPos::new(-7, 12)); // -100/16, 200/16 euclid
    println!(
        "synthetic level_dat modern={:?} seed={:?} legacy_seed={:?} spawn_chunk={:?}",
        modern.version_name, modern.seed, legacy.seed, modern.spawn_chunk()
    );
}

#[test]
fn level_dat_rejects_garbage_and_truncated() {
    assert!(LevelDat::from_gzip_bytes(&[]).is_err(), "empty");
    assert!(LevelDat::from_gzip_bytes(&[0xff, 0x00, 0x01, 0x02]).is_err(), "garbage");
    assert!(LevelDat::from_gzip_bytes(b"not nbt at all........").is_err(), "text");
    let gz = gzip(&encode_nbt(&modern_level_dat()));
    let truncated = &gz[..gz.len() / 2];
    assert!(LevelDat::from_gzip_bytes(truncated).is_err(), "truncated gzip");
    let raw = encode_nbt(&modern_level_dat());
    let truncated_raw = &raw[..raw.len() / 2];
    assert!(LevelDat::from_gzip_bytes(truncated_raw).is_err(), "truncated raw");
    // Wrong root tag / missing Data compound fail closed.
    let no_data = NbtRoot {
        name: String::new(),
        value: NbtCompound::new(),
    };
    assert!(LevelDat::from_gzip_bytes(&gzip(&encode_nbt(&no_data))).is_err(), "no Data");
    assert!(
        LevelDat::read_from_file(Path::new("/nonexistent-mchyper/level.dat")).is_err(),
        "missing file"
    );
}

fn palette_list(names: &[&str]) -> NbtTag {
    NbtTag::List(NbtList::new(
        10,
        names
            .iter()
            .map(|name| {
                compound(vec![("Name", NbtTag::String((*name).to_string()))])
            })
            .collect(),
    ))
}

fn modern_root(x: i32, z: i32, block: &str, non_air: usize) -> NbtRoot {
    let mut indices = [0u16; SECTION_VOLUME];
    for slot in indices.iter_mut().take(non_air) {
        *slot = 1;
    }
    let packed = pack_section_indices(&indices, 4);
    let block_states = compound(vec![
        ("palette", palette_list(&["minecraft:air", block])),
        ("data", NbtTag::LongArray(packed)),
    ]);
    let section = compound(vec![
        ("Y", NbtTag::Byte(0)),
        ("block_states", block_states),
    ]);
    NbtRoot {
        name: String::new(),
        value: NbtCompound::from_entries(vec![
            ("DataVersion".to_string(), NbtTag::Int(3953)),
            ("xPos".to_string(), NbtTag::Int(x)),
            ("zPos".to_string(), NbtTag::Int(z)),
            (
                "sections".to_string(),
                NbtTag::List(NbtList::new(10, vec![section])),
            ),
        ]),
    }
}

fn write_region(region_dir: &Path, rx: i32, rz: i32, chunks: &[(i32, i32, NbtRoot)]) {
    std::fs::create_dir_all(region_dir).expect("create region dir");
    let mut region = RegionFile::new();
    for (x, z, root) in chunks {
        let local_x = x.rem_euclid(32) as usize;
        let local_z = z.rem_euclid(32) as usize;
        let index = local_x + 32 * local_z;
        region.chunks[index] = Some(RegionChunk {
            index,
            timestamp: 1_700_000_000,
            compression: COMPRESSION_ZLIB,
            root: root.clone(),
        });
        region.timestamps[index] = 1_700_000_000;
    }
    let path = region_dir.join(format!("r.{rx}.{rz}.mca"));
    std::fs::write(&path, region.to_bytes().expect("encode region")).expect("write region");
}

#[test]
fn synthetic_spawn_window_loads_exact_radius1_chunks() {
    let tmp = temp_dir("window");
    let world = tmp.0.join("world");
    std::fs::create_dir_all(&world).expect("world dir");
    std::fs::write(
        world.join("level.dat"),
        gzip(&encode_nbt(&modern_level_dat())),
    )
    .expect("write level.dat");
    // Spawn (48,64,-32) -> chunk (3,-2), region r.0.-1.
    write_region(
        &world.join("region"),
        0,
        -1,
        &[
            (2, -3, modern_root(2, -3, "minecraft:stone", 7)),
            (3, -2, modern_root(3, -2, "minecraft:dirt", 11)),
            (4, -1, modern_root(4, -1, "minecraft:gravel", 13)),
            // In region file but outside the radius-1 window.
            (10, -2, modern_root(10, -2, "minecraft:sand", 99)),
        ],
    );
    // Non-intersecting region: must not contribute chunks.
    write_region(
        &world.join("region"),
        1,
        -1,
        &[(32, -2, modern_root(32, -2, "minecraft:stone", 42))],
    );

    let level = LevelDat::read_from_file(&world.join("level.dat")).expect("read level");
    assert_eq!(level.spawn_chunk(), ChunkPos::new(3, -2));
    let region_before = std::fs::read(world.join("region").join("r.0.-1.mca")).expect("read mca");
    let window = load_spawn_chunk_window(&world, level.spawn_chunk(), 1).expect("load window");
    let positions: Vec<ChunkPos> = window.iter().map(|chunk| chunk.pos).collect();
    assert_eq!(
        positions,
        [ChunkPos::new(2, -3), ChunkPos::new(3, -2), ChunkPos::new(4, -1)],
        "exact radius-1 window, sorted"
    );
    let non_air: Vec<u16> = window
        .iter()
        .map(|chunk| chunk.sections.iter().map(|s| s.non_air_count).sum::<u16>())
        .collect();
    assert_eq!(non_air, [7, 11, 13], "decoded blocks prove in-window chunks");
    assert_eq!(window[1].sections[0].palette[1].name, "minecraft:dirt");
    let region_after = std::fs::read(world.join("region").join("r.0.-1.mca")).expect("read mca");
    assert_eq!(region_before, region_after, "window load must be read-only");
    println!(
        "synthetic spawn window: center={:?} chunks={} non_air={:?}",
        level.spawn_chunk(),
        window.len(),
        non_air
    );

    // Radius 0 loads only the spawn chunk itself.
    let single = load_spawn_chunk_window(&world, level.spawn_chunk(), 0).expect("radius 0");
    assert_eq!(single.len(), 1);
    assert_eq!(single[0].pos, ChunkPos::new(3, -2));
}

const REAL_WORLDS_ROOT: &str = concat!(env!("HOME"), "/.mmt/mc-hyper/worlds");
const FINGERPRINT_ROOT: &str = concat!(env!("HOME"), "/.mmt/packs/fingerprint-worlds");

fn sorted_entries(root: &Path) -> Vec<PathBuf> {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(root)
        .map(|read| read.flatten().map(|entry| entry.path()).filter(|p| p.is_dir()).collect())
        .unwrap_or_default();
    entries.sort();
    entries
}

fn level_dir_of(entry: &Path) -> Option<PathBuf> {
    let nested = entry.join("world");
    if nested.join("level.dat").is_file() {
        Some(nested)
    } else if entry.join("level.dat").is_file() {
        Some(entry.to_path_buf())
    } else {
        None
    }
}

#[test]
fn real_level_dat_and_spawn_windows_when_present() {
    let mut roots_present = 0usize;
    let mut audited = 0usize;
    // (root, name-prefix filter applied only to the mc-hyper worlds root)
    let roots: [(&str, &[&str]); 2] = [
        (
            REAL_WORLDS_ROOT,
            &["vanilla-1.21.1", "pack-atm10-8.7", "forge-1.20.1"],
        ),
        (FINGERPRINT_ROOT, &[]),
    ];
    for (root_str, prefixes) in roots {
        let root = Path::new(root_str);
        if !root.is_dir() {
            println!("real_level_dat skipped=absent root={root_str}");
            continue;
        }
        roots_present += 1;
        for entry in sorted_entries(root) {
            let entry_name = entry
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            if !prefixes.is_empty()
                && !prefixes.iter().any(|prefix| entry_name.starts_with(prefix))
            {
                continue;
            }
            let Some(level_dir) = level_dir_of(&entry) else {
                println!("real_level_dat skipped=no-level-dat entry={}", entry.display());
                continue;
            };
            let level = LevelDat::read_from_file(&level_dir.join("level.dat"))
                .expect("parse real level.dat");
            let version = level.version_name.clone().unwrap_or_else(|| {
                level
                    .data_version
                    .map_or_else(|| "unknown".to_string(), |v| v.to_string())
            });
            let region_dir = level_dir.join("region");
            let modern_region_dir = level_dir
                .join("dimensions")
                .join("minecraft")
                .join("overworld")
                .join("region");
            let region_dir = if region_dir.is_dir() { region_dir } else { modern_region_dir };
            let populated = std::fs::read_dir(&region_dir).is_ok_and(|mut read| {
                    read.any(|entry| {
                        entry.is_ok_and(|entry| {
                            entry.path().extension().is_some_and(|ext| ext == "mca")
                                && entry.metadata().is_ok_and(|meta| meta.len() > 8192)
                        })
                    })
                });
            let window = load_spawn_chunk_window(&level_dir, level.spawn_chunk(), 2)
                .expect("load real spawn window (0 decode failures)");
            let non_air: u32 = window
                .iter()
                .flat_map(|chunk| chunk.sections.iter())
                .map(|section| u32::from(section.non_air_count))
                .sum();
            println!(
                "real_level_dat={} version={} name={:?} seed={:?} spawn=({},{},{}) window_chunks={} non_air={}",
                level_dir.display(),
                version,
                level.level_name,
                level.seed,
                level.spawn_x,
                level.spawn_y,
                level.spawn_z,
                window.len(),
                non_air
            );
            audited += 1;
            if populated {
                assert!(
                    !window.is_empty() && non_air > 0,
                    "populated world {} spawn window empty/non-air=0 (spawn chunk {:?})",
                    level_dir.display(),
                    level.spawn_chunk()
                );
                for chunk in &window {
                    assert!(
                        (level.spawn_chunk().x - 2..=level.spawn_chunk().x + 2)
                            .contains(&chunk.pos.x)
                            && (level.spawn_chunk().z - 2..=level.spawn_chunk().z + 2)
                                .contains(&chunk.pos.z),
                        "chunk {:?} outside spawn window",
                        chunk.pos
                    );
                }
            }
        }
    }
    if roots_present > 0 {
        assert!(audited > 0, "real worlds roots present but none audited");
    }
    println!("real level_dat worlds audited={audited}");
}
