//! Anti-Goodharting wire compliance for the exact Vanilla 1.21.1
//! (protocol 767) world interaction, block-entity NBT, container
//! inventory, entity equipment, and player action packets in
//! `interaction_1_21_1`.
//!
//! Every one of the 7 packets is checked for exact protocol ID,
//! non-zero / boundary round-trip equality, length-prefixed frame
//! round-trip, prefix truncation at every byte offset, trailing-byte
//! rejection, and fail-closed validation of NBT, slots, hands, bounds,
//! and finite floats.

use std::io::Cursor;

use mchyper_proto::ProtoError;
use mchyper_proto::codec::{
    BlockPos, DEFAULT_MAX_PACKET_BYTES, WireWriter, encode_frame, read_frame_from,
};
use mchyper_proto::interaction_1_21_1::{
    BlockEntityDataS2C, ContainerSetContentS2C, HAND_MAIN, HAND_OFF, InteractAction,
    InteractEntityC2S, PlayerCommandC2S, SetCreativeModeSlotC2S, SetEquipmentS2C, SwingArmC2S,
    WireSlot,
};
use mchyper_proto::packets::Packet;

fn assert_packet_strict<P: Packet + PartialEq + std::fmt::Debug>(packet: P) {
    let encoded = packet.encode();
    assert!(!encoded.is_empty(), "packet payload must be non-empty");
    assert_eq!(P::decode(&encoded).expect("decode own encoding"), packet);

    // Full length-prefixed frame round-trip.
    let framed = encode_frame(P::ID, &encoded);
    let mut cursor = Cursor::new(framed);
    let raw = read_frame_from(&mut cursor, DEFAULT_MAX_PACKET_BYTES).expect("read frame");
    assert_eq!(raw.packet_id, P::ID);
    assert_eq!(P::decode(&raw.payload).expect("decode frame payload"), packet);

    // Trailing byte rejection.
    let mut trailing = encoded.clone();
    trailing.push(0xA5);
    assert_eq!(P::decode(&trailing), Err(ProtoError::TrailingBytes));

    // Every strict prefix (including empty) must fail.
    for cut in 0..encoded.len() {
        assert!(
            P::decode(&encoded[..cut]).is_err(),
            "prefix of len {cut}/{} must fail decode",
            encoded.len()
        );
    }
}

fn sign_block_entity_nbt(line1: &str) -> Vec<u8> {
    let mut nbt = Vec::new();
    // Root TAG_Compound (anonymous)
    nbt.push(0x0A);
    // TAG_String "id" = "minecraft:sign"
    nbt.push(0x08);
    nbt.extend_from_slice(&2u16.to_be_bytes());
    nbt.extend_from_slice(b"id");
    let id = b"minecraft:sign";
    nbt.extend_from_slice(&(id.len() as u16).to_be_bytes());
    nbt.extend_from_slice(id);
    // TAG_String "line1"
    nbt.push(0x08);
    nbt.extend_from_slice(&5u16.to_be_bytes());
    nbt.extend_from_slice(b"line1");
    nbt.extend_from_slice(&(line1.len() as u16).to_be_bytes());
    nbt.extend_from_slice(line1.as_bytes());
    // TAG_Int "x" = -335
    nbt.push(0x03);
    nbt.extend_from_slice(&1u16.to_be_bytes());
    nbt.extend_from_slice(b"x");
    nbt.extend_from_slice(&(-335i32).to_be_bytes());
    // Root TAG_End
    nbt.push(0x00);
    nbt
}

#[test]
fn interaction_packet_ids_match_1_21_1() {
    assert_eq!(BlockEntityDataS2C::ID, 0x07);
    assert_eq!(ContainerSetContentS2C::ID, 0x13);
    assert_eq!(SetEquipmentS2C::ID, 0x5B);
    assert_eq!(SwingArmC2S::ID, 0x36);
    assert_eq!(PlayerCommandC2S::ID, 0x25);
    assert_eq!(InteractEntityC2S::ID, 0x16);
    assert_eq!(SetCreativeModeSlotC2S::ID, 0x32);
}

#[test]
fn block_entity_data_roundtrips_negative_coords_and_nbt() {
    let sign = BlockEntityDataS2C {
        location: BlockPos::new(-335, -64, -1024),
        block_entity_type: 7,
        nbt_data: sign_block_entity_nbt("Welcome to MC Hyper"),
    };
    assert_packet_strict(sign);

    let minimal = BlockEntityDataS2C {
        location: BlockPos::new(128, 319, -512),
        block_entity_type: 0,
        nbt_data: vec![0x0A, 0x00],
    };
    assert_packet_strict(minimal);
}

