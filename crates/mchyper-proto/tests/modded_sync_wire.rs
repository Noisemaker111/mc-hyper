//! Wire compliance for modded registry sync, container/GUI packets,
//! and recipe sync in `modded_sync`. Every packet round-trips
//! non-zero input through encode -> decode -> equality, and
//! truncated, invalid, or trailing-garbage input is rejected.

use mchyper_proto::ProtoError;
use mchyper_proto::codec::WireWriter;
use mchyper_proto::packets::Packet;
use mchyper_proto::plugin_channel::CustomPayloadPacket;
use mchyper_proto::modded_sync::{
    CHANNEL_FABRIC_REGISTRY_SYNC_V1, CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC,
    CHANNEL_NEOFORGE_REGISTRY_DATA_MAP, ClickContainerC2S, CloseContainerC2S,
    ContainerSetSlotS2C, ModdedRegistrySnapshot, ModdedRegistrySyncPayload, OpenScreenS2C,
    RegistryIdEntry, SyncLoader, UpdateRecipesS2C, WireRecipe, decode_payload, encode_payload,
};

fn assert_packet<P: Packet + PartialEq + std::fmt::Debug>(packet: P) {
    let encoded = packet.encode();
    assert!(!encoded.is_empty(), "non-empty input must encode non-empty");
    assert_eq!(P::decode(&encoded).expect("decode own encoding"), packet);

    let mut trailing = encoded.clone();
    trailing.push(0x00);
    assert_eq!(P::decode(&trailing), Err(ProtoError::TrailingBytes));

    let mut truncated = encoded;
    truncated.pop();
    assert!(
        P::decode(&truncated).is_err(),
        "dropping the last byte must be rejected"
    );
    assert!(P::decode(&[]).is_err(), "empty input must be rejected");
}

fn assert_payload(payload: &ModdedRegistrySyncPayload) {
    let encoded = payload.encode_payload();
    assert!(!encoded.is_empty());
    assert_eq!(encode_payload(payload), encoded);
    assert_eq!(
        ModdedRegistrySyncPayload::decode_payload(&encoded).expect("decode own encoding"),
        *payload
    );
    assert_eq!(decode_payload(&encoded).expect("free decode"), *payload);

    let mut trailing = encoded.clone();
    trailing.push(0xA5);
    assert_eq!(
        ModdedRegistrySyncPayload::decode_payload(&trailing),
        Err(ProtoError::TrailingBytes)
    );

    let mut truncated = encoded;
    truncated.pop();
    assert!(ModdedRegistrySyncPayload::decode_payload(&truncated).is_err());
    assert!(ModdedRegistrySyncPayload::decode_payload(&[]).is_err());

    // Custom-payload wrapping round-trips and carries the loader channel.
    let wrapped = payload.to_custom_payload_bytes();
    let frame = CustomPayloadPacket::decode(&wrapped).expect("custom frame");
    assert_eq!(frame.channel, payload.channel());
    assert_eq!(frame.data, payload.encode_payload());
    assert_eq!(
        ModdedRegistrySyncPayload::from_custom_payload_bytes(&wrapped).expect("unwrap"),
        *payload
    );
}

fn text_title(text: &str) -> Vec<u8> {
    let mut nbt = vec![0x0A, 0x08, 0x00, 0x04];
    nbt.extend_from_slice(b"text");
    nbt.extend_from_slice(&(text.len() as u16).to_be_bytes());
    nbt.extend_from_slice(text.as_bytes());
    nbt.push(0x00);
    nbt
}

fn snapshot(registry_name: &str, namespace: &str, first_id: i32, count: i32) -> ModdedRegistrySnapshot {
    ModdedRegistrySnapshot {
        registry_name: registry_name.to_owned(),
        entries: (0..count)
            .map(|offset| RegistryIdEntry {
                id: first_id + offset,
                name: format!("{namespace}:entry_{}", first_id + offset),
            })
            .collect(),
    }
}

fn big_payload(loader: SyncLoader) -> ModdedRegistrySyncPayload {
    ModdedRegistrySyncPayload {
        loader,
        snapshots: vec![
            snapshot("minecraft:block", "mymod", 0, 320),
            snapshot("minecraft:item", "mymod", 1_000, 280),
        ],
    }
}

