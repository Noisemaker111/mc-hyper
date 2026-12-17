//! Wire compliance and registry-id accuracy for Vanilla 1.21.1 gameplay
//! tag builders (`UpdateTagsS2C`). Every tag asserted here is resolved from
//! full `minecraft:` names; exact numeric ids are verified against the
//! 1.21.1 block/item/fluid registry layout, and negative controls prove that
//! unresolved or duplicate lookups never fabricate or duplicate ids.

use std::cell::RefCell;

use mchyper_proto::ProtoError;
use mchyper_proto::packets::Packet;
use mchyper_proto::vanilla_1_21_1::{
    TagEntry, UpdateTagsS2C, vanilla_1_21_1_core_gameplay_tags, vanilla_1_21_1_gameplay_tags_with,
};

const BLOCK_TAG_NAMES: &[&str] = &[
    "minecraft:mineable/pickaxe",
    "minecraft:mineable/axe",
    "minecraft:mineable/shovel",
    "minecraft:needs_stone_tool",
    "minecraft:needs_iron_tool",
    "minecraft:planks",
    "minecraft:logs",
    "minecraft:dirt",
    "minecraft:sand",
    "minecraft:climbable",
    "minecraft:infiniburn_overworld",
];

const ITEM_TAG_NAMES: &[&str] = &[
    "minecraft:planks",
    "minecraft:logs",
    "minecraft:coals",
    "minecraft:stone_tool_materials",
    "minecraft:pickaxes",
    "minecraft:axes",
    "minecraft:shovels",
    "minecraft:swords",
];

fn registries(packet: &UpdateTagsS2C) -> Vec<(&str, &[TagEntry])> {
    packet
        .registries
        .iter()
        .map(|(registry, tags)| (registry.as_str(), tags.as_slice()))
        .collect()
}

fn tag<'a>(tags: &'a [TagEntry], name: &str) -> &'a TagEntry {
    tags.iter()
        .find(|entry| entry.name == name)
        .unwrap_or_else(|| panic!("missing tag {name}"))
}

fn tag_ids(packet: &UpdateTagsS2C, registry: &str, name: &str) -> Vec<i32> {
    let regs = registries(packet);
    let (_, tags) = regs
        .iter()
        .find(|(reg, _)| *reg == registry)
        .unwrap_or_else(|| panic!("missing registry {registry}"));
    tag(tags, name).ids.clone()
}

fn assert_wire_roundtrip(packet: &UpdateTagsS2C) {
    let encoded = packet.encode();
    assert!(!encoded.is_empty(), "non-empty input must encode non-empty");
    assert_eq!(
        UpdateTagsS2C::decode(&encoded).expect("decode own encoding"),
        *packet
    );

    let mut trailing = encoded.clone();
    trailing.push(0x00);
    assert_eq!(
        UpdateTagsS2C::decode(&trailing),
        Err(ProtoError::TrailingBytes)
    );

    let mut truncated = encoded;
    truncated.pop();
    assert!(
        UpdateTagsS2C::decode(&truncated).is_err(),
        "dropping the last byte must be rejected"
    );
    assert!(
        UpdateTagsS2C::decode(&[]).is_err(),
        "empty payload must be rejected"
    );
}

