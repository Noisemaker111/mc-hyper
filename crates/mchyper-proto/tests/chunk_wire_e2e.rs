//! End-to-end wire proofs for compression framing, the 1.21.1 terrain
//! and sync packets, and the multi-version protocol adapter. Every
//! packet carries non-zero, negative-including input and asserts exact
//! decode equality plus trailing-byte and truncation rejection.

use std::io::Cursor;

use mchyper_proto::codec::{
    RawFrame, DEFAULT_MAX_PACKET_BYTES, encode_compressed_frame, encode_frame,
    read_compressed_frame_from,
};
use mchyper_proto::packets::{
    BlockUpdate, ChunkDataPacket, ConnectionState, KeepAliveClientbound, KeepAliveServerbound,
    LoginSuccess, Packet, PlayDisconnect, PlayLogin, SetCenterChunk, SetCompression,
    SetPlayerPosition, SynchronizePlayerPosition,
};
use mchyper_proto::version_adapter::{
    CanonicalPacketKind, SupportedProtocol, from_wire_packet_id, wire_packet_id,
};
use mchyper_proto::{ProtoError, decode_varint, encode_varint};

fn assert_packet_roundtrip<P: Packet + PartialEq + std::fmt::Debug>(packet: P) {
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
}

#[test]
fn new_packets_roundtrip_with_nonzero_inputs() {
    // SetCompression (Login 0x03): threshold 256, non-zero.
    assert_eq!(SetCompression::ID, 0x03);
    let compression = SetCompression { threshold: 256 };
    assert_packet_roundtrip(compression);
    let decoded = SetCompression::decode(&compression.encode()).expect("decode");
    assert_eq!(decoded.threshold, 256);

    // ChunkDataPacket (Play 0x27): negative chunk coords, non-empty
    // heightmap/section bytes, block entities, non-zero light masks.
    // Heightmaps are RAW anonymous network NBT (0x0A ... 0x00, no
    // VarInt length prefix): here a compound holding one int tag.
    assert_eq!(ChunkDataPacket::ID, 0x27);
    let chunk = ChunkDataPacket {
        chunk_x: -17,
        chunk_z: 42,
        heightmaps_nbt: vec![0x0A, 0x03, 0x00, 0x01, b'x', 0x00, 0x00, 0x00, 0x05, 0x00],
        section_data: (0..512u32).map(|i| ((i * 31 + 7) % 251) as u8).collect(),
        block_entity_count: 3,
        sky_light_mask: vec![-1, 0x1234_5678_9ABC_DEF0u64.cast_signed()],
        block_light_mask: vec![0x0F0F_0F0F_0F0F_0F0Fu64.cast_signed(), 42],
        empty_sky_light_mask: vec![0x5A5A_5A5A_5A5A_5A5Au64.cast_signed()],
        empty_block_light_mask: vec![7],
        sky_light_arrays: vec![vec![0x11u8; 2048], vec![0x22u8; 2048]],
        block_light_arrays: vec![vec![0x33u8; 2048]],
    };
    assert_packet_roundtrip(chunk.clone());
    let decoded = ChunkDataPacket::decode(&chunk.encode()).expect("decode chunk");
    assert_eq!(decoded.chunk_x, -17);
    assert_eq!(decoded.chunk_z, 42);
    assert_eq!(decoded.heightmaps_nbt, chunk.heightmaps_nbt);
    assert_eq!(decoded.section_data.len(), 512);
    assert_eq!(decoded.block_entity_count, 3);
    assert_eq!(decoded.sky_light_mask, chunk.sky_light_mask);
    assert_eq!(decoded.block_light_mask, chunk.block_light_mask);
    assert_eq!(decoded.empty_sky_light_mask, chunk.empty_sky_light_mask);
    assert_eq!(decoded.empty_block_light_mask, chunk.empty_block_light_mask);
    assert_eq!(decoded.sky_light_arrays, chunk.sky_light_arrays);
    assert_eq!(decoded.block_light_arrays, chunk.block_light_arrays);
    // Raw anonymous NBT: after the 8 coordinate bytes the payload
    // starts directly with 0x0A (no VarInt length prefix byte).
    let encoded = chunk.encode();
    assert_eq!(&encoded[8..8 + chunk.heightmaps_nbt.len()], chunk.heightmaps_nbt.as_slice());
    assert_eq!(encoded[8], 0x0A);
    // Empty heightmaps encode as exactly [0x0A, 0x00].
    let mut empty_nbt_chunk = chunk.clone();
    empty_nbt_chunk.heightmaps_nbt = Vec::new();
    let encoded_empty = empty_nbt_chunk.encode();
    assert_eq!(encoded_empty[8..10], [0x0A, 0x00]);
    let decoded_empty = ChunkDataPacket::decode(&encoded_empty).expect("decode empty nbt");
    assert_eq!(decoded_empty.heightmaps_nbt, vec![0x0A, 0x00]);
    // Negative controls: truncated light array and bad NBT tag.
    let mut truncated_light = encoded.clone();
    truncated_light.truncate(encoded.len() - 100);
    assert!(ChunkDataPacket::decode(&truncated_light).is_err());
    let mut bad_nbt = encoded.clone();
    bad_nbt[8] = 0xFF;
    assert!(ChunkDataPacket::decode(&bad_nbt).is_err());

    // LoginSuccess (Login 0x02): trailing properties=0 VarInt and
    // strict_error_handling=false byte.
    let login_success = LoginSuccess {
        uuid: [7u8; 16],
        username: "Steve".to_owned(),
    };
    let login_encoded = login_success.encode();
    assert_eq!(login_encoded[login_encoded.len() - 2..], [0x00, 0x00]);
    assert_eq!(
        LoginSuccess::decode(&login_encoded).expect("decode login success"),
        login_success
    );
    // Missing strict_error_handling byte is rejected.
    assert!(LoginSuccess::decode(&login_encoded[..login_encoded.len() - 1]).is_err());

    // SetCenterChunk (Play 0x54): VarInt coords, so (0, 0) is the
    // 2-byte encoding [0x00, 0x00], NOT 8 bytes of i32s.
    assert_eq!(SetCenterChunk::ID, 0x54);
    let zero_center = SetCenterChunk {
        chunk_x: 0,
        chunk_z: 0,
    };
    assert_eq!(zero_center.encode(), vec![0x00, 0x00]);
    let center = SetCenterChunk {
        chunk_x: -5,
        chunk_z: 9,
    };
    assert_packet_roundtrip(center);

    // SynchronizePlayerPosition (Play 0x40): negative coords/angles.
    assert_eq!(SynchronizePlayerPosition::ID, 0x40);
    let sync = SynchronizePlayerPosition {
        x: -123.25,
        y: 64.5,
        z: 987.75,
        yaw: -179.5,
        pitch: -89.0,
        flags: 0x1F,
        teleport_id: 77,
    };
    assert_packet_roundtrip(sync);
    let decoded = SynchronizePlayerPosition::decode(&sync.encode()).expect("decode sync");
    assert_eq!(decoded.x, -123.25);
    assert_eq!(decoded.yaw, -179.5);
    assert_eq!(decoded.pitch, -89.0);
    assert_eq!(decoded.teleport_id, 77);
}