#[test]
fn channel_constants_and_loader_channels_are_exact() {
    assert_eq!(
        CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC,
        "neoforge:frozen_registry_sync"
    );
    assert_eq!(
        CHANNEL_NEOFORGE_REGISTRY_DATA_MAP,
        "neoforge:registry_data_map_sync"
    );
    assert_eq!(CHANNEL_FABRIC_REGISTRY_SYNC_V1, "fabric:registry/sync/direct");
    assert_eq!(
        SyncLoader::NeoForge.channel(),
        CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC
    );
    assert_eq!(SyncLoader::Fabric.channel(), CHANNEL_FABRIC_REGISTRY_SYNC_V1);
    assert_eq!(SyncLoader::from_discriminator(2), Ok(SyncLoader::Forge));
    assert_eq!(
        SyncLoader::from_discriminator(99),
        Err(ProtoError::InvalidData)
    );
    assert_eq!(
        SyncLoader::from_discriminator(-1),
        Err(ProtoError::InvalidData)
    );
}

#[test]
fn neoforge_registry_sync_roundtrips_600_entries() {
    let payload = big_payload(SyncLoader::NeoForge);
    assert_eq!(payload.snapshots[0].entries.len(), 320);
    assert_eq!(payload.snapshots[1].entries.len(), 280);
    assert_eq!(
        payload.snapshots[1].entries[279].name,
        "mymod:entry_1279"
    );
    assert_payload(&payload);
    let wire = payload.to_custom_payload_bytes();
    let frame = CustomPayloadPacket::decode(&wire).expect("frame");
    assert_eq!(frame.channel, "neoforge:frozen_registry_sync");
}

#[test]
fn fabric_registry_sync_roundtrips_600_entries() {
    let payload = big_payload(SyncLoader::Fabric);
    assert_payload(&payload);
    let frame =
        CustomPayloadPacket::decode(&payload.to_custom_payload_bytes()).expect("frame");
    assert_eq!(frame.channel, "fabric:registry/sync/direct");
    assert_eq!(frame.data, payload.encode_payload());

    // Legacy Forge payloads still round-trip through the free helpers.
    let forge = ModdedRegistrySyncPayload {
        loader: SyncLoader::Forge,
        snapshots: vec![snapshot("forge:item", "legacy", 7, 3)],
    };
    assert_payload(&forge);
}

