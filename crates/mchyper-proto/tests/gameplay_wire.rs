//! Anti-Goodharting wire compliance for the exact Vanilla 1.21.1
//! (protocol 767) multiplayer visibility, movement, hotbar, chat,
//! health/XP, and time packets in `gameplay_1_21_1`.
//!
//! Every one of the 13 packets is checked for exact protocol ID,
//! non-zero / negative / boundary round-trip equality, frame
//! round-trip, prefix truncation at every byte offset, trailing-byte
//! rejection, and fail-closed validation of floats, bounds, and counts.

use std::io::Cursor;

use mchyper_proto::ProtoError;
use mchyper_proto::codec::{DEFAULT_MAX_PACKET_BYTES, WireWriter, encode_frame, read_frame_from};
use mchyper_proto::gameplay_1_21_1::{
    ChatMessageC2S, ENTITY_TYPE_PLAYER, MAX_CHAT_MESSAGE_CHARS, PlayerInfoEntry,
    PlayerInfoRemoveS2C, PlayerInfoUpdateS2C, RemoveEntitiesS2C, SetExperienceS2C, SetHealthS2C,
    SetHeldItemC2S, SetPlayerPositionAndRotationC2S, SetPlayerPositionC2S, SetPlayerRotationC2S,
    SpawnEntityS2C, TeleportEntityS2C, UpdateTimeS2C,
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

fn uuid(seed: u8) -> [u8; 16] {
    let mut out = [0u8; 16];
    for (i, b) in out.iter_mut().enumerate() {
        *b = seed.wrapping_add(i as u8);
    }
    out
}

#[test]
fn gameplay_packet_ids_match_1_21_1() {
    assert_eq!(PlayerInfoUpdateS2C::ID, 0x3E);
    assert_eq!(PlayerInfoRemoveS2C::ID, 0x3D);
    assert_eq!(SpawnEntityS2C::ID, 0x01);
    assert_eq!(TeleportEntityS2C::ID, 0x70);
    assert_eq!(RemoveEntitiesS2C::ID, 0x42);
    assert_eq!(SetPlayerPositionC2S::ID, 0x1A);
    assert_eq!(SetPlayerPositionAndRotationC2S::ID, 0x1B);
    assert_eq!(SetPlayerRotationC2S::ID, 0x1C);
    assert_eq!(SetHeldItemC2S::ID, 0x2F);
    assert_eq!(ChatMessageC2S::ID, 0x06);
    assert_eq!(SetHealthS2C::ID, 0x5D);
    assert_eq!(SetExperienceS2C::ID, 0x5C);
    assert_eq!(UpdateTimeS2C::ID, 0x64);
    assert_eq!(ENTITY_TYPE_PLAYER, 128);
}

#[test]
fn multiplayer_tab_list_and_entity_visibility_roundtrip() {
    let all_actions = PlayerInfoUpdateS2C::ADD_PLAYER
        | PlayerInfoUpdateS2C::UPDATE_GAME_MODE
        | PlayerInfoUpdateS2C::UPDATE_LISTED
        | PlayerInfoUpdateS2C::UPDATE_LATENCY;

    let info_update = PlayerInfoUpdateS2C {
        actions: all_actions,
        entries: vec![
            PlayerInfoEntry {
                uuid: uuid(0x10),
                name: "Alice".to_owned(),
                game_mode: 0,
                listed: true,
                ping_ms: 14,
            },
            PlayerInfoEntry {
                uuid: uuid(0x20),
                name: "Bob_99".to_owned(),
                game_mode: 1,
                listed: false,
                ping_ms: 87,
            },
        ],
    };
    assert_packet_strict(info_update);

    // Partial action mask: latency-only update omits name/game_mode/listed on the wire.
    let latency_only = PlayerInfoUpdateS2C {
        actions: PlayerInfoUpdateS2C::UPDATE_LATENCY,
        entries: vec![PlayerInfoEntry {
            uuid: uuid(0x30),
            name: String::new(),
            game_mode: 0,
            listed: false,
            ping_ms: 42,
        }],
    };
    assert_packet_strict(latency_only);

    let info_remove = PlayerInfoRemoveS2C {
        uuids: vec![uuid(0x10), uuid(0x20)],
    };
    assert_packet_strict(info_remove);

    let spawn = SpawnEntityS2C {
        entity_id: 4097,
        entity_uuid: uuid(0x40),
        entity_type: ENTITY_TYPE_PLAYER,
        x: -128.625,
        y: -60.5,
        z: 512.125,
        pitch: -32,
        yaw: 96,
        head_yaw: -128,
        data: 0,
        vel_x: -400,
        vel_y: 1200,
        vel_z: -85,
    };
    assert_packet_strict(spawn);

    let teleport = TeleportEntityS2C {
        entity_id: 4097,
        x: -1024.75,
        y: 64.0,
        z: -2048.25,
        yaw: -64,
        pitch: 48,
        on_ground: false,
    };
    assert_packet_strict(teleport);

    let remove = RemoveEntitiesS2C {
        entity_ids: vec![4097, 4098, 999_999],
    };
    assert_packet_strict(remove);
}

#[test]
fn player_movement_hotbar_chat_and_survival_roundtrip() {
    assert_packet_strict(SetPlayerPositionC2S {
        x: -33.25,
        y: -64.0,
        z: 109.75,
        on_ground: true,
    });

    assert_packet_strict(SetPlayerPositionAndRotationC2S {
        x: -12.5,
        y: 71.25,
        z: -88.125,
        yaw: -179.5,
        pitch: -45.25,
        on_ground: false,
    });

    assert_packet_strict(SetPlayerRotationC2S {
        yaw: 359.75,
        pitch: 89.5,
        on_ground: true,
    });

    for slot in 0..=8 {
        assert_packet_strict(SetHeldItemC2S { slot });
    }

    // Unsigned chat message with UTF-8 content up to 256 chars.
    let unsigned_chat = ChatMessageC2S {
        message: "hello world 🌍!".to_owned(),
        timestamp: 1_734_300_000_123,
        salt: -9_876_543_210_123_456,
        signature: None,
        message_count: 3,
        acknowledged: [0x15, 0xA0, 0x03],
    };
    assert_packet_strict(unsigned_chat);

    // Signed chat message with full 256-byte signature and max 256-char body.
    let mut sig = [0u8; 256];
    for (i, b) in sig.iter_mut().enumerate() {
        *b = (i as u8).wrapping_mul(7).wrapping_add(3);
    }
    let signed_chat = ChatMessageC2S {
        message: "a".repeat(MAX_CHAT_MESSAGE_CHARS),
        timestamp: 1_734_300_111_999,
        salt: 42_424_242,
        signature: Some(sig),
        message_count: 19,
        acknowledged: [0xFF, 0x0F, 0x01],
    };
    assert_packet_strict(signed_chat);

    assert_packet_strict(SetHealthS2C {
        health: 17.5,
        food: 18,
        saturation: 4.25,
    });

    for bar in [0.0, 0.375, 1.0] {
        assert_packet_strict(SetExperienceS2C {
            experience_bar: bar,
            level: 27,
            total_experience: 1_240,
        });
    }

    assert_packet_strict(UpdateTimeS2C {
        world_age: 120_000,
        time_of_day: -6_000,
    });
}

#[test]
fn player_info_add_player_skips_incoming_signed_properties() {
    let mut w = WireWriter::new();
    w.write_u8(PlayerInfoUpdateS2C::ADD_PLAYER);
    w.write_varint(1);
    w.write_uuid(&uuid(0x55));
    w.write_string("Notch");
    w.write_varint(1);
    w.write_string("textures");
    w.write_string("base64value");
    w.write_bool(true);
    w.write_string("sig");
    let decoded = PlayerInfoUpdateS2C::decode(&w.into_bytes()).expect("decode with properties");
    assert_eq!(decoded.entries.len(), 1);
    assert_eq!(decoded.entries[0].name, "Notch");
    assert_eq!(decoded.entries[0].uuid, uuid(0x55));
}

#[test]
fn rejects_non_finite_floats_in_movement_entity_health_and_xp() {
    for bad64 in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let pos = SetPlayerPositionC2S {
            x: bad64,
            y: 64.0,
            z: 0.0,
            on_ground: true,
        };
        assert_eq!(
            SetPlayerPositionC2S::decode(&pos.encode()),
            Err(ProtoError::InvalidData)
        );

        let pos_rot = SetPlayerPositionAndRotationC2S {
            x: 0.0,
            y: bad64,
            z: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            on_ground: true,
        };
        assert_eq!(
            SetPlayerPositionAndRotationC2S::decode(&pos_rot.encode()),
            Err(ProtoError::InvalidData)
        );

        let spawn = SpawnEntityS2C {
            entity_id: 1,
            entity_uuid: uuid(1),
            entity_type: ENTITY_TYPE_PLAYER,
            x: 0.0,
            y: 0.0,
            z: bad64,
            pitch: 0,
            yaw: 0,
            head_yaw: 0,
            data: 0,
            vel_x: 0,
            vel_y: 0,
            vel_z: 0,
        };
        assert_eq!(
            SpawnEntityS2C::decode(&spawn.encode()),
            Err(ProtoError::InvalidData)
        );

        let tp = TeleportEntityS2C {
            entity_id: 1,
            x: bad64,
            y: 0.0,
            z: 0.0,
            yaw: 0,
            pitch: 0,
            on_ground: false,
        };
        assert_eq!(
            TeleportEntityS2C::decode(&tp.encode()),
            Err(ProtoError::InvalidData)
        );
    }

    for bad32 in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let pos_rot = SetPlayerPositionAndRotationC2S {
            x: 0.0,
            y: 64.0,
            z: 0.0,
            yaw: bad32,
            pitch: 0.0,
            on_ground: true,
        };
        assert_eq!(
            SetPlayerPositionAndRotationC2S::decode(&pos_rot.encode()),
            Err(ProtoError::InvalidData)
        );

        let rot = SetPlayerRotationC2S {
            yaw: 0.0,
            pitch: bad32,
            on_ground: false,
        };
        assert_eq!(
            SetPlayerRotationC2S::decode(&rot.encode()),
            Err(ProtoError::InvalidData)
        );

        let health = SetHealthS2C {
            health: bad32,
            food: 20,
            saturation: 5.0,
        };
        assert_eq!(
            SetHealthS2C::decode(&health.encode()),
            Err(ProtoError::InvalidData)
        );

        let sat = SetHealthS2C {
            health: 20.0,
            food: 20,
            saturation: bad32,
        };
        assert_eq!(
            SetHealthS2C::decode(&sat.encode()),
            Err(ProtoError::InvalidData)
        );

        let xp = SetExperienceS2C {
            experience_bar: bad32,
            level: 0,
            total_experience: 0,
        };
        assert_eq!(
            SetExperienceS2C::decode(&xp.encode()),
            Err(ProtoError::InvalidData)
        );
    }
}