#[test]
fn core_gameplay_tags_roundtrip_and_registry_shape() {
    let packet = vanilla_1_21_1_core_gameplay_tags();
    let encoded = packet.encode();
    assert!(
        encoded.len() > 512,
        "rich tag packet should be substantive, got {} bytes",
        encoded.len()
    );
    assert_eq!(
        UpdateTagsS2C::decode(&encoded).expect("decode core gameplay tags"),
        packet
    );
    assert_wire_roundtrip(&packet);

    let regs = registries(&packet);
    let names: Vec<&str> = regs.iter().map(|(registry, _)| *registry).collect();
    assert_eq!(
        names,
        vec!["minecraft:block", "minecraft:item", "minecraft:fluid"]
    );

    let block_names: Vec<&str> = regs[0].1.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(block_names, BLOCK_TAG_NAMES);
    let item_names: Vec<&str> = regs[1].1.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(item_names, ITEM_TAG_NAMES);

    let expected_sizes = [
        ("minecraft:mineable/pickaxe", 65),
        ("minecraft:mineable/axe", 76),
        ("minecraft:mineable/shovel", 19),
        ("minecraft:needs_stone_tool", 9),
        ("minecraft:needs_iron_tool", 12),
        ("minecraft:planks", 12),
        ("minecraft:logs", 44),
        ("minecraft:dirt", 9),
        ("minecraft:sand", 3),
        ("minecraft:climbable", 9),
        ("minecraft:infiniburn_overworld", 2),
    ];
    for (name, expected) in expected_sizes {
        let ids = tag_ids(&packet, "minecraft:block", name);
        assert!(!ids.is_empty(), "block tag {name} must have resolved ids");
        assert_eq!(ids.len(), expected, "block tag {name} member count");
    }
    let expected_item_sizes = [
        ("minecraft:planks", 12),
        ("minecraft:logs", 44),
        ("minecraft:coals", 2),
        ("minecraft:stone_tool_materials", 3),
        ("minecraft:pickaxes", 6),
        ("minecraft:axes", 6),
        ("minecraft:shovels", 6),
        ("minecraft:swords", 6),
    ];
    for (name, expected) in expected_item_sizes {
        let ids = tag_ids(&packet, "minecraft:item", name);
        assert!(!ids.is_empty(), "item tag {name} must have resolved ids");
        assert_eq!(ids.len(), expected, "item tag {name} member count");
    }
}

#[test]
fn core_block_tag_ids_match_1_21_1_registry() {
    let packet = vanilla_1_21_1_core_gameplay_tags();

    let pickaxe = tag_ids(&packet, "minecraft:block", "minecraft:mineable/pickaxe");
    for id in [
        1,    // stone
        2,    // granite
        3,    // polished_granite
        4,    // diorite
        5,    // polished_diorite
        6,    // andesite
        7,    // polished_andesite
        12,   // cobblestone
        39,   // gold_ore
        41,   // iron_ore
        43,   // coal_ore
        95,   // lapis_ore
        1023, // deepslate
        1024, // cobbled_deepslate
        179,  // diamond_ore
        242,  // redstone_ore
        185,  // furnace
        164,  // iron_block
        170,  // obsidian
        936,  // copper_ore
    ] {
        assert!(pickaxe.contains(&id), "pickaxe missing block id {id}");
    }
    assert!(!pickaxe.contains(&8), "grass_block is shovel, not pickaxe");

    let axe = tag_ids(&packet, "minecraft:block", "minecraft:mineable/axe");
    for id in [
        46,  // oak_log
        47,  // spruce_log
        48,  // birch_log
        13,  // oak_planks
        14,  // spruce_planks
        15,  // birch_planks
        182, // crafting_table
        177, // chest
        774, // barrel
        789, // warped_stem
        798, // crimson_stem
    ] {
        assert!(axe.contains(&id), "axe missing block id {id}");
    }

    let shovel = tag_ids(&packet, "minecraft:block", "minecraft:mineable/shovel");
    for id in [
        8,   // grass_block
        9,   // dirt
        10,  // coarse_dirt
        34,  // sand
        37,  // gravel
        251, // clay
        249, // snow_block
        256, // soul_sand
    ] {
        assert!(shovel.contains(&id), "shovel missing block id {id}");
    }

    assert_eq!(
        tag_ids(&packet, "minecraft:block", "minecraft:needs_stone_tool"),
        vec![41, 42, 164, 1045, 936, 937, 1046, 95, 96]
    );
    assert_eq!(
        tag_ids(&packet, "minecraft:block", "minecraft:needs_iron_tool"),
        vec![39, 40, 163, 1047, 179, 180, 181, 342, 343, 347, 242, 243]
    );
    assert_eq!(
        tag_ids(&packet, "minecraft:block", "minecraft:planks"),
        vec![13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 810, 811]
    );

    let logs = tag_ids(&packet, "minecraft:block", "minecraft:logs");
    assert_eq!(logs.len(), 44);
    for id in [
        46,  // oak_log
        53,  // mangrove_log
        54,  // mangrove_roots
        56,  // bamboo_block
        63,  // stripped_oak_log
        65,  // stripped_bamboo_block
        74,  // stripped_oak_wood
        81,  // stripped_mangrove_wood
        789, // warped_stem
        792, // stripped_warped_hyphae
        798, // crimson_stem
        801, // stripped_crimson_hyphae
    ] {
        assert!(logs.contains(&id), "logs missing block id {id}");
    }
    assert!(!logs.contains(&8), "grass_block must not be in logs");

    assert_eq!(
        tag_ids(&packet, "minecraft:block", "minecraft:dirt"),
        vec![8, 9, 10, 11, 1021, 1022, 323, 1016, 55]
    );
    assert_eq!(
        tag_ids(&packet, "minecraft:block", "minecraft:sand"),
        vec![34, 36, 35]
    );
    assert_eq!(
        tag_ids(&packet, "minecraft:block", "minecraft:climbable"),
        vec![196, 317, 772, 805, 806, 807, 808, 1009, 1010]
    );
    assert_eq!(
        tag_ids(&packet, "minecraft:block", "minecraft:infiniburn_overworld"),
        vec![255, 607]
    );
}