#[test]
fn block_entity_data_rejects_invalid_nbt_and_negative_type() {
    let mut w = WireWriter::new();
    w.write_block_pos(BlockPos::new(1, 64, 2));
    w.write_varint(3);
    w.write_raw(&[0x09, 0x00]); // Not a root compound (0x0A).
    assert_eq!(
        BlockEntityDataS2C::decode(w.as_slice()),
        Err(ProtoError::InvalidData)
    );

    let mut unclosed = WireWriter::new();
    unclosed.write_block_pos(BlockPos::new(1, 64, 2));
    unclosed.write_varint(3);
    unclosed.write_raw(&[0x0A]); // Missing TAG_End 0x00.
    assert_eq!(
        BlockEntityDataS2C::decode(unclosed.as_slice()),
        Err(ProtoError::Truncated)
    );

    let mut neg_type = WireWriter::new();
    neg_type.write_block_pos(BlockPos::new(0, 0, 0));
    neg_type.write_varint(-1);
    neg_type.write_raw(&[0x0A, 0x00]);
    assert_eq!(
        BlockEntityDataS2C::decode(neg_type.as_slice()),
        Err(ProtoError::InvalidData)
    );
}

#[test]
fn container_set_content_roundtrips_46_slot_player_inventory() {
    let mut slots = vec![WireSlot::EMPTY; 46];
    // Helmet, chestplate, hotbar, and offhand (slot 45).
    slots[5] = WireSlot::new(1, 780);
    slots[6] = WireSlot::new(1, 781);
    slots[36] = WireSlot::new(64, 1);
    slots[37] = WireSlot::new(16, 412);
    slots[45] = WireSlot::new(1, 1055);

    let full_player_inv = ContainerSetContentS2C {
        window_id: 0,
        state_id: 42,
        slots,
        carried: WireSlot::new(32, 264),
    };
    assert_packet_strict(full_player_inv.clone());

    let decoded = ContainerSetContentS2C::decode(&full_player_inv.encode()).expect("decode");
    assert_eq!(decoded.slots.len(), 46);
    assert_eq!(decoded.slots[45], WireSlot::new(1, 1055));
    assert_eq!(decoded.carried, WireSlot::new(32, 264));

    // Empty container slot list with empty carried item.
    let empty_chest = ContainerSetContentS2C {
        window_id: 4,
        state_id: 1,
        slots: Vec::new(),
        carried: WireSlot::EMPTY,
    };
    assert_packet_strict(empty_chest);
}

#[test]
fn container_set_content_rejects_malformed_counts_and_slots() {
    let mut neg_count = WireWriter::new();
    neg_count.write_u8(0);
    neg_count.write_varint(1);
    neg_count.write_varint(-1);
    neg_count.write_varint(0);
    assert_eq!(
        ContainerSetContentS2C::decode(neg_count.as_slice()),
        Err(ProtoError::InvalidData)
    );

    let mut neg_item_id = WireWriter::new();
    neg_item_id.write_u8(0);
    neg_item_id.write_varint(1);
    neg_item_id.write_varint(1);
    neg_item_id.write_varint(4); // count > 0
    neg_item_id.write_varint(-2); // negative item id
    neg_item_id.write_varint(0);
    assert_eq!(
        ContainerSetContentS2C::decode(neg_item_id.as_slice()),
        Err(ProtoError::InvalidData)
    );
}

#[test]
fn set_equipment_roundtrips_six_msb_chained_slots() {
    let full_kit = SetEquipmentS2C {
        entity_id: 2048,
        equipment: vec![
            (0, WireSlot::new(1, 750)),
            (1, WireSlot::new(1, 1055)),
            (2, WireSlot::new(1, 783)),
            (3, WireSlot::new(1, 782)),
            (4, WireSlot::new(1, 781)),
            (5, WireSlot::new(1, 780)),
        ],
    };
    assert_packet_strict(full_kit.clone());

    // Verify exact MSB continuation bits on slot bytes in the encoded wire payload.
    let encoded = full_kit.encode();
    // entity_id 2048 = [0x80, 0x10], so slot 0 starts at index 2 with 0x80 set.
    assert_eq!(encoded[2], 0x80);
    // For a 2-slot list with single-byte counts/items, slot 0 has 0x80 and slot 1 does not.
    let two_slots = SetEquipmentS2C {
        entity_id: 1,
        equipment: vec![(0, WireSlot::EMPTY), (5, WireSlot::EMPTY)],
    };
    assert_eq!(two_slots.encode(), vec![0x01, 0x80, 0x00, 0x05, 0x00]);
    let single = SetEquipmentS2C {
        entity_id: 1,
        equipment: vec![(5, WireSlot::EMPTY)],
    };
    assert_packet_strict(single.clone());
    assert_eq!(single.encode(), vec![0x01, 0x05, 0x00]);
}