fn read_one(frame: &[u8], threshold: i32) -> Result<RawFrame, ProtoError> {
    read_compressed_frame_from(
        &mut Cursor::new(frame),
        threshold,
        DEFAULT_MAX_PACKET_BYTES,
    )
}

#[test]
fn compression_framing_below_and_above_threshold() {
    // Below threshold: uncompressed path, declared data_length == 0.
    let small_payload = vec![1u8, 2, 3, 4, 5];
    let small = encode_compressed_frame(0x27, &small_payload, 256).expect("encode small");
    let (frame_len, used) = decode_varint(&small).expect("frame len");
    let (data_length, used2) = decode_varint(&small[used..]).expect("data length");
    assert!(frame_len > 0);
    assert_eq!(data_length, 0);
    assert_eq!(used + used2 + 1 + small_payload.len(), small.len());
    assert_eq!(
        read_one(&small, 256).expect("read small"),
        RawFrame {
            packet_id: 0x27,
            payload: small_payload.clone(),
        }
    );

    // Negative threshold disables compression: identical to plain framing.
    let plain = encode_compressed_frame(0x27, &small_payload, -1).expect("encode plain");
    assert_eq!(plain, encode_frame(0x27, &small_payload));
    assert_eq!(
        read_one(&plain, -1).expect("read plain"),
        RawFrame {
            packet_id: 0x27,
            payload: small_payload,
        }
    );

    // Above threshold: realistic 8 KiB chunk-like payload compresses to
    // under 25% of the uncompressed frame and decodes bit-identically.
    let big_payload: Vec<u8> = (0..8192u32).map(|i| ((i / 64) % 7) as u8).collect();
    let compressed = encode_compressed_frame(0x27, &big_payload, 256).expect("encode big");
    let uncompressed = encode_frame(0x27, &big_payload);
    let ratio = compressed.len() as f64 / uncompressed.len() as f64;
    println!(
        "compression: compressed={} uncompressed={} ratio={ratio:.4}",
        compressed.len(),
        uncompressed.len()
    );
    assert!(
        compressed.len() * 4 < uncompressed.len(),
        "compressed frame must be < 25% of uncompressed: {ratio:.4}"
    );
    assert_eq!(
        read_one(&compressed, 256).expect("read big"),
        RawFrame {
            packet_id: 0x27,
            payload: big_payload.clone(),
        }
    );

    // Corrupt zlib stream: hand-built frame with a bogus declared size
    // and non-zlib garbage as the compressed body.
    let garbage = vec![0xFFu8; 32];
    let mut corrupt_body = encode_varint(8192);
    corrupt_body.extend_from_slice(&garbage);
    let mut corrupt = encode_varint(i32::try_from(corrupt_body.len()).expect("body len"));
    corrupt.extend_from_slice(&corrupt_body);
    assert_eq!(read_one(&corrupt, 256), Err(ProtoError::InvalidData));

    // Declared-size mismatch: take the valid compressed frame, shrink
    // the declared data_length by one (keeping the same zlib body).
    let (valid_frame_len, len_used) = decode_varint(&compressed).expect("valid len");
    assert_eq!(valid_frame_len.cast_unsigned() as usize + len_used, compressed.len());
    let (declared, decl_used) = decode_varint(&compressed[len_used..]).expect("declared");
    assert_eq!(decl_used, encode_varint(declared).len());
    let zlib_body = &compressed[len_used + decl_used..];
    let mut mismatch_body = encode_varint(declared - 1);
    mismatch_body.extend_from_slice(zlib_body);
    let mut mismatch = encode_varint(i32::try_from(mismatch_body.len()).expect("mismatch len"));
    mismatch.extend_from_slice(&mismatch_body);
    assert_eq!(read_one(&mismatch, 256), Err(ProtoError::InvalidData));

    // Negative declared data_length fails closed.
    let mut negative_body = encode_varint(-1);
    negative_body.extend_from_slice(b"payload");
    let mut negative = encode_varint(i32::try_from(negative_body.len()).expect("negative len"));
    negative.extend_from_slice(&negative_body);
    assert_eq!(read_one(&negative, 256), Err(ProtoError::InvalidData));
}

