//! Anti-Goodharting coverage: every packet round-trips non-zero,
//! negative, boundary, and non-ASCII inputs, then a live TCP loopback
//! E2E proves status -> login -> config -> play -> keep-alive ->
//! move -> block mutation against real server state, in <500ms.

use std::io::{Cursor, Write as _};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use mchyper_proto::ProtoError;
use mchyper_proto::codec::{
    BlockPos, WireReader, WireWriter, decode_varlong, encode_frame, encode_varlong,
    read_frame_from,
};
use mchyper_proto::loopback::{HeadlessClient, LOOPBACK_KEEP_ALIVE_ID, LoopbackServer};
use mchyper_proto::packets::{
    AcknowledgeFinishConfiguration, BlockUpdate, ClientInformation, ConnectionState,
    FinishConfiguration, Handshake, KeepAliveClientbound, KeepAliveServerbound, LoginAcknowledged,
    LoginStart, LoginSuccess, Packet, PingRequest, PlayDisconnect, PlayLogin, PongResponse,
    ProtocolVersion, SetBlockAction, SetPlayerPosition, StatusRequest, StatusResponse,
};

const NONZERO_UUID: [u8; 16] = [
    0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x18, 0x29, 0x3A, 0x4B, 0x5C, 0x6D, 0x7E, 0x8F, 0xA0,
];

fn roundtrip<P: Packet + PartialEq + std::fmt::Debug>(packet: P) {
    let encoded = packet.encode();
    let decoded = P::decode(&encoded).expect("decode");
    assert_eq!(decoded, packet);
    // Strict trailing-bytes rejection.
    let mut bloated = encoded.clone();
    bloated.push(0x7F);
    assert_eq!(
        P::decode(&bloated),
        Err(ProtoError::TrailingBytes),
        "trailing bytes must be rejected"
    );
    // Truncation rejection (every non-empty packet).
    if !encoded.is_empty() {
        assert!(
            P::decode(&encoded[..encoded.len() - 1]).is_err(),
            "truncated payload must be rejected"
        );
    }
}

#[test]
fn block_pos_pack_unpack_boundaries() {
    for pos in [
        BlockPos::new(-1234, -64, 98_765),
        BlockPos::new(-3, 64, 19),
        BlockPos::new(33_554_431, 2_047, -33_554_432),
        BlockPos::new(-33_554_432, -2_048, 33_554_431),
        BlockPos::new(-1, -1, -1),
        BlockPos::new(30_000_000, 320, -30_000_000),
    ] {
        assert_eq!(BlockPos::unpack(pos.pack()), pos, "pack round-trip {pos:?}");
        let mut w = WireWriter::new();
        w.write_block_pos(pos);
        let mut r = WireReader::new(w.as_slice());
        assert_eq!(r.read_block_pos().expect("read_block_pos"), pos);
        r.ensure_done().expect("done");
    }
    // Exact known packing: x=0,y=0,z=0 -> 0; y=-1 -> low 12 bits all set.
    assert_eq!(BlockPos::new(0, 0, 0).pack(), 0);
    assert_eq!(BlockPos::new(0, -1, 0).pack() & 0xFFF, 0xFFF);
}

#[test]
fn wire_primitives_roundtrip() {
    let mut w = WireWriter::new();
    w.write_bool(true);
    w.write_bool(false);
    w.write_u8(0xAB);
    w.write_i16(-12_345);
    w.write_u16(65_535);
    w.write_i32(-2_000_000_000);
    w.write_i64(-9_876_543_210_123_456);
    w.write_f32(-0.75);
    w.write_f64(108.75);
    w.write_varint(-300);
    w.write_varlong(i64::MIN);
    w.write_varlong(i64::MAX);
    w.write_string("héllo — déjà vu 🎮 \u{00fc}nïcode");
    w.write_uuid(&NONZERO_UUID);
    w.write_byte_slice(&[0xDE, 0xAD, 0xBE, 0xEF, 0x01]);

    let mut r = WireReader::new(w.as_slice());
    assert!(r.read_bool().expect("bool"));
    assert!(!r.read_bool().expect("bool"));
    assert_eq!(r.read_u8().expect("u8"), 0xAB);
    assert_eq!(r.read_i16().expect("i16"), -12_345);
    assert_eq!(r.read_u16().expect("u16"), 65_535);
    assert_eq!(r.read_i32().expect("i32"), -2_000_000_000);
    assert_eq!(r.read_i64().expect("i64"), -9_876_543_210_123_456);
    assert_eq!(r.read_f32().expect("f32").to_bits(), (-0.75f32).to_bits());
    assert_eq!(r.read_f64().expect("f64"), 108.75);
    assert_eq!(r.read_varint().expect("varint"), -300);
    assert_eq!(r.read_varlong().expect("varlong"), i64::MIN);
    assert_eq!(r.read_varlong().expect("varlong"), i64::MAX);
    assert_eq!(
        r.read_string().expect("string"),
        "héllo — déjà vu 🎮 \u{00fc}nïcode"
    );
    assert_eq!(r.read_uuid().expect("uuid"), NONZERO_UUID);
    assert_eq!(
        r.read_byte_slice().expect("bytes"),
        vec![0xDE, 0xAD, 0xBE, 0xEF, 0x01]
    );
    r.ensure_done().expect("done");
}