#[test]
fn set_equipment_rejects_empty_out_of_range_and_dangling_continuation() {
    // Empty equipment list (just entity_id).
    let mut empty = WireWriter::new();
    empty.write_varint(55);
    assert_eq!(
        SetEquipmentS2C::decode(empty.as_slice()),
        Err(ProtoError::Truncated)
    );

    // Slot 6 (out of 0..=5).
    let mut slot6 = WireWriter::new();
    slot6.write_varint(55);
    slot6.write_u8(6);
    slot6.write_varint(0);
    assert_eq!(
        SetEquipmentS2C::decode(slot6.as_slice()),
        Err(ProtoError::InvalidData)
    );

    // Dangling 0x80 continuation bit with no following entry.
    let mut dangling = WireWriter::new();
    dangling.write_varint(55);
    dangling.write_u8(0x80);
    dangling.write_varint(0);
    assert_eq!(
        SetEquipmentS2C::decode(dangling.as_slice()),
        Err(ProtoError::Truncated)
    );
}

#[test]
fn swing_arm_roundtrips_and_rejects_invalid_hand() {
    assert_packet_strict(SwingArmC2S { hand: HAND_MAIN });
    assert_packet_strict(SwingArmC2S { hand: HAND_OFF });

    for bad_hand in [-1, 2, 99] {
        let mut w = WireWriter::new();
        w.write_varint(bad_hand);
        assert_eq!(
            SwingArmC2S::decode(w.as_slice()),
            Err(ProtoError::InvalidData)
        );
    }
}

#[test]
fn player_command_roundtrips_and_rejects_out_of_range() {
    assert_packet_strict(PlayerCommandC2S {
        entity_id: 1001,
        action_id: 0,
        jump_boost: 0,
    });
    assert_packet_strict(PlayerCommandC2S {
        entity_id: 1001,
        action_id: 5,
        jump_boost: 100,
    });
    assert_packet_strict(PlayerCommandC2S {
        entity_id: 42,
        action_id: 8,
        jump_boost: 45,
    });

    for (action_id, jump_boost) in [(-1, 0), (9, 0), (0, -1), (5, 101)] {
        let mut w = WireWriter::new();
        w.write_varint(42);
        w.write_varint(action_id);
        w.write_varint(jump_boost);
        assert_eq!(
            PlayerCommandC2S::decode(w.as_slice()),
            Err(ProtoError::InvalidData)
        );
    }
}

#[test]
fn interact_entity_roundtrips_all_variants_and_rejects_invalid() {
    assert_packet_strict(InteractEntityC2S {
        entity_id: 99,
        action: InteractAction::Interact { hand: HAND_OFF },
        sneaking: false,
    });
    assert_packet_strict(InteractEntityC2S {
        entity_id: 100,
        action: InteractAction::Attack,
        sneaking: true,
    });
    assert_packet_strict(InteractEntityC2S {
        entity_id: 101,
        action: InteractAction::InteractAt {
            target_x: -0.25,
            target_y: 1.375,
            target_z: 0.5,
            hand: HAND_MAIN,
        },
        sneaking: true,
    });

    // Reject NaN and infinite floats in InteractAt.
    for (x, y, z) in [
        (f32::NAN, 0.0, 0.0),
        (0.0, f32::INFINITY, 0.0),
        (0.0, 0.0, f32::NEG_INFINITY),
    ] {
        let bad = InteractEntityC2S {
            entity_id: 101,
            action: InteractAction::InteractAt {
                target_x: x,
                target_y: y,
                target_z: z,
                hand: HAND_MAIN,
            },
            sneaking: false,
        };
        assert_eq!(
            InteractEntityC2S::decode(&bad.encode()),
            Err(ProtoError::InvalidData)
        );
    }

    // Reject unknown action discriminator and invalid hand.
    let mut bad_action = WireWriter::new();
    bad_action.write_varint(101);
    bad_action.write_varint(3);
    bad_action.write_bool(false);
    assert_eq!(
        InteractEntityC2S::decode(bad_action.as_slice()),
        Err(ProtoError::InvalidData)
    );

    let bad_hand = InteractEntityC2S {
        entity_id: 101,
        action: InteractAction::Interact { hand: 2 },
        sneaking: false,
    };
    assert_eq!(
        InteractEntityC2S::decode(&bad_hand.encode()),
        Err(ProtoError::InvalidData)
    );
}

#[test]
fn set_creative_mode_slot_roundtrips_and_rejects_invalid_slot_item() {
    assert_packet_strict(SetCreativeModeSlotC2S {
        slot: 36,
        item: WireSlot::new(64, 15),
    });
    assert_packet_strict(SetCreativeModeSlotC2S {
        slot: -1,
        item: WireSlot::new(1, 264),
    });
    assert_packet_strict(SetCreativeModeSlotC2S {
        slot: 5,
        item: WireSlot::EMPTY,
    });

    let mut neg_count = WireWriter::new();
    neg_count.write_i16(36);
    neg_count.write_varint(-1);
    assert_eq!(
        SetCreativeModeSlotC2S::decode(neg_count.as_slice()),
        Err(ProtoError::InvalidData)
    );
}