#[test]
fn multi_version_adapter_is_bijective_and_matches_1_21_1_packets() {
    // Wire numbers resolve both ways for all four supported versions.
    for (proto, wire) in [
        (SupportedProtocol::V1_7_10, 5),
        (SupportedProtocol::V1_12_2, 340),
        (SupportedProtocol::V1_20_1, 763),
        (SupportedProtocol::V1_21_1, 767),
    ] {
        assert_eq!(SupportedProtocol::from_wire_version(wire), Some(proto));
        assert_eq!(proto.wire_version(), wire);
    }
    assert_eq!(SupportedProtocol::from_wire_version(999), None);
    assert_eq!(SupportedProtocol::from_wire_version(-1), None);

    // Bijection: every kind round-trips through its wire id per version.
    for proto in SupportedProtocol::ALL {
        for kind in CanonicalPacketKind::ALL {
            let id = wire_packet_id(proto, kind);
            assert_eq!(
                from_wire_packet_id(proto, kind.connection_state(), id, kind.is_clientbound()),
                Some(kind),
                "{proto:?} {kind:?} id {id:#04X} must round-trip"
            );
        }
        // Unknown id, wrong state, and wrong direction all resolve to None.
        assert_eq!(
            from_wire_packet_id(proto, ConnectionState::Play, 0x7E, true),
            None
        );
        let chunk_id = wire_packet_id(proto, CanonicalPacketKind::ChunkData);
        assert_eq!(
            from_wire_packet_id(proto, ConnectionState::Login, chunk_id, true),
            None
        );
        assert_eq!(
            from_wire_packet_id(proto, ConnectionState::Play, chunk_id, false),
            None
        );
    }

    // 1.21.1: adapter ids equal the typed packet consts in packets.rs.
    let p = SupportedProtocol::V1_21_1;
    assert_eq!(wire_packet_id(p, CanonicalPacketKind::LoginSuccess), LoginSuccess::ID);
    assert_eq!(wire_packet_id(p, CanonicalPacketKind::PlayLogin), PlayLogin::ID);
    assert_eq!(
        wire_packet_id(p, CanonicalPacketKind::KeepAliveS2C),
        KeepAliveClientbound::ID
    );
    assert_eq!(
        wire_packet_id(p, CanonicalPacketKind::KeepAliveC2S),
        KeepAliveServerbound::ID
    );
    assert_eq!(
        wire_packet_id(p, CanonicalPacketKind::ChunkData),
        ChunkDataPacket::ID
    );
    assert_eq!(wire_packet_id(p, CanonicalPacketKind::BlockUpdate), BlockUpdate::ID);
    assert_eq!(
        wire_packet_id(p, CanonicalPacketKind::PlayerPositionS2C),
        SynchronizePlayerPosition::ID
    );
    assert_eq!(
        wire_packet_id(p, CanonicalPacketKind::PlayerMoveC2S),
        SetPlayerPosition::ID
    );
    assert_eq!(
        wire_packet_id(p, CanonicalPacketKind::PlayDisconnect),
        PlayDisconnect::ID
    );

    // Spot-check the exact older-version ids.
    assert_eq!(wire_packet_id(SupportedProtocol::V1_20_1, CanonicalPacketKind::ChunkData), 0x24);
    assert_eq!(wire_packet_id(SupportedProtocol::V1_12_2, CanonicalPacketKind::ChunkData), 0x20);
    assert_eq!(wire_packet_id(SupportedProtocol::V1_7_10, CanonicalPacketKind::ChunkData), 0x21);
    assert_eq!(wire_packet_id(SupportedProtocol::V1_7_10, CanonicalPacketKind::PlayDisconnect), 0x40);
}