#[test]
fn rejects_out_of_range_values_and_invalid_counts() {
    // Hotbar slot strictly 0..=8.
    for bad_slot in [-1i16, 9, i16::MIN, i16::MAX] {
        let pkt = SetHeldItemC2S { slot: bad_slot };
        assert_eq!(
            SetHeldItemC2S::decode(&pkt.encode()),
            Err(ProtoError::InvalidData)
        );
    }

    // Chat message > 256 chars (ASCII and multi-byte UTF-8).
    for oversized in ["x".repeat(257), "🦀".repeat(257)] {
        let chat = ChatMessageC2S {
            message: oversized,
            timestamp: 1,
            salt: 2,
            signature: None,
            message_count: 0,
            acknowledged: [0; 3],
        };
        assert_eq!(
            ChatMessageC2S::decode(&chat.encode()),
            Err(ProtoError::TooLarge)
        );
    }

    // Experience bar strictly 0.0..=1.0, level >= 0, total_experience >= 0.
    for bad_bar in [-0.01f32, 1.5] {
        let xp = SetExperienceS2C {
            experience_bar: bad_bar,
            level: 1,
            total_experience: 10,
        };
        assert_eq!(
            SetExperienceS2C::decode(&xp.encode()),
            Err(ProtoError::InvalidData)
        );
    }
    assert_eq!(
        SetExperienceS2C::decode(
            &SetExperienceS2C {
                experience_bar: 0.5,
                level: -1,
                total_experience: 10,
            }
            .encode()
        ),
        Err(ProtoError::InvalidData)
    );
    assert_eq!(
        SetExperienceS2C::decode(
            &SetExperienceS2C {
                experience_bar: 0.5,
                level: 1,
                total_experience: -1,
            }
            .encode()
        ),
        Err(ProtoError::InvalidData)
    );

    // Health food >= 0, SpawnEntity entity_type >= 0.
    assert_eq!(
        SetHealthS2C::decode(
            &SetHealthS2C {
                health: 20.0,
                food: -1,
                saturation: 5.0,
            }
            .encode()
        ),
        Err(ProtoError::InvalidData)
    );
    assert_eq!(
        SpawnEntityS2C::decode(
            &SpawnEntityS2C {
                entity_id: 1,
                entity_uuid: uuid(1),
                entity_type: -1,
                x: 0.0,
                y: 0.0,
                z: 0.0,
                pitch: 0,
                yaw: 0,
                head_yaw: 0,
                data: 0,
                vel_x: 0,
                vel_y: 0,
                vel_z: 0,
            }
            .encode()
        ),
        Err(ProtoError::InvalidData)
    );

    // Unsupported PlayerInfoUpdateS2C action bits.
    for bad_actions in [0x02u8, 0x20, 0x40, 0x80] {
        let mut w = WireWriter::new();
        w.write_u8(bad_actions);
        w.write_varint(0);
        assert_eq!(
            PlayerInfoUpdateS2C::decode(&w.into_bytes()),
            Err(ProtoError::InvalidData)
        );
    }

    // Negative counts in list packets.
    let mut neg_varint = WireWriter::new();
    neg_varint.write_varint(-1);
    let neg_bytes = neg_varint.into_bytes();
    assert_eq!(
        PlayerInfoRemoveS2C::decode(&neg_bytes),
        Err(ProtoError::InvalidData)
    );
    assert_eq!(
        RemoveEntitiesS2C::decode(&neg_bytes),
        Err(ProtoError::InvalidData)
    );
}