#[test]
fn wire_reader_rejects_malformed() {
    // Invalid boolean byte.
    assert_eq!(
        WireReader::new(&[2]).read_bool(),
        Err(ProtoError::InvalidData)
    );
    // Truncated fixed-width.
    assert_eq!(
        WireReader::new(&[0x00]).read_i32(),
        Err(ProtoError::Truncated)
    );
    // Invalid UTF-8 in a string.
    let mut w = WireWriter::new();
    w.write_varint(2);
    w.write_raw(&[0xFF, 0xFE]);
    assert_eq!(
        WireReader::new(w.as_slice()).read_string(),
        Err(ProtoError::InvalidUtf8)
    );
    // String over the configured max guard.
    let mut w = WireWriter::new();
    w.write_string("this string is far too long for the tiny guard");
    assert_eq!(
        WireReader::new(w.as_slice()).read_string_with_max(8),
        Err(ProtoError::TooLarge)
    );
    // Negative byte-slice length.
    let mut w = WireWriter::new();
    w.write_varint(-5);
    assert_eq!(
        WireReader::new(w.as_slice()).read_byte_slice(),
        Err(ProtoError::InvalidData)
    );
    // VarLong extremes + overflow.
    for value in [0i64, -1, i64::MIN, i64::MAX, 0x1234_5678_9ABC_DEF0i64] {
        let encoded = encode_varlong(value);
        assert_eq!(decode_varlong(&encoded).expect("varlong"), (value, encoded.len()));
    }
    assert_eq!(
        decode_varlong(&[0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x7F]),
        Err(ProtoError::Overflow)
    );
}

#[test]
fn framing_roundtrips_sequential_frames_and_rejects_oversize() {
    let mut stream_bytes = encode_frame(Handshake::ID, b"\xfb\x02payload-a");
    stream_bytes.extend_from_slice(&encode_frame(BlockUpdate::ID, b"\x00\x01\x02"));
    let mut cursor = Cursor::new(stream_bytes);
    let first = read_frame_from(&mut cursor, 4096).expect("first frame");
    assert_eq!(first.packet_id, Handshake::ID);
    assert_eq!(first.payload, b"\xfb\x02payload-a");
    let second = read_frame_from(&mut cursor, 4096).expect("second frame");
    assert_eq!(second.packet_id, BlockUpdate::ID);
    assert_eq!(second.payload, vec![0x00, 0x01, 0x02]);

    // Oversized declared length rejected without allocating that much.
    let huge = encode_frame(1, &vec![0xAA; 8192]);
    let mut cursor = Cursor::new(huge);
    assert_eq!(
        read_frame_from(&mut cursor, 4096),
        Err(ProtoError::TooLarge)
    );
    // Truncated frame rejected.
    let mut truncated = encode_frame(1, b"hello");
    truncated.truncate(3);
    let mut cursor = Cursor::new(truncated);
    assert!(read_frame_from(&mut cursor, 4096).is_err());
    // Empty stream is a clean Truncated, not a panic.
    let mut cursor = Cursor::new(Vec::new());
    assert_eq!(
        read_frame_from(&mut cursor, 4096),
        Err(ProtoError::Truncated)
    );
}