#[test]
fn registry_sync_rejects_negative_unknown_and_unsorted_input() {
    // Negative entry id.
    let mut w = WireWriter::new();
    w.write_varint(0);
    w.write_varint(1);
    w.write_string("minecraft:block");
    w.write_varint(1);
    w.write_varint(-1);
    w.write_string("mymod:widget");
    assert_eq!(
        ModdedRegistrySyncPayload::decode_payload(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );

    // Unsorted and duplicate entry ids.
    for ids in [[5, 3], [4, 4]] {
        let payload = ModdedRegistrySyncPayload {
            loader: SyncLoader::NeoForge,
            snapshots: vec![ModdedRegistrySnapshot {
                registry_name: "minecraft:block".to_owned(),
                entries: ids
                    .iter()
                    .map(|&id| RegistryIdEntry {
                        id,
                        name: format!("mymod:entry_{id}"),
                    })
                    .collect(),
            }],
        };
        assert_eq!(
            ModdedRegistrySyncPayload::decode_payload(&payload.encode_payload()),
            Err(ProtoError::InvalidData),
            "ids {ids:?} must be rejected"
        );
    }

    // Unknown loader discriminator.
    let mut w = WireWriter::new();
    w.write_varint(9);
    w.write_varint(0);
    assert!(ModdedRegistrySyncPayload::decode_payload(&w.into_bytes()).is_err());

    // Negative snapshot count.
    let mut w = WireWriter::new();
    w.write_varint(1);
    w.write_varint(-2);
    assert_eq!(
        ModdedRegistrySyncPayload::decode_payload(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );

    // Invalid identifiers: no namespace, empty side, embedded space,
    // and a second colon.
    for bad in ["widget", ":widget", "mymod:", "my mod:widget", "mymod:a:b", ""] {
        let payload = ModdedRegistrySyncPayload {
            loader: SyncLoader::Fabric,
            snapshots: vec![ModdedRegistrySnapshot {
                registry_name: "minecraft:item".to_owned(),
                entries: vec![RegistryIdEntry {
                    id: 3,
                    name: bad.to_owned(),
                }],
            }],
        };
        assert_eq!(
            ModdedRegistrySyncPayload::decode_payload(&payload.encode_payload()),
            Err(ProtoError::InvalidData),
            "name {bad:?} must be rejected"
        );
    }

    // A custom-payload frame whose channel disagrees with the loader.
    let payload = big_payload(SyncLoader::Fabric);
    let mismatched = CustomPayloadPacket::new(
        CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC,
        payload.encode_payload(),
    )
    .encode();
    assert_eq!(
        ModdedRegistrySyncPayload::from_custom_payload_bytes(&mismatched),
        Err(ProtoError::InvalidData)
    );

    // Trailing garbage inside the wrapped custom payload.
    let mut wrapped = payload.to_custom_payload_bytes();
    wrapped.push(0x00);
    assert!(
        ModdedRegistrySyncPayload::from_custom_payload_bytes(&wrapped).is_err()
    );
}

#[test]
fn packet_ids_are_exact_1_21_1() {
    assert_eq!(OpenScreenS2C::ID, 0x33);
    assert_eq!(ContainerSetSlotS2C::ID, 0x15);
    assert_eq!(ClickContainerC2S::ID, 0x0E);
    assert_eq!(CloseContainerC2S::ID, 0x0F);
    assert_eq!(UpdateRecipesS2C::ID, 0x77);
}

#[test]
fn open_screen_roundtrips_chest_furnace_and_crafting() {
    let chest = OpenScreenS2C {
        window_id: 7,
        window_type: 2,
        title_nbt: text_title("Large Chest"),
    };
    assert_packet(chest);
    let furnace = OpenScreenS2C {
        window_id: 9,
        window_type: 13,
        title_nbt: vec![0x0A, 0x00],
    };
    assert_packet(furnace);
    let crafting = OpenScreenS2C {
        window_id: 0,
        window_type: 11,
        title_nbt: text_title("Crafting Table"),
    };
    assert_packet(crafting.clone());
    let decoded = OpenScreenS2C::decode(&crafting.encode()).expect("decode");
    assert_eq!(decoded.window_type, 11);
    assert_eq!(decoded.title_nbt, text_title("Crafting Table"));
}

#[test]
fn open_screen_rejects_negative_ids_and_invalid_nbt() {
    let negative_window = OpenScreenS2C {
        window_id: -1,
        window_type: 2,
        title_nbt: text_title("Chest"),
    };
    assert_eq!(
        OpenScreenS2C::decode(&negative_window.encode()),
        Err(ProtoError::InvalidData)
    );
    let negative_type = OpenScreenS2C {
        window_id: 3,
        window_type: -4,
        title_nbt: text_title("Chest"),
    };
    assert_eq!(
        OpenScreenS2C::decode(&negative_type.encode()),
        Err(ProtoError::InvalidData)
    );

    for bad_title in [
        Vec::new(),
        vec![0x08, 0x00],
        vec![0x0A],
        vec![0x0A, 0x08, 0x00],
        vec![0x0A, 0x63, 0x00, 0x00, 0x00],
        vec![0x0B, 0x00],
    ] {
        let packet = OpenScreenS2C {
            window_id: 1,
            window_type: 2,
            title_nbt: bad_title.clone(),
        };
        assert!(
            OpenScreenS2C::decode(&packet.encode()).is_err(),
            "title {bad_title:?} must be rejected"
        );
    }

    // Valid title followed by garbage inside the payload.
    let mut trailing_title = text_title("Chest");
    trailing_title.push(0x00);
    let packet = OpenScreenS2C {
        window_id: 1,
        window_type: 2,
        title_nbt: trailing_title,
    };
    assert_eq!(
        OpenScreenS2C::decode(&packet.encode()),
        Err(ProtoError::TrailingBytes)
    );
}

fn manual_set_slot(window_id: i8, item_count: i32, item_id: Option<i32>) -> Vec<u8> {
    let mut w = WireWriter::new();
    w.write_u8(window_id.cast_unsigned());
    w.write_varint(12);
    w.write_i16(27);
    w.write_varint(item_count);
    if let Some(item_id) = item_id {
        w.write_varint(item_id);
    }
    w.into_bytes()
}

#[test]
fn container_set_slot_roundtrips_empty_and_populated() {
    // Stock disconnected on login with the old seven-byte oak log payload.
    let log = [0, 0, 0, 36, 1, 0x84, 1, 0, 0];
    assert!(ContainerSetSlotS2C::decode(&log[..7]).is_err());
    let mut hotbar = ContainerSetSlotS2C::decode(&log).expect("plain oak log");
    assert_eq!(hotbar.item_id, Some(132));
    hotbar.item_id = Some(36);
    hotbar.item_count = 4;
    assert_eq!(hotbar.encode(), [0, 0, 0, 36, 4, 36, 0, 0]);
    let empty = ContainerSetSlotS2C {
        window_id: 0,
        state_id: 41,
        slot: 0,
        item_count: 0,
        item_id: None,
    };
    assert_packet(empty);
    let populated = ContainerSetSlotS2C {
        window_id: 7,
        state_id: 123_456,
        slot: 27,
        item_count: 64,
        item_id: Some(42),
    };
    assert_packet(populated);
    let decoded = ContainerSetSlotS2C::decode(&populated.encode()).expect("decode");
    assert_eq!(decoded.item_id, Some(42));
    assert_eq!(decoded.item_count, 64);
}

#[test]
fn container_set_slot_rejects_missing_or_negative_item_fields() {
    // Positive count with no item id bytes: truncated, must fail.
    assert_eq!(
        ContainerSetSlotS2C::decode(&manual_set_slot(2, 64, None)),
        Err(ProtoError::Truncated)
    );
    // Negative count.
    assert_eq!(
        ContainerSetSlotS2C::decode(&manual_set_slot(2, -1, None)),
        Err(ProtoError::InvalidData)
    );
    // Negative item id.
    assert_eq!(
        ContainerSetSlotS2C::decode(&manual_set_slot(2, 1, Some(-5))),
        Err(ProtoError::InvalidData)
    );
    // Captured from stock's STREAM_CODEC for a stone cursor and an inventory update.
    for (window, slot) in [(-1_i8, -1_i16), (-2, 36)] {
        let [hi, lo] = slot.to_be_bytes();
        let id = window.cast_unsigned();
        let mut packet = ContainerSetSlotS2C::decode(&[id, 127, hi, lo, 1, 1, 0, 0]).unwrap();
        assert_eq!((packet.window_id, packet.slot, packet.item_id), (window, slot, Some(1)));
        packet.state_id += 1;
        packet.item_count = 0;
        packet.item_id = None;
        assert_eq!(packet.encode(), [id, 128, 1, hi, lo, 0]);
    }
    // Item id bytes trailing after an empty slot.
    assert_eq!(
        ContainerSetSlotS2C::decode(&manual_set_slot(2, 0, Some(42))),
        Err(ProtoError::TrailingBytes)
    );
}

#[test]
fn click_container_roundtrips_pickup_shift_click_and_drop() {
    let pickup = ClickContainerC2S {
        window_id: 7,
        state_id: 41,
        slot: 5,
        button: 0,
        mode: 0,
        changed_slots: vec![(5, 0, None), (9, 64, Some(42))],
        carried_count: 64,
        carried_item_id: Some(42),
    };
    assert_packet(pickup.clone());
    let decoded = ClickContainerC2S::decode(&pickup.encode()).expect("decode");
    assert_eq!(decoded.changed_slots[1], (9, 64, Some(42)));
    assert_eq!(decoded.carried_item_id, Some(42));

    let shift_click = ClickContainerC2S {
        window_id: 2,
        state_id: 99,
        slot: 12,
        button: 0,
        mode: 1,
        changed_slots: vec![(12, 0, None), (30, 16, Some(7))],
        carried_count: 0,
        carried_item_id: None,
    };
    assert_packet(shift_click);

    let drop_all = ClickContainerC2S {
        window_id: 255,
        state_id: -3,
        slot: -1,
        button: 1,
        mode: 4,
        changed_slots: Vec::new(),
        carried_count: 0,
        carried_item_id: None,
    };
    assert_packet(drop_all);

    let boundary_mode = ClickContainerC2S {
        window_id: 1,
        state_id: 1,
        slot: 0,
        button: -1,
        mode: 6,
        changed_slots: vec![(0, 1, Some(1))],
        carried_count: 1,
        carried_item_id: Some(1),
    };
    assert_packet(boundary_mode);
}

#[test]
fn click_container_rejects_bad_mode_and_missing_item_ids() {
    let bad_mode = ClickContainerC2S {
        window_id: 1,
        state_id: 1,
        slot: 0,
        button: 0,
        mode: 7,
        changed_slots: Vec::new(),
        carried_count: 0,
        carried_item_id: None,
    };
    assert_eq!(
        ClickContainerC2S::decode(&bad_mode.encode()),
        Err(ProtoError::InvalidData)
    );
    let negative_mode = ClickContainerC2S {
        mode: -1,
        ..bad_mode.clone()
    };
    assert_eq!(
        ClickContainerC2S::decode(&negative_mode.encode()),
        Err(ProtoError::InvalidData)
    );

    // Carried count positive but no carried item id bytes.
    let mut w = WireWriter::new();
    w.write_u8(1);
    w.write_varint(8);
    w.write_i16(3);
    w.write_u8(0);
    w.write_varint(0);
    w.write_varint(0);
    w.write_varint(32);
    assert_eq!(
        ClickContainerC2S::decode(&w.into_bytes()),
        Err(ProtoError::Truncated)
    );

    // Changed-slot count positive but its item id bytes are absent
    // (the following carried fields are consumed as the item id only
    // if present; an all-truncated tail must fail).
    let mut w = WireWriter::new();
    w.write_u8(1);
    w.write_varint(8);
    w.write_i16(3);
    w.write_u8(0);
    w.write_varint(1);
    w.write_varint(1);
    w.write_i16(3);
    w.write_varint(16);
    assert!(ClickContainerC2S::decode(&w.into_bytes()).is_err());

    // Negative carried count.
    let negative_carried = ClickContainerC2S {
        carried_count: -1,
        ..bad_mode.clone()
    };
    assert_eq!(
        ClickContainerC2S::decode(&negative_carried.encode()),
        Err(ProtoError::InvalidData)
    );
}

#[test]
fn close_container_roundtrips() {
    assert_packet(CloseContainerC2S { window_id: 0 });
    assert_packet(CloseContainerC2S { window_id: 7 });
    assert_packet(CloseContainerC2S { window_id: 255 });
    assert_eq!(
        CloseContainerC2S::decode(&[]),
        Err(ProtoError::Truncated)
    );
}

fn recipe(index: i32) -> WireRecipe {
    WireRecipe {
        id: format!("mymod:recipe_{index}"),
        recipe_type: "minecraft:crafting_shaped".to_owned(),
        result_item: format!("mymod:result_{index}"),
        result_count: 1 + (index % 64),
        ingredients: vec![
            "minecraft:iron_ingot".to_owned(),
            format!("mymod:ingredient_{}", index % 17),
        ],
    }
}

#[test]
fn update_recipes_roundtrips_one_thousand_recipes() {
    let packet = UpdateRecipesS2C {
        recipes: (0..1_000).map(recipe).collect(),
    };
    let encoded = packet.encode();
    let decoded = UpdateRecipesS2C::decode(&encoded).expect("decode own encoding");
    assert_eq!(decoded, packet);
    assert_eq!(decoded.recipes.len(), 1_000);
    assert_eq!(decoded.recipes[999].id, "mymod:recipe_999");
    assert_eq!(decoded.recipes[999].result_count, 1 + (999 % 64));
    assert_eq!(
        decoded.recipes[999].ingredients[1],
        format!("mymod:ingredient_{}", 999 % 17)
    );

    let mut trailing = encoded.clone();
    trailing.push(0x00);
    assert_eq!(
        UpdateRecipesS2C::decode(&trailing),
        Err(ProtoError::TrailingBytes)
    );
    let mut truncated = encoded;
    truncated.pop();
    assert!(UpdateRecipesS2C::decode(&truncated).is_err());
    assert!(UpdateRecipesS2C::decode(&[]).is_err());

    assert_packet(UpdateRecipesS2C {
        recipes: vec![recipe(42)],
    });
    assert_packet(UpdateRecipesS2C {
        recipes: Vec::new(),
    });
}

#[test]
fn update_recipes_rejects_negative_counts_and_bad_identifiers() {
    // Negative recipe count.
    let mut w = WireWriter::new();
    w.write_varint(-1);
    assert_eq!(
        UpdateRecipesS2C::decode(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );

    for bad in [
        WireRecipe {
            id: String::new(),
            ..recipe(1)
        },
        WireRecipe {
            id: "recipe_1".to_owned(),
            ..recipe(1)
        },
        WireRecipe {
            recipe_type: String::new(),
            ..recipe(1)
        },
        WireRecipe {
            result_item: "result".to_owned(),
            ..recipe(1)
        },
        WireRecipe {
            result_count: 0,
            ..recipe(1)
        },
        WireRecipe {
            result_count: -2,
            ..recipe(1)
        },
        WireRecipe {
            ingredients: vec![String::new()],
            ..recipe(1)
        },
        WireRecipe {
            ingredients: vec!["iron_ingot".to_owned()],
            ..recipe(1)
        },
    ] {
        let packet = UpdateRecipesS2C {
            recipes: vec![bad],
        };
        assert_eq!(
            UpdateRecipesS2C::decode(&packet.encode()),
            Err(ProtoError::InvalidData)
        );
    }
}
