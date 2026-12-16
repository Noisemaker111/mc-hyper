//! Pure-Rust `playerdata/<uuid>.dat` round-trip & zero-modded-tag-loss proofs:
//! 1. Modern 1.21.1 modded player save: nested `components`, EnderChest, custom
//!    dimension `"custom_ns:mining_dim"`, `neoforge:attachments`, `ForgeData`,
//!    `abilities`, `recipeBook` -> mutate `pos`, `health`, add/move inventory
//!    item -> `save_atomic` -> reload -> assert updated fields match, item
//!    conservation holds, and all untouched modded/vanilla compounds and item
//!    `components` are 100% bit-identical (`unexpected_diffs == 0`).
//! 2. Legacy 1.12.2 player save (`Dimension: Int(-1)` -> `"minecraft:the_nether"`,
//!    `Count: Byte(32)` + `tag` compound) + raw uncompressed `0x0A` NBT load.
//! 3. `discover_playerdata_files` deterministic sorting (ignoring `.dat_old`).
//! 4. Negative controls: truncated GZip, garbage bytes, missing root compound,
//!    and malformed `Pos` fail closed without panicking.

use std::io::Write as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

use flate2::Compression;
use flate2::write::GzEncoder;
use mchyper_world::nbt::{
    NbtCompound, NbtList, NbtRoot, NbtTag, diff_compound_nbt, diff_nbt, encode_nbt,
};
use mchyper_world::playerdata::{
    PlayerDataError, PlayerItemStack, PlayerSave, discover_playerdata_files,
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
        "mchyper-playerdata-{tag}-{}-{nanos}-{unique}",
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

fn gzip_bytes(raw: &[u8]) -> Vec<u8> {
    let mut enc = GzEncoder::new(Vec::new(), Compression::default());
    enc.write_all(raw).expect("gzip write");
    enc.finish().expect("gzip finish")
}

fn modern_1_21_1_player_root() -> NbtRoot {
    let mut root = NbtCompound::new();
    root.insert("DataVersion", NbtTag::Int(3953));
    root.insert(
        "UUID",
        NbtTag::IntArray(vec![0x1122_3344, 0x5566_7788, -0x1122_3344, -0x5566_7788]),
    );
    root.insert(
        "Pos",
        NbtTag::List(NbtList::new(
            6,
            vec![
                NbtTag::Double(128.5),
                NbtTag::Double(71.0),
                NbtTag::Double(-442.25),
            ],
        )),
    );
    root.insert(
        "Rotation",
        NbtTag::List(NbtList::new(
            5,
            vec![NbtTag::Float(90.5), NbtTag::Float(-12.25)],
        )),
    );
    root.insert(
        "Dimension",
        NbtTag::String("custom_ns:mining_dim".to_string()),
    );
    root.insert("playerGameType", NbtTag::Int(0));
    root.insert("Health", NbtTag::Float(18.5));
    root.insert("foodLevel", NbtTag::Int(17));
    root.insert("XpLevel", NbtTag::Int(42));
    root.insert("XpP", NbtTag::Float(0.625));
    root.insert("SelectedItemSlot", NbtTag::Int(2));

    let meka_tool = compound(vec![
        ("Slot", NbtTag::Byte(0)),
        ("id", NbtTag::String("mekanism:meka_tool".to_string())),
        ("count", NbtTag::Int(1)),
        (
            "components",
            compound(vec![
                (
                    "mekanism:energy",
                    compound(vec![
                        ("stored", NbtTag::Long(12_800_000)),
                        ("nan_bits", NbtTag::Double(f64::from_bits(0x7FF8_0000_0000_1234))),
                    ]),
                ),
                (
                    "minecraft:enchantments",
                    compound(vec![(
                        "levels",
                        compound(vec![
                            ("minecraft:efficiency", NbtTag::Int(5)),
                            ("minecraft:fortune", NbtTag::Int(3)),
                        ]),
                    )]),
                ),
                (
                    "minecraft:custom_name",
                    NbtTag::String("{\"text\":\"Hyper Drill\"}".to_string()),
                ),
            ]),
        ),
    ]);

    let cable_stack = compound(vec![
        ("Slot", NbtTag::Byte(2)),
        (
            "id",
            NbtTag::String("mekanism:ultimate_universal_cable".to_string()),
        ),
        ("count", NbtTag::Int(64)),
        (
            "components",
            compound(vec![(
                "minecraft:custom_data",
                compound(vec![("redstone_mode", NbtTag::Byte(2))]),
            )]),
        ),
    ]);

    root.insert(
        "Inventory",
        NbtTag::List(NbtList::new(10, vec![meka_tool, cable_stack])),
    );

    let ender_cell = compound(vec![
        ("Slot", NbtTag::Byte(4)),
        ("id", NbtTag::String("ae2:portable_item_cell_16k".to_string())),
        ("count", NbtTag::Int(1)),
        (
            "components",
            compound(vec![(
                "ae2:stored_items",
                NbtTag::List(NbtList::new(
                    10,
                    vec![compound(vec![
                        ("id", NbtTag::String("minecraft:netherite_ingot".to_string())),
                        ("amt", NbtTag::Long(512)),
                    ])],
                )),
            )]),
        ),
    ]);
    root.insert(
        "EnderItems",
        NbtTag::List(NbtList::new(10, vec![ender_cell])),
    );

    root.insert(
        "abilities",
        compound(vec![
            ("flying", NbtTag::Byte(1)),
            ("mayfly", NbtTag::Byte(1)),
            ("flySpeed", NbtTag::Float(0.05)),
            ("walkSpeed", NbtTag::Float(0.1)),
        ]),
    );
    root.insert(
        "recipeBook",
        compound(vec![
            (
                "recipes",
                NbtTag::List(NbtList::new(
                    8,
                    vec![NbtTag::String("mekanism:meka_tool".to_string())],
                )),
            ),
            ("isGuiOpen", NbtTag::Byte(0)),
        ]),
    );
    root.insert(
        "ForgeData",
        compound(vec![
            ("ftbquests_stage", NbtTag::String("tier_3".to_string())),
            ("CustomFlags", NbtTag::LongArray(vec![0x0102_0304_0506_0708, -99])),
        ]),
    );
    root.insert(
        "neoforge:attachments",
        compound(vec![
            (
                "ars_nouveau:player_mana",
                compound(vec![
                    ("current_mana", NbtTag::Double(775.5)),
                    ("max_mana", NbtTag::Int(1000)),
                    ("glyphs", NbtTag::ByteArray(vec![1, 4, 9, 16])),
                ]),
            ),
            (
                "curios:inventory",
                compound(vec![("slots", NbtTag::Int(8))]),
            ),
        ]),
    );

    NbtRoot {
        name: String::new(),
        value: root,
    }
}

#[test]
fn modern_1_21_1_playerdata_roundtrip_and_cow_preserves_all_modded_tags() {
    let tmp = temp_dir("modern");
    let world_dir = tmp.0.join("world");
    let playerdata_dir = world_dir.join("playerdata");
    std::fs::create_dir_all(&playerdata_dir).expect("mkdir playerdata");

    let uuid_a = "11111111-2222-3333-4444-555555555555";
    let uuid_b = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";
    let path_a = playerdata_dir.join(format!("{uuid_a}.dat"));
    let path_b = playerdata_dir.join(format!("{uuid_b}.dat"));
    let backup_old = playerdata_dir.join(format!("{uuid_a}.dat_old"));

    let orig_root = modern_1_21_1_player_root();
    let orig_gzip = gzip_bytes(&encode_nbt(&orig_root));
    std::fs::write(&path_b, &orig_gzip).expect("write b");
    std::fs::write(&path_a, &orig_gzip).expect("write a");
    std::fs::write(&backup_old, &orig_gzip).expect("write dat_old");

    let discovered = discover_playerdata_files(&world_dir).expect("discover");
    assert_eq!(discovered, vec![path_a.clone(), path_b.clone()]);

    let mut save = PlayerSave::read_from_file(&path_a).expect("read playerdata");
    assert_eq!(save.pos, [128.5, 71.0, -442.25]);
    assert_eq!(save.rotation, [90.5, -12.25]);
    assert_eq!(save.dimension, "custom_ns:mining_dim");
    assert_eq!(save.game_type, 0);
    assert_eq!(save.health, 18.5);
    assert_eq!(save.food_level, 17);
    assert_eq!(save.xp_level, 42);
    assert_eq!(save.xp_progress, 0.625);
    assert_eq!(save.selected_item_slot, 2);
    assert_eq!(save.inventory.len(), 2);
    assert_eq!(save.ender_items.len(), 1);
    assert_eq!(save.total_inventory_items(), 65);

    let untouched_meka_before = save.inventory[0].clone();
    let untouched_ender_before = save.ender_items[0].clone();

    // Mutate pos, health, move cable stack from slot 2 -> slot 7, and add a new modded item.
    save.pos = [512.75, 120.0, 999.125];
    save.health = 20.0;
    save.inventory[1].slot = 7;
    save.inventory.push(PlayerItemStack {
        slot: 8,
        id: "ae2:fluix_crystal".to_string(),
        count: 16,
        extra_tags: vec![(
            "components".to_string(),
            compound(vec![(
                "minecraft:custom_data",
                compound(vec![("grown", NbtTag::Byte(1))]),
            )]),
        )],
    });
    assert_eq!(save.total_inventory_items(), 81);

    save.save_atomic(&path_a).expect("save_atomic");

    // Verify no leftover .tmp files exist.
    let leftover_tmp: Vec<_> = std::fs::read_dir(&playerdata_dir)
        .expect("read dir")
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
        .collect();
    assert!(leftover_tmp.is_empty(), "leftover tmp: {leftover_tmp:?}");

    let reloaded = PlayerSave::read_from_file(&path_a).expect("reload saved playerdata");
    assert_eq!(reloaded.pos, [512.75, 120.0, 999.125]);
    assert_eq!(reloaded.health, 20.0);
    assert_eq!(reloaded.dimension, "custom_ns:mining_dim");
    assert_eq!(reloaded.total_inventory_items(), 81);
    assert_eq!(reloaded.inventory.len(), 3);
    assert_eq!(reloaded.inventory[0], untouched_meka_before);
    assert_eq!(reloaded.inventory[1].slot, 7);
    assert_eq!(reloaded.inventory[1].count, 64);
    assert_eq!(reloaded.inventory[2].id, "ae2:fluix_crystal");
    assert_eq!(reloaded.inventory[2].count, 16);
    assert_eq!(reloaded.ender_items, vec![untouched_ender_before]);

    // Check 100% bit-identical preservation of all untouched modded/vanilla compounds and components.
    let mut unexpected_diffs = Vec::new();
    for untouched_key in [
        "DataVersion",
        "UUID",
        "abilities",
        "recipeBook",
        "ForgeData",
        "neoforge:attachments",
        "EnderItems",
    ] {
        match (
            orig_root.get(untouched_key),
            reloaded.raw_root.get(untouched_key),
        ) {
            (Some(exp), Some(act)) => {
                if let Some(d) = diff_nbt(exp, act, untouched_key) {
                    unexpected_diffs.push(d.to_string());
                }
            }
            _ => unexpected_diffs.push(format!("missing key {untouched_key}")),
        }
    }
    if let Some(d) = diff_nbt(
        &untouched_meka_before.extra_tags[0].1,
        &reloaded.inventory[0].extra_tags[0].1,
        "Inventory[0].components",
    ) {
        unexpected_diffs.push(d.to_string());
    }
    assert!(
        unexpected_diffs.is_empty(),
        "unexpected_diffs={unexpected_diffs:?}"
    );
    println!(
        "modern_playerdata_roundtrip: inv_items={} ender_items={} unexpected_diffs=0",
        reloaded.total_inventory_items(),
        reloaded.ender_items.len()
    );
}

#[test]
fn legacy_1_12_2_playerdata_roundtrip_and_uncompressed_nbt() {
    let mut root = NbtCompound::new();
    root.insert("DataVersion", NbtTag::Int(1343));
    root.insert(
        "Pos",
        NbtTag::List(NbtList::new(
            6,
            vec![
                NbtTag::Double(-64.5),
                NbtTag::Double(48.0),
                NbtTag::Double(312.25),
            ],
        )),
    );
    root.insert(
        "Rotation",
        NbtTag::List(NbtList::new(5, vec![NbtTag::Float(180.0), NbtTag::Float(0.0)])),
    );
    root.insert("Dimension", NbtTag::Int(-1));
    root.insert("playerGameType", NbtTag::Int(0));
    root.insert("Health", NbtTag::Float(14.0));
    root.insert("foodLevel", NbtTag::Int(19));
    root.insert("XpLevel", NbtTag::Int(12));
    root.insert("XpP", NbtTag::Float(0.25));
    root.insert("SelectedItemSlot", NbtTag::Int(0));

    let legacy_pick = compound(vec![
        ("Slot", NbtTag::Byte(0)),
        ("id", NbtTag::String("tconstruct:pickaxe".to_string())),
        ("Count", NbtTag::Byte(32)),
        ("Damage", NbtTag::Short(7)),
        (
            "tag",
            compound(vec![
                (
                    "TinkerData",
                    compound(vec![
                        (
                            "Materials",
                            NbtTag::List(NbtList::new(
                                8,
                                vec![NbtTag::String("cobalt".to_string())],
                            )),
                        ),
                        ("Modifiers", NbtTag::Int(3)),
                    ]),
                ),
                ("Unbreakable", NbtTag::Byte(1)),
            ]),
        ),
    ]);
    root.insert(
        "Inventory",
        NbtTag::List(NbtList::new(10, vec![legacy_pick])),
    );
    root.insert("EnderItems", NbtTag::List(NbtList::empty(10)));
    root.insert(
        "ForgeData",
        compound(vec![("thaumcraft_warp", NbtTag::Int(15))]),
    );

    let orig_root = NbtRoot {
        name: String::new(),
        value: root,
    };

    // Also verify raw uncompressed 0x0A NBT loading works directly.
    let raw_nbt = encode_nbt(&orig_root);
    let mut save = PlayerSave::from_gzip_bytes(&raw_nbt).expect("decode uncompressed 0x0A NBT");
    assert_eq!(save.dimension, "minecraft:the_nether");
    assert_eq!(save.inventory.len(), 1);
    assert_eq!(save.inventory[0].id, "tconstruct:pickaxe");
    assert_eq!(save.inventory[0].count, 32);
    assert_eq!(save.total_inventory_items(), 32);

    save.health = 20.0;
    let re_encoded_gz = save
        .apply_to_root_and_encode_gzip()
        .expect("re-encode legacy playerdata");
    let reloaded = PlayerSave::from_gzip_bytes(&re_encoded_gz).expect("reload legacy gzip");
    assert_eq!(reloaded.dimension, "minecraft:the_nether");
    assert_eq!(reloaded.health, 20.0);
    assert_eq!(reloaded.inventory[0].count, 32);
    assert_eq!(
        reloaded.raw_root.get("Dimension"),
        Some(&NbtTag::Int(-1)),
        "legacy Dimension: Int(-1) should remain Int(-1) on disk"
    );
    if let Some(NbtTag::List(inv)) = reloaded.raw_root.get("Inventory")
        && let Some(NbtTag::Compound(item)) = inv.items.first()
    {
        assert_eq!(item.get("Count"), Some(&NbtTag::Byte(32)));
        assert_eq!(item.get("Damage"), Some(&NbtTag::Short(7)));
    } else {
        panic!("missing Inventory[0] after legacy round-trip");
    }
    assert_eq!(
        diff_compound_nbt(
            match orig_root.get("ForgeData") {
                Some(NbtTag::Compound(c)) => c,
                _ => unreachable!(),
            },
            match reloaded.raw_root.get("ForgeData") {
                Some(NbtTag::Compound(c)) => c,
                _ => unreachable!(),
            },
            "ForgeData"
        ),
        None
    );
    println!(
        "legacy_1_12_2_roundtrip: dimension={} count={} unexpected_diffs=0",
        reloaded.dimension, reloaded.inventory[0].count
    );
}

#[test]
fn playerdata_negative_controls_fail_closed_without_panicking() {
    // 1. Empty & garbage bytes.
    assert!(matches!(
        PlayerSave::from_gzip_bytes(&[]),
        Err(PlayerDataError::InvalidHeader)
    ));
    assert!(matches!(
        PlayerSave::from_gzip_bytes(b"corrupt-garbage-playerdata"),
        Err(PlayerDataError::InvalidHeader)
    ));

    // 2. Truncated GZip (both mid-stream and truncated trailer).
    let valid_gz = gzip_bytes(&encode_nbt(&modern_1_21_1_player_root()));
    let mid_truncated = &valid_gz[..valid_gz.len() / 2];
    assert!(matches!(
        PlayerSave::from_gzip_bytes(mid_truncated),
        Err(PlayerDataError::Gzip(_))
    ));
    let trailer_truncated = &valid_gz[..valid_gz.len() - 4];
    assert!(matches!(
        PlayerSave::from_gzip_bytes(trailer_truncated),
        Err(PlayerDataError::Gzip(_))
    ));

    // 3. Missing root compound (both raw non-compound and gzipped non-compound).
    let raw_int_tag = [0x03u8, 0x00, 0x00, 0x00, 0x00, 0x00, 0x2A];
    assert!(PlayerSave::from_gzip_bytes(&raw_int_tag).is_err());
    let gz_int_tag = gzip_bytes(&raw_int_tag);
    assert!(PlayerSave::from_gzip_bytes(&gz_int_tag).is_err());

    // 4. Truncated raw 0x0A NBT.
    assert!(matches!(
        PlayerSave::from_gzip_bytes(&[0x0a, 0x00, 0x00, 0x03]),
        Err(PlayerDataError::Nbt(_))
    ));

    // 5. Malformed Pos list length.
    let mut bad_root = NbtCompound::new();
    bad_root.insert("Pos", NbtTag::List(NbtList::new(6, vec![NbtTag::Double(1.0)])));
    let bad_gz = gzip_bytes(&encode_nbt(&NbtRoot {
        name: String::new(),
        value: bad_root,
    }));
    assert!(matches!(
        PlayerSave::from_gzip_bytes(&bad_gz),
        Err(PlayerDataError::InvalidField { ref field, .. }) if field == "Pos"
    ));

    // 6. Missing world_dir fails cleanly in discover_playerdata_files; empty world_dir returns Ok([]).
    let tmp = temp_dir("neg");
    assert_eq!(
        discover_playerdata_files(&tmp.0).expect("world without playerdata"),
        Vec::<PathBuf>::new()
    );
    assert!(discover_playerdata_files(&tmp.0.join("does_not_exist")).is_err());
}