#[test]
fn every_packet_roundtrips_nonzero_inputs() {
    assert_eq!(ProtocolVersion::default(), ProtocolVersion::V1_21_1);
    assert_eq!(ProtocolVersion::V1_21_1.get(), 767);
    assert_eq!(ConnectionState::Play, ConnectionState::Play);
    assert_ne!(ConnectionState::Status, ConnectionState::Login);

    roundtrip(Handshake {
        protocol_version: 767,
        server_addr: "mc.example.local".to_owned(),
        server_port: 25565,
        next_state: 2,
    });
    roundtrip(Handshake {
        protocol_version: -1,
        server_addr: "münchen.example".to_owned(),
        server_port: 1,
        next_state: 1,
    });
    roundtrip(StatusRequest);
    roundtrip(StatusResponse {
        json: "{\"version\":{\"name\":\"1.21.1 — Ünïcode\",\"protocol\":767},\"motd\":\"héllo\"}"
            .to_owned(),
    });
    roundtrip(PingRequest {
        payload: 0x1234_5678_9ABC_DEF0i64,
    });
    roundtrip(PingRequest { payload: -42 });
    roundtrip(PongResponse {
        payload: 0x1234_5678_9ABC_DEF0i64,
    });
    roundtrip(LoginStart {
        name: "Steve_77".to_owned(),
        uuid: NONZERO_UUID,
    });
    roundtrip(LoginSuccess {
        uuid: NONZERO_UUID,
        username: "Steve_77".to_owned(),
    });
    roundtrip(LoginAcknowledged);
    roundtrip(ClientInformation {
        locale: "en_GB".to_owned(),
        view_distance: 12,
        chat_mode: 1,
        chat_colors: true,
        skin_parts: 0x55,
        main_hand: 1,
    });
    roundtrip(ClientInformation {
        locale: "ja_JP".to_owned(),
        view_distance: 2,
        chat_mode: -1,
        chat_colors: false,
        skin_parts: 0,
        main_hand: 0,
    });
    roundtrip(FinishConfiguration);
    roundtrip(AcknowledgeFinishConfiguration);
    roundtrip(PlayLogin {
        entity_id: 4242,
        hardcore: true,
        dimension_name: "minecraft:the_nether".to_owned(),
        max_players: 100,
        view_distance: 16,
        simulation_distance: 12,
    });
    roundtrip(PlayLogin {
        entity_id: -7,
        hardcore: false,
        dimension_name: "minecraft:overworld".to_owned(),
        max_players: 1,
        view_distance: 2,
        simulation_distance: 2,
    });
    roundtrip(KeepAliveClientbound { id: -9_876_543_210 });
    roundtrip(KeepAliveServerbound { id: i64::MIN });
    roundtrip(SetPlayerPosition {
        x: -42.5,
        y: 71.25,
        z: 108.75,
        on_ground: true,
    });
    roundtrip(BlockUpdate {
        pos: BlockPos::new(-1234, -64, 98_765),
        block_state_id: 12_345,
    });
    roundtrip(SetBlockAction {
        pos: BlockPos::new(-3, 64, 19),
        block_state_id: 42,
    });
    roundtrip(PlayDisconnect {
        reason: "Kicked: räson — ünïcode 🎮".to_owned(),
    });

    // Exact ids called for by the brief.
    assert_eq!(Handshake::ID, 0x00);
    assert_eq!(StatusRequest::ID, 0x00);
    assert_eq!(StatusResponse::ID, 0x00);
    assert_eq!(PingRequest::ID, 0x01);
    assert_eq!(PongResponse::ID, 0x01);
    assert_eq!(LoginStart::ID, 0x00);
    assert_eq!(LoginSuccess::ID, 0x02);
    assert_eq!(LoginAcknowledged::ID, 0x03);
    assert_eq!(ClientInformation::ID, 0x00);
    assert_eq!(FinishConfiguration::ID, 0x03);
    assert_eq!(AcknowledgeFinishConfiguration::ID, 0x03);
    assert_eq!(PlayLogin::ID, 0x2B);
    assert_eq!(KeepAliveClientbound::ID, 0x26);
    assert_eq!(KeepAliveServerbound::ID, 0x18);
    assert_eq!(SetPlayerPosition::ID, 0x1A);
    assert_eq!(BlockUpdate::ID, 0x09);
    assert_eq!(PlayDisconnect::ID, 0x1D);
}