#[test]
fn core_item_tag_ids_match_1_21_1_registry() {
    let packet = vanilla_1_21_1_core_gameplay_tags();

    assert_eq!(
        tag_ids(&packet, "minecraft:item", "minecraft:planks"),
        vec![36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47]
    );
    assert_eq!(
        tag_ids(&packet, "minecraft:item", "minecraft:logs"),
        (132..=175).collect::<Vec<i32>>()
    );
    assert_eq!(
        tag_ids(&packet, "minecraft:item", "minecraft:coals"),
        vec![803, 804]
    );
    assert_eq!(
        tag_ids(&packet, "minecraft:item", "minecraft:stone_tool_materials"),
        vec![35, 9, 1228]
    );
    assert_eq!(
        tag_ids(&packet, "minecraft:item", "minecraft:pickaxes"),
        vec![820, 825, 830, 835, 840, 845]
    );
    assert_eq!(
        tag_ids(&packet, "minecraft:item", "minecraft:axes"),
        vec![821, 826, 831, 836, 841, 846]
    );
    assert_eq!(
        tag_ids(&packet, "minecraft:item", "minecraft:shovels"),
        vec![819, 824, 829, 834, 839, 844]
    );
    assert_eq!(
        tag_ids(&packet, "minecraft:item", "minecraft:swords"),
        vec![818, 823, 828, 833, 838, 843]
    );
}

#[test]
fn core_fluid_tags_preserve_exact_water_and_lava_ids() {
    let packet = vanilla_1_21_1_core_gameplay_tags();
    let regs = registries(&packet);
    let (_, fluids) = regs
        .iter()
        .find(|(registry, _)| *registry == "minecraft:fluid")
        .expect("missing minecraft:fluid registry");
    assert_eq!(fluids.len(), 2);
    assert_eq!(
        tag(fluids, "minecraft:water"),
        &TagEntry {
            name: "minecraft:water".to_owned(),
            ids: vec![1, 2],
        }
    );
    assert_eq!(
        tag(fluids, "minecraft:lava"),
        &TagEntry {
            name: "minecraft:lava".to_owned(),
            ids: vec![3, 4],
        }
    );
}

#[test]
fn gameplay_tags_with_resolves_closures_and_passes_full_names() {
    let block_seen = RefCell::new(Vec::new());
    let item_seen = RefCell::new(Vec::new());
    let packet = vanilla_1_21_1_gameplay_tags_with(
        |name| {
            assert!(name.starts_with("minecraft:"), "block lookup got {name}");
            block_seen.borrow_mut().push(name.to_owned());
            (name == "minecraft:stone").then_some(1)
        },
        |name| {
            assert!(name.starts_with("minecraft:"), "item lookup got {name}");
            item_seen.borrow_mut().push(name.to_owned());
            (name == "minecraft:coal").then_some(803)
        },
    );

    let block_names: Vec<&str> = packet.registries[0]
        .1
        .iter()
        .map(|t| t.name.as_str())
        .collect();
    assert_eq!(block_names, vec!["minecraft:mineable/pickaxe"]);
    assert_eq!(packet.registries[0].1[0].ids, vec![1]);

    let item_names: Vec<&str> = packet.registries[1]
        .1
        .iter()
        .map(|t| t.name.as_str())
        .collect();
    assert_eq!(item_names, vec!["minecraft:coals"]);
    assert_eq!(packet.registries[1].1[0].ids, vec![803]);

    // Fluid tags are always emitted with exact ids even when closures resolve little.
    let fluid_names: Vec<&str> = packet.registries[2]
        .1
        .iter()
        .map(|t| t.name.as_str())
        .collect();
    assert_eq!(fluid_names, vec!["minecraft:water", "minecraft:lava"]);
    assert_eq!(packet.registries[2].1[0].ids, vec![1, 2]);
    assert_eq!(packet.registries[2].1[1].ids, vec![3, 4]);

    assert!(
        block_seen
            .borrow()
            .contains(&"minecraft:oak_log".to_owned()),
        "block closure must be queried with full member names"
    );
    assert!(
        item_seen
            .borrow()
            .contains(&"minecraft:charcoal".to_owned()),
        "item closure must be queried with full member names"
    );
    assert_wire_roundtrip(&packet);
}

