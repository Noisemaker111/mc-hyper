//! Anti-Goodharting wire compliance for the exact Vanilla 1.21.1
//! Configuration and Play packets in `vanilla_1_21_1`. Every packet
//! round-trips non-zero, negative, and boundary input through
//! encode -> decode -> equality, and truncated or trailing-garbage
//! input is rejected.

use mchyper_proto::ProtoError;
use mchyper_proto::codec::BlockPos;
use mchyper_proto::packets::Packet;
use mchyper_proto::vanilla_1_21_1::{
    AcknowledgeBlockChangeS2C, ChatCommandC2S, ChunkBatchFinishedS2C, ChunkBatchReceivedC2S,
    ChunkBatchStartS2C, ConfirmTeleportationC2S, GAME_EVENT_START_WAITING_FOR_LEVEL_CHUNKS,
    GameEventS2C, KnownPack, PlayKeepAliveC2S, PlayKeepAliveS2C, PlayerActionC2S, RegistryDataS2C,
    RegistryEntry, SelectKnownPacksC2S, SelectKnownPacksS2C, SetDefaultSpawnPositionS2C,
    SetHeldItemS2C, SetPlayerPositionAndRotationC2S, SystemChatMessageS2C, TagEntry, UpdateTagsS2C,
    UseItemOnC2S, VanillaPlayLoginS2C, full_vanilla_1_21_1_registries,
    minimal_vanilla_1_21_1_registries, validate_anonymous_nbt,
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

fn assert_sub<T: PartialEq + std::fmt::Debug>(
    label: &str,
    value: T,
    encoded: Vec<u8>,
    decode: fn(&[u8]) -> Result<T, ProtoError>,
) {
    assert_eq!(decode(&encoded).expect(label), value, "{label}");
    let mut trailing = encoded.clone();
    trailing.push(0xA5);
    assert_eq!(decode(&trailing), Err(ProtoError::TrailingBytes));
    let mut truncated = encoded;
    truncated.pop();
    assert!(
        decode(&truncated).is_err(),
        "truncated input must be rejected"
    );
    assert!(decode(&[]).is_err(), "empty input must be rejected");
}

fn sample_packs() -> Vec<KnownPack> {
    vec![
        KnownPack {
            namespace: "minecraft".to_owned(),
            id: "core".to_owned(),
            version: "1.21.1".to_owned(),
        },
        KnownPack {
            namespace: "example".to_owned(),
            id: "feature:ünïcode-世界".to_owned(),
            version: "-42.0.1".to_owned(),
        },
    ]
}

#[test]
fn packet_ids_are_exact_1_21_1() {
    assert_eq!(SelectKnownPacksS2C::ID, 0x0E);
    assert_eq!(SelectKnownPacksC2S::ID, 0x07);
    assert_eq!(RegistryDataS2C::ID, 0x07);
    assert_eq!(UpdateTagsS2C::ID, 0x0D);
    assert_eq!(VanillaPlayLoginS2C::ID, 0x2B);
    assert_eq!(PlayerActionC2S::ID, 0x24);
    assert_eq!(UseItemOnC2S::ID, 0x38);
    assert_eq!(AcknowledgeBlockChangeS2C::ID, 0x05);
    assert_eq!(SystemChatMessageS2C::ID, 0x6C);
    assert_eq!(ChatCommandC2S::ID, 0x04);
    assert_eq!(SetPlayerPositionAndRotationC2S::ID, 0x1B);
    assert_eq!(GameEventS2C::ID, 0x22);
    assert_eq!(ChunkBatchStartS2C::ID, 0x0D);
    assert_eq!(ChunkBatchFinishedS2C::ID, 0x0C);
    assert_eq!(ChunkBatchReceivedC2S::ID, 0x08);
    assert_eq!(ConfirmTeleportationC2S::ID, 0x00);
    assert_eq!(SetDefaultSpawnPositionS2C::ID, 0x56);
    assert_eq!(SetHeldItemS2C::ID, 0x53);
    assert_eq!(PlayKeepAliveS2C::ID, 0x26);
    assert_eq!(PlayKeepAliveC2S::ID, 0x18);
    assert_eq!(GAME_EVENT_START_WAITING_FOR_LEVEL_CHUNKS, 13);
}

#[test]
fn configuration_packets_roundtrip_with_nonzero_inputs() {
    let pack = KnownPack {
        namespace: "minecraft".to_owned(),
        id: "core".to_owned(),
        version: "21.1".to_owned(),
    };
    assert_sub("known_pack", pack.clone(), pack.encode(), KnownPack::decode);

    let s2c = SelectKnownPacksS2C {
        packs: sample_packs(),
    };
    assert_packet(s2c.clone());
    let decoded = SelectKnownPacksS2C::decode(&s2c.encode()).expect("decode");
    assert_eq!(decoded.packs.len(), 2);
    assert_eq!(decoded.packs[1].version, "-42.0.1");

    let c2s = SelectKnownPacksC2S {
        packs: sample_packs(),
    };
    assert_packet(c2s);

    // Registry entries: one with data, one without, one with a nested
    // compound/list payload the anonymous-NBT walker must skip exactly.
    let nested = vec![
        0x0A, 0x08, 0x00, 0x04, b't', b'e', b'x', b't', 0x00, 0x05, b'h', b'e', b'l', b'l', b'o',
        0x09, 0x00, 0x03, b'l', b's', b't', 0x03, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x07,
        0x00, 0x00, 0x00, 0x09, 0x0A, 0x00, 0x01, b'b', 0x01, 0x00, 0x01, b'c', 0x7F, 0x00, 0x00,
    ];
    let with_data = RegistryEntry {
        id: "minecraft:overworld".to_owned(),
        nbt_data: Some(nested.clone()),
    };
    assert_sub(
        "registry_entry",
        with_data.clone(),
        with_data.encode(),
        RegistryEntry::decode,
    );

    let registry = RegistryDataS2C {
        registry_id: "minecraft:dimension_type".to_owned(),
        entries: vec![
            with_data,
            RegistryEntry {
                id: "minecraft:the_nether".to_owned(),
                nbt_data: None,
            },
            RegistryEntry {
                id: "example:empty".to_owned(),
                nbt_data: Some(vec![0x0A, 0x00]),
            },
        ],
    };
    assert_packet(registry.clone());
    let decoded = RegistryDataS2C::decode(&registry.encode()).expect("decode registry");
    assert_eq!(decoded.registry_id, "minecraft:dimension_type");
    assert_eq!(decoded.entries[0].nbt_data, Some(nested));
    assert_eq!(decoded.entries[1].nbt_data, None);
    assert_eq!(decoded.entries[2].nbt_data, Some(vec![0x0A, 0x00]));

    // Bad anonymous NBT (not a root compound) must fail closed.
    let mut bad = RegistryDataS2C {
        registry_id: "minecraft:wolf_variant".to_owned(),
        entries: vec![RegistryEntry {
            id: "x:y".to_owned(),
            nbt_data: Some(vec![0x08, 0x00, 0x01, b'a', 0x00]),
        }],
    }
    .encode();
    assert!(
        RegistryDataS2C::decode(&bad).is_err(),
        "non-compound root rejected"
    );
    bad.pop();
    assert!(RegistryDataS2C::decode(&bad).is_err());

    let tag = TagEntry {
        name: "minecraft:mineable/pickaxe".to_owned(),
        ids: vec![0, -1, 7, 123_456],
    };
    assert_sub("tag_entry", tag.clone(), tag.encode(), TagEntry::decode);

    let tags = UpdateTagsS2C {
        registries: vec![
            (
                "minecraft:block".to_owned(),
                vec![
                    tag,
                    TagEntry {
                        name: "empty_tag".to_owned(),
                        ids: Vec::new(),
                    },
                ],
            ),
            (
                "minecraft:item".to_owned(),
                vec![TagEntry {
                    name: "minecraft:swords".to_owned(),
                    ids: vec![-512, 1024],
                }],
            ),
        ],
    };
    assert_packet(tags);
}

#[test]
fn minimal_registries_cover_all_five_required_with_anonymous_nbt() {
    let registries = minimal_vanilla_1_21_1_registries();
    let ids: Vec<&str> = registries.iter().map(|r| r.registry_id.as_str()).collect();
    assert_eq!(
        ids,
        vec![
            "minecraft:dimension_type",
            "minecraft:worldgen/biome",
            "minecraft:damage_type",
            "minecraft:wolf_variant",
            "minecraft:painting_variant",
        ]
    );
    for registry in &registries {
        assert!(!registry.entries.is_empty(), "{}", registry.registry_id);
        for entry in &registry.entries {
            let nbt = entry.nbt_data.as_ref().expect("minimal entries carry data");
            assert_eq!(
                nbt.first(),
                Some(&0x0A),
                "{}: {}",
                registry.registry_id,
                entry.id
            );
            assert_eq!(
                nbt.last(),
                Some(&0x00),
                "{}: {}",
                registry.registry_id,
                entry.id
            );
        }
        assert_packet(registry.clone());
    }
}

#[test]
fn vanilla_play_login_roundtrips_full_layout() {
    let login = VanillaPlayLoginS2C {
        entity_id: -77,
        is_hardcore: true,
        dimension_names: vec![
            "minecraft:overworld".to_owned(),
            "minecraft:the_nether".to_owned(),
            "example:ünïcode".to_owned(),
        ],
        max_players: 20,
        view_distance: 10,
        simulation_distance: 8,
        reduced_debug_info: true,
        enable_respawn_screen: false,
        do_limited_crafting: true,
        dimension_type_id: 3,
        dimension_name: "minecraft:overworld".to_owned(),
        hashed_seed: -0x0123_4567_89AB_CDEF_i64,
        game_mode: 1,
        previous_game_mode: -1,
        is_debug: false,
        is_flat: true,
        has_death_location: false,
        portal_cooldown: 300,
        enforces_secure_chat: true,
    };
    assert_packet(login.clone());
    let decoded = VanillaPlayLoginS2C::decode(&login.encode()).expect("decode login");
    assert_eq!(decoded.entity_id, -77);
    assert_eq!(decoded.dimension_names.len(), 3);
    assert_eq!(decoded.hashed_seed, -0x0123_4567_89AB_CDEF_i64);
    assert_ne!(decoded.hashed_seed, 0);
    assert_eq!(decoded.previous_game_mode, -1);
    assert_eq!(decoded.dimension_type_id, 3);

    // Boundary variant: empty dimension list, extreme ids, other flags.
    let edge = VanillaPlayLoginS2C {
        entity_id: i32::MAX,
        is_hardcore: false,
        dimension_names: Vec::new(),
        max_players: -5,
        view_distance: 2,
        simulation_distance: 0,
        reduced_debug_info: false,
        enable_respawn_screen: true,
        do_limited_crafting: false,
        dimension_type_id: -1,
        dimension_name: "minecraft:the_end".to_owned(),
        hashed_seed: i64::MIN,
        game_mode: 3,
        previous_game_mode: 2,
        is_debug: true,
        is_flat: false,
        has_death_location: true,
        portal_cooldown: -99,
        enforces_secure_chat: false,
    };
    assert_packet(edge);
}

#[test]
fn gameplay_packets_roundtrip_with_negative_and_boundary_inputs() {
    let pos = BlockPos::new(-512, -64, 1024);
    for status in [0, 1, 2, 3, 4, 5, 6, -1] {
        assert_packet(PlayerActionC2S {
            status,
            location: pos,
            face: 5,
            sequence: 0x12_3456,
        });
    }
    let action = PlayerActionC2S {
        status: 0,
        location: pos,
        face: 255,
        sequence: -777,
    };
    let decoded = PlayerActionC2S::decode(&action.encode()).expect("decode action");
    assert_eq!(decoded.location, BlockPos::new(-512, -64, 1024));
    assert_eq!(decoded.location.x, -512);
    assert_eq!(decoded.location.y, -64);
    assert_eq!(decoded.location.z, 1024);

    let use_item = UseItemOnC2S {
        hand: 1,
        location: BlockPos::new(-512, -64, 1024),
        face: -3,
        cursor_x: 0.375,
        cursor_y: -0.5,
        cursor_z: 0.9375,
        inside_block: true,
        sequence: 42,
    };
    assert_packet(use_item);
    let decoded = UseItemOnC2S::decode(&use_item.encode()).expect("decode use");
    assert_eq!(decoded.hand, 1);
    assert_eq!(decoded.cursor_x, 0.375);
    assert!(decoded.inside_block);

    assert_packet(AcknowledgeBlockChangeS2C { sequence: -1 });
    assert_packet(AcknowledgeBlockChangeS2C { sequence: 987_654 });

    let command = ChatCommandC2S {
        command: "say héllo 世界 🎉".to_owned(),
    };
    assert_packet(command.clone());
    let decoded = ChatCommandC2S::decode(&command.encode()).expect("decode command");
    assert_eq!(decoded.command, "say héllo 世界 🎉");
    assert!(
        decoded.command.len() > "say ".len(),
        "non-ASCII bytes present"
    );

    let movement = SetPlayerPositionAndRotationC2S {
        x: -123.25,
        y: -64.0,
        z: 987.75,
        yaw: -179.5,
        pitch: -89.0,
        on_ground: false,
    };
    assert_packet(movement);
    let decoded = SetPlayerPositionAndRotationC2S::decode(&movement.encode()).expect("decode move");
    assert_eq!(decoded.x, -123.25);
    assert_eq!(decoded.yaw, -179.5);
    assert_eq!(decoded.pitch, -89.0);
    assert!(!decoded.on_ground);
}

#[test]
fn system_chat_plain_text_is_valid_anonymous_nbt() {
    for (msg, overlay) in [("hello", false), ("héllo 世界", true), ("", false)] {
        let chat = SystemChatMessageS2C::from_plain_text(msg, overlay);
        assert_eq!(chat.content_nbt.first(), Some(&0x0A));
        assert_eq!(chat.content_nbt[1], 0x08);
        assert_eq!(chat.content_nbt.last(), Some(&0x00));
        assert_eq!(chat.overlay, overlay);
        assert_packet(chat.clone());
        let decoded = SystemChatMessageS2C::decode(&chat.encode()).expect("decode chat");
        assert_eq!(decoded, chat);
    }

    let unicode = SystemChatMessageS2C::from_plain_text("héllo 世界", true);
    let needle: &[u8] = "世界".as_bytes();
    assert!(
        unicode
            .content_nbt
            .windows(needle.len())
            .any(|w| w == needle),
        "non-ASCII text bytes must be in the NBT payload"
    );

    // Hand-built truncated / corrupt NBT must fail closed.
    let mut corrupt = SystemChatMessageS2C::from_plain_text("hello", false).encode();
    corrupt[0] = 0x08;
    assert!(SystemChatMessageS2C::decode(&corrupt).is_err());
}

#[test]
fn new_play_packets_roundtrip_with_boundary_inputs() {
    let game = GameEventS2C {
        event: GAME_EVENT_START_WAITING_FOR_LEVEL_CHUNKS,
        value: 0.0,
    };
    assert_packet(game);
    let decoded = GameEventS2C::decode(&game.encode()).expect("decode game event");
    assert_eq!(decoded.event, 13);
    assert_eq!(decoded.value, 0.0);
    assert_packet(GameEventS2C {
        event: 255,
        value: -12.5,
    });

    // Zero-byte payload: empty is valid, any byte is trailing.
    assert!(ChunkBatchStartS2C.encode().is_empty());
    assert_eq!(
        ChunkBatchStartS2C::decode(&[]).expect("decode batch start"),
        ChunkBatchStartS2C
    );
    assert_eq!(
        ChunkBatchStartS2C::decode(&[0x00]),
        Err(ProtoError::TrailingBytes)
    );

    for size in [0, 1, 10, i32::MAX] {
        assert_packet(ChunkBatchFinishedS2C { batch_size: size });
    }
    for rate in [0.0, 0.5, 12.25] {
        assert_packet(ChunkBatchReceivedC2S {
            chunks_per_tick: rate,
        });
    }
    for teleport_id in [0, -1, 987_654, i32::MIN] {
        assert_packet(ConfirmTeleportationC2S { teleport_id });
    }

    let spawn = SetDefaultSpawnPositionS2C {
        location: BlockPos::new(-33_554_431, -64, 33_554_431),
        angle: -179.5,
    };
    assert_packet(spawn);
    let decoded = SetDefaultSpawnPositionS2C::decode(&spawn.encode()).expect("decode spawn");
    assert_eq!(
        decoded.location,
        BlockPos::new(-33_554_431, -64, 33_554_431)
    );
    assert_eq!(decoded.location.x, -33_554_431);
    assert_eq!(decoded.location.y, -64);
    assert_eq!(decoded.location.z, 33_554_431);
    assert_eq!(decoded.angle, -179.5);

    for slot in [0_u8, 4, 8] {
        assert_packet(SetHeldItemS2C { slot });
    }
    let decoded =
        SetHeldItemS2C::decode(&SetHeldItemS2C { slot: 8 }.encode()).expect("decode held");
    assert_eq!(decoded.slot, 8);

    for keep_alive_id in [0_i64, -1, i64::MIN, i64::MAX, -0x0123_4567_89AB_CDEF] {
        assert_packet(PlayKeepAliveS2C { keep_alive_id });
        assert_packet(PlayKeepAliveC2S { keep_alive_id });
    }
    let decoded = PlayKeepAliveS2C::decode(&PlayKeepAliveS2C { keep_alive_id: -42 }.encode())
        .expect("decode keepalive");
    assert_eq!(decoded.keep_alive_id, -42);
}

#[test]
fn new_play_packets_reject_invalid_data() {
    // Slot 9 is outside the hotbar.
    assert_eq!(SetHeldItemS2C::decode(&[9]), Err(ProtoError::InvalidData));
    assert_eq!(SetHeldItemS2C::decode(&[255]), Err(ProtoError::InvalidData));

    // NaN, negative, and infinite chunk rates.
    for bad in [f32::NAN, -1.0, f32::INFINITY, f32::NEG_INFINITY] {
        let raw = bad.to_be_bytes();
        assert_eq!(
            ChunkBatchReceivedC2S::decode(&raw),
            Err(ProtoError::InvalidData),
            "{bad}"
        );
        assert!(
            ChunkBatchReceivedC2S::decode(
                &ChunkBatchReceivedC2S {
                    chunks_per_tick: bad
                }
                .encode()
            )
            .is_err()
        );
    }

    // Negative batch size (VarInt -1 == 0xFF 0xFF 0xFF 0xFF 0x0F).
    assert_eq!(
        ChunkBatchFinishedS2C::decode(&[0xFF, 0xFF, 0xFF, 0xFF, 0x0F]),
        Err(ProtoError::InvalidData)
    );
    assert!(
        ChunkBatchFinishedS2C::decode(&ChunkBatchFinishedS2C { batch_size: -1 }.encode()).is_err()
    );

    // Truncated / trailing on every new packet (assert_packet covers
    // all but the zero-byte ChunkBatchStart, handled above).
    assert_packet(GameEventS2C {
        event: 13,
        value: 1.5,
    });
    assert_packet(ChunkBatchFinishedS2C { batch_size: 3 });
    assert_packet(ChunkBatchReceivedC2S {
        chunks_per_tick: 1.0,
    });
    assert_packet(ConfirmTeleportationC2S { teleport_id: 7 });
    assert_packet(SetDefaultSpawnPositionS2C {
        location: BlockPos::new(1, 64, -2),
        angle: 90.0,
    });
    assert_packet(SetHeldItemS2C { slot: 0 });
    assert_packet(PlayKeepAliveS2C { keep_alive_id: 9 });
    assert_packet(PlayKeepAliveC2S { keep_alive_id: -9 });
}

#[test]
fn full_registries_cover_all_eleven_with_valid_anonymous_nbt() {
    let registries = full_vanilla_1_21_1_registries();
    assert_eq!(registries.len(), 11);
    let ids: Vec<&str> = registries.iter().map(|r| r.registry_id.as_str()).collect();
    assert_eq!(
        ids,
        vec![
            "minecraft:dimension_type",
            "minecraft:worldgen/biome",
            "minecraft:damage_type",
            "minecraft:wolf_variant",
            "minecraft:painting_variant",
            "minecraft:chat_type",
            "minecraft:trim_pattern",
            "minecraft:trim_material",
            "minecraft:banner_pattern",
            "minecraft:enchantment",
            "minecraft:jukebox_song",
        ]
    );

    let total_entries: usize = registries.iter().map(|r| r.entries.len()).sum();
    assert_eq!(total_entries, 27);
    let damage = registries
        .iter()
        .find(|r| r.registry_id == "minecraft:damage_type")
        .expect("damage_type registry");
    assert_eq!(damage.entries.len(), 17);
    let damage_ids: Vec<&str> = damage.entries.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(
        damage_ids,
        vec![
            "minecraft:generic",
            "minecraft:in_fire",
            "minecraft:on_fire",
            "minecraft:lava",
            "minecraft:fall",
            "minecraft:drown",
            "minecraft:starve",
            "minecraft:cactus",
            "minecraft:out_of_world",
            "minecraft:player_attack",
            "minecraft:mob_attack",
            "minecraft:arrow",
            "minecraft:explosion",
            "minecraft:magic",
            "minecraft:wither",
            "minecraft:dragon_breath",
            "minecraft:generic_kill",
        ]
    );

    for registry in &registries {
        assert!(!registry.entries.is_empty(), "{}", registry.registry_id);
        for entry in &registry.entries {
            let nbt = entry.nbt_data.as_ref().expect("full entries carry data");
            assert_eq!(
                nbt.first(),
                Some(&0x0A),
                "{}: {}",
                registry.registry_id,
                entry.id
            );
            validate_anonymous_nbt(nbt).unwrap_or_else(|e| {
                panic!(
                    "{}: {} invalid anonymous NBT: {e:?}",
                    registry.registry_id, entry.id
                )
            });
        }
        // Exact wire round-trip: decode(encode) == value, re-encode equal.
        let encoded = registry.encode();
        let decoded = RegistryDataS2C::decode(&encoded).expect("decode full registry");
        assert_eq!(&decoded, registry);
        assert_eq!(decoded.encode(), encoded);
        assert_packet(registry.clone());
    }

    // validate_anonymous_nbt rejects trailing, truncated, non-compound.
    let sample = registries[0].entries[0].nbt_data.as_ref().expect("nbt");
    let mut trailing = sample.clone();
    trailing.push(0x00);
    assert_eq!(
        validate_anonymous_nbt(&trailing),
        Err(ProtoError::TrailingBytes)
    );
    let mut truncated = sample.clone();
    truncated.pop();
    assert!(validate_anonymous_nbt(&truncated).is_err());
    assert!(validate_anonymous_nbt(&[0x08, 0x00]).is_err());
    assert!(validate_anonymous_nbt(&[]).is_err());
}