#[test]
fn loopback_e2e_status_login_play_mutation() {
    let server = LoopbackServer::start().expect("server start");
    let started = Instant::now();

    // 1. Status handshake -> JSON -> non-zero ping/pong.
    let mut status_client = HeadlessClient::connect(server.addr()).expect("status connect");
    let ping_payload = 0x1234_5678_9ABC_DEF0i64;
    let status = status_client.status_ping(ping_payload).expect("status ping");
    assert_eq!(status.pong_payload, ping_payload);
    assert!(status.json.contains("\"protocol\":767"), "json: {}", status.json);
    assert!(status.json.contains("1.21.1"), "json: {}", status.json);
    status_client.disconnect();
    drop(status_client);

    // 2+3. Login -> Config -> Play, keep-alive, move, block mutation.
    let mut client = HeadlessClient::connect(server.addr()).expect("play connect");
    let login = client
        .connect_play(
            "Steve_77",
            NONZERO_UUID,
            ClientInformation {
                locale: "en_GB".to_owned(),
                view_distance: 12,
                chat_mode: 1,
                chat_colors: true,
                skin_parts: 0x7F,
                main_hand: 1,
            },
        )
        .expect("connect_play");
    assert_eq!(login.entity_id, 42);
    assert!(!login.hardcore);
    assert_eq!(login.dimension_name, "minecraft:overworld");
    assert_eq!(login.max_players, 20);

    let keep_alive_id = client.expect_keep_alive_and_reply().expect("keep alive");
    assert_eq!(keep_alive_id, LOOPBACK_KEEP_ALIVE_ID);
    assert_ne!(keep_alive_id, 0);

    client.move_to(-42.5, 71.25, 108.75, true).expect("move");

    let mutated_pos = BlockPos::new(-3, 64, 19);
    client
        .request_block_update(mutated_pos, 42)
        .expect("request block update");
    let echoed = client.expect_block_update().expect("block update echoed");
    assert_eq!(echoed.pos, mutated_pos);
    assert_eq!(echoed.block_state_id, 42);

    // Server snapshot proves real mutation server-side.
    let snapshot = server.snapshot().expect("player snapshot");
    assert_eq!(snapshot.username, "Steve_77");
    assert_eq!(snapshot.uuid, NONZERO_UUID);
    assert_eq!(snapshot.entity_id, 42);
    assert_eq!(snapshot.position, (-42.5, 71.25, 108.75));
    assert!(snapshot.on_ground);
    assert!(snapshot.keep_alive_acked);
    assert_eq!(snapshot.last_keep_alive_id, LOOPBACK_KEEP_ALIVE_ID);
    assert_eq!(snapshot.blocks.get(&mutated_pos), Some(&42));

    client.disconnect();
    drop(client);

    // 4. Wrong-state packet rejected cleanly; server stays alive.
    let rejected_before = server.rejected_count();
    {
        let mut raw = TcpStream::connect(server.addr()).expect("raw connect");
        raw.set_read_timeout(Some(Duration::from_secs(2)))
            .expect("timeout");
        let illegal = SetPlayerPosition {
            x: 1.0,
            y: 2.0,
            z: 3.0,
            on_ground: true,
        };
        raw.write_all(&encode_frame(SetPlayerPosition::ID, &illegal.encode()))
            .expect("write illegal");
        raw.flush().expect("flush");
        let result = read_frame_from(&mut raw, 4096);
        assert!(result.is_err(), "wrong-state packet must be rejected: {result:?}");
    }
    assert!(server.rejected_count() > rejected_before);

    // Server still serves a fresh status ping after the rejection.
    let mut survivor = HeadlessClient::connect(server.addr()).expect("survivor connect");
    let after = survivor.status_ping(-777).expect("status after rejection");
    assert_eq!(after.pong_payload, -777);
    survivor.disconnect();

    let elapsed = started.elapsed();
    eprintln!(
        "loopback_e2e elapsed_ms={} status_json_len={}",
        elapsed.as_millis(),
        status.json.len()
    );
    assert!(
        elapsed < Duration::from_millis(500),
        "loopback E2E must finish <500ms, took {elapsed:?}"
    );
}