#[test]
fn gameplay_tags_with_never_fabricates_ids_for_unresolved_names() {
    let packet = vanilla_1_21_1_gameplay_tags_with(|_| None, |_| None);

    let regs = registries(&packet);
    assert_eq!(
        regs.iter()
            .map(|(registry, _)| *registry)
            .collect::<Vec<_>>(),
        vec!["minecraft:block", "minecraft:item", "minecraft:fluid"]
    );
    assert!(
        regs[0].1.is_empty(),
        "no block ids may be fabricated when lookup returns None"
    );
    assert!(
        regs[1].1.is_empty(),
        "no item ids may be fabricated when lookup returns None"
    );
    assert_eq!(regs[2].1.len(), 2, "fluid tags stay exact");
    assert_eq!(regs[2].1[0].ids, vec![1, 2]);
    assert_eq!(regs[2].1[1].ids, vec![3, 4]);
    assert_wire_roundtrip(&packet);
}

#[test]
fn gameplay_tags_with_drops_only_the_unresolved_member() {
    // Simulate a registry that knows every core block except stone (id 0 must
    // never be used as a fallback for "minecraft:stone").
    let packet = vanilla_1_21_1_gameplay_tags_with(
        |name| match name {
            "minecraft:stone" => None,
            "minecraft:granite" => Some(2),
            _ => None,
        },
        |_| None,
    );

    assert_eq!(
        tag_ids(&packet, "minecraft:block", "minecraft:mineable/pickaxe"),
        vec![2],
        "unresolved stone must be omitted, not mapped to air/0"
    );
    assert_eq!(
        tag(&packet.registries[0].1, "minecraft:mineable/pickaxe")
            .ids
            .len(),
        1
    );
}

#[test]
fn gameplay_tags_with_deduplicates_repeated_lookup_ids() {
    let packet = vanilla_1_21_1_gameplay_tags_with(|_| Some(7), |_| Some(4));

    let block_tags = &packet.registries[0].1;
    assert_eq!(block_tags.len(), BLOCK_TAG_NAMES.len());
    for entry in block_tags {
        assert_eq!(
            entry.ids,
            vec![7],
            "block tag {} must deduplicate repeated ids",
            entry.name
        );
    }
    let item_tags = &packet.registries[1].1;
    assert_eq!(item_tags.len(), ITEM_TAG_NAMES.len());
    for entry in item_tags {
        assert_eq!(
            entry.ids,
            vec![4],
            "item tag {} must deduplicate repeated ids",
            entry.name
        );
    }
    assert_wire_roundtrip(&packet);
}

#[test]
fn update_tags_wire_rejects_malformed_negative_counts() {
    // VarInt -1 as the registry count: must be rejected, never treated as 0.
    assert!(UpdateTagsS2C::decode(&[0xFF, 0xFF, 0xFF, 0xFF, 0x0F]).is_err());

    // Well-formed empty registries list still round-trips through the wire.
    let empty = UpdateTagsS2C::default();
    let encoded = empty.encode();
    assert_eq!(
        UpdateTagsS2C::decode(&encoded).expect("decode empty"),
        empty
    );
    assert!(UpdateTagsS2C::decode(&[]).is_err());
}
