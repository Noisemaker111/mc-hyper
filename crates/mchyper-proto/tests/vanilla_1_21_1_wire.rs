//! Known-pack registry proofs for Vanilla Minecraft 1.21.1: the
//! `minecraft:core` `1.21.1` known-pack path sends all 11 official
//! built-in registries with no wire NBT (`has_data = false`), so the
//! unmodified client loads entry data from its own `client.jar`.

use mchyper_proto::packets::Packet;
use mchyper_proto::vanilla_1_21_1::{RegistryDataS2C, full_vanilla_1_21_1_registries_known_pack};

#[test]
fn known_pack_registries_are_complete_and_nbt_free() {
    let registries = full_vanilla_1_21_1_registries_known_pack();
    assert_eq!(registries.len(), 11, "11 official registries");
    let total: usize = registries.iter().map(|registry| registry.entries.len()).sum();
    assert_eq!(total, 313, "313 total vanilla 1.21.1 entries");
    for registry in &registries {
        assert!(
            !registry.entries.is_empty(),
            "registry {} entries",
            registry.registry_id
        );
        for entry in &registry.entries {
            assert!(entry.id.starts_with("minecraft:"), "{}", entry.id);
            assert!(entry.nbt_data.is_none(), "{} carries no NBT", entry.id);
        }
    }
    let dimension_types = registries
        .iter()
        .find(|registry| registry.registry_id == "minecraft:dimension_type")
        .expect("dimension_type registry");
    assert_eq!(dimension_types.entries.len(), 4);
    assert_eq!(dimension_types.entries[0].id, "minecraft:overworld");
    let biomes = registries
        .iter()
        .find(|registry| registry.registry_id == "minecraft:worldgen/biome")
        .expect("biome registry");
    assert_eq!(biomes.entries.len(), 64);
    assert_eq!(biomes.entries[0].id, "minecraft:plains");
    // Full round-trip through the wire codec for every registry.
    for registry in &registries {
        let decoded = RegistryDataS2C::decode(&registry.encode()).expect("decode registry");
        assert_eq!(&decoded, registry);
    }
}
