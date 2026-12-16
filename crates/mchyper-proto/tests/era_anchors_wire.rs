//! Wire compliance tests for full `1.7.10`–`26.x` protocol era anchors:
//! `ProtocolEra` classification, Minecraft `1.7.10` (protocol `5`, Forge FML),
//! and Minecraft `26.x` modern (`PROTOCOL_26_X = 775` / `>= 770`).
//!
//! Every codec is exercised with non-zero and negative values, frame
//! round-trips, multi-frame session streams, strict JSON parsing, exact wire
//! byte-layout assertions, and fail-closed negative controls (empty input,
//! every truncated prefix, trailing bytes, invalid booleans, invalid counts,
//! invalid UTF-8, and out-of-era protocol versions).

use std::collections::BTreeMap;
use std::io::Cursor;

use mchyper_proto::ProtoError;
use mchyper_proto::codec::{WireWriter, encode_frame, read_frame_from};
use mchyper_proto::era_anchors::{
    ChatMessage1710C2S, ChatMessage1710S2C, ClientInfo26xC2S, FML_HANDSHAKE_MARKER,
    ForgeModInfoEntry, Handshake26x, Handshake1710, JoinGame1710S2C, KeepAlive1710,
    LoginStart26xC2S, LoginStart1710C2S, LoginSuccess26xS2C, LoginSuccess1710S2C, PROTOCOL_1_7_10,
    PROTOCOL_1_8_9, PROTOCOL_1_12_2, PROTOCOL_1_16_5, PROTOCOL_1_18_2, PROTOCOL_1_19_2,
    PROTOCOL_1_20_1, PROTOCOL_1_21_1, PROTOCOL_1_21_4, PROTOCOL_26_X, PROTOCOL_26_X_MIN,
    ProtocolEra, SpawnPosition1710S2C, build_1_7_10_status_json, build_26_x_status_json,
};
use mchyper_proto::packets::Packet;

fn assert_packet_roundtrip<P: Packet + PartialEq + std::fmt::Debug>(packet: &P) {
    let encoded = packet.encode();
    assert!(!encoded.is_empty(), "packet payload must be non-empty");
    let decoded = P::decode(&encoded).expect("decode own payload");
    assert_eq!(&decoded, packet);

    let framed = encode_frame(P::ID, &encoded);
    let mut cursor = Cursor::new(framed);
    let frame = read_frame_from(&mut cursor, 1024 * 1024).expect("read frame");
    assert_eq!(frame.packet_id, P::ID);
    assert_eq!(
        P::decode(&frame.payload).expect("decode framed payload"),
        *packet
    );

    let mut trailing = encoded.clone();
    trailing.push(0x5A);
    assert_eq!(P::decode(&trailing), Err(ProtoError::TrailingBytes));

    assert!(P::decode(&[]).is_err(), "empty buffer must fail closed");
    for len in 0..encoded.len() {
        assert!(
            P::decode(&encoded[..len]).is_err(),
            "truncated buffer at len={len}/{} must fail closed",
            encoded.len()
        );
    }
}

#[derive(Debug, PartialEq)]
enum JsonVal {
    Object(BTreeMap<String, JsonVal>),
    Array(Vec<JsonVal>),
    Str(String),
    Num(i64),
    Bool(bool),
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn parse(input: &'a str) -> Result<JsonVal, String> {
        let mut p = Self {
            bytes: input.as_bytes(),
            pos: 0,
        };
        let val = p.parse_value()?;
        p.skip_ws();
        if p.pos != p.bytes.len() {
            return Err(format!("trailing JSON bytes at {}", p.pos));
        }
        Ok(val)
    }

    fn skip_ws(&mut self) {
        while let Some(&b) = self.bytes.get(self.pos) {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn expect(&mut self, expected: u8) -> Result<(), String> {
        self.skip_ws();
        match self.bytes.get(self.pos) {
            Some(&b) if b == expected => {
                self.pos += 1;
                Ok(())
            }
            other => Err(format!(
                "expected {:?} at {}, got {:?}",
                expected as char, self.pos, other
            )),
        }
    }

    fn parse_value(&mut self) -> Result<JsonVal, String> {
        match self.peek() {
            Some(b'{') => self.parse_object(),
            Some(b'[') => self.parse_array(),
            Some(b'"') => self.parse_string().map(JsonVal::Str),
            Some(b't') => self.parse_literal(b"true", JsonVal::Bool(true)),
            Some(b'f') => self.parse_literal(b"false", JsonVal::Bool(false)),
            Some(b'-' | b'0'..=b'9') => self.parse_number(),
            other => Err(format!("unexpected token at {}: {:?}", self.pos, other)),
        }
    }

    fn parse_literal(&mut self, kw: &[u8], val: JsonVal) -> Result<JsonVal, String> {
        self.skip_ws();
        if self.bytes[self.pos..].starts_with(kw) {
            self.pos += kw.len();
            Ok(val)
        } else {
            Err(format!("invalid literal at {}", self.pos))
        }
    }

    fn parse_object(&mut self) -> Result<JsonVal, String> {
        self.expect(b'{')?;
        let mut map = BTreeMap::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonVal::Object(map));
        }
        loop {
            let key = self.parse_string()?;
            self.expect(b':')?;
            let val = self.parse_value()?;
            map.insert(key, val);
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonVal::Object(map));
                }
                other => return Err(format!("expected ',' or '}}' in object: {other:?}")),
            }
        }
    }

    fn parse_array(&mut self) -> Result<JsonVal, String> {
        self.expect(b'[')?;
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonVal::Array(items));
        }
        loop {
            items.push(self.parse_value()?);
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonVal::Array(items));
                }
                other => return Err(format!("expected ',' or ']' in array: {other:?}")),
            }
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.expect(b'"')?;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let esc = *self
                        .bytes
                        .get(self.pos)
                        .ok_or_else(|| "unterminated escape".to_owned())?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\x08'),
                        b'f' => out.push('\x0C'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            if self.pos + 4 > self.bytes.len() {
                                return Err("truncated \\u escape".to_owned());
                            }
                            let hex = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4])
                                .map_err(|e| e.to_string())?;
                            let code =
                                u32::from_str_radix(hex, 16).map_err(|e| e.to_string())?;
                            let ch = char::from_u32(code)
                                .ok_or_else(|| format!("invalid unicode scalar {code:#x}"))?;
                            out.push(ch);
                            self.pos += 4;
                        }
                        other => return Err(format!("invalid escape \\{}", other as char)),
                    }
                }
                c if c < 0x20 => return Err(format!("unescaped control byte {c:#x}")),
                _ => {
                    let start = self.pos - 1;
                    while self.pos < self.bytes.len()
                        && self.bytes[self.pos] >= 0x20
                        && self.bytes[self.pos] != b'"'
                        && self.bytes[self.pos] != b'\\'
                    {
                        self.pos += 1;
                    }
                    let rest =
                        std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|e| e.to_string())?;
                    out.push_str(rest);
                }
            }
        }
        Err("unterminated JSON string".to_owned())
    }

    fn parse_number(&mut self) -> Result<JsonVal, String> {
        self.skip_ws();
        let start = self.pos;
        if self.bytes.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        while let Some(&b) = self.bytes.get(self.pos) {
            if b.is_ascii_digit() {
                self.pos += 1;
            } else {
                break;
            }
        }
        let slice = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|e| e.to_string())?;
        let n = slice.parse::<i64>().map_err(|e| e.to_string())?;
        Ok(JsonVal::Num(n))
    }
}

#[test]
fn protocol_era_classifier_maps_all_anchors_and_wire_traits() {
    #[allow(clippy::type_complexity)]
    let expected: [(i32, ProtocolEra, &str, bool, bool, bool, bool, bool); 12] = [
        // (proto, era, name, config_phase, dashed_uuid, anon_nbt, legacy_1710_chunks, compression)
        (PROTOCOL_1_7_10, ProtocolEra::V1_7_10, "1.7.10", false, true, false, true, false),
        (PROTOCOL_1_8_9, ProtocolEra::V1_8_9, "1.8.9", false, true, false, false, true),
        (PROTOCOL_1_12_2, ProtocolEra::V1_12_2, "1.12.2", false, true, false, false, true),
        (PROTOCOL_1_16_5, ProtocolEra::V1_16_5, "1.16.5", false, false, false, false, true),
        (PROTOCOL_1_18_2, ProtocolEra::V1_18_2, "1.18.2", false, false, false, false, true),
        (PROTOCOL_1_19_2, ProtocolEra::V1_19_2, "1.19.2", false, false, false, false, true),
        (PROTOCOL_1_20_1, ProtocolEra::V1_20_1, "1.20.1", false, false, false, false, true),
        (PROTOCOL_1_21_1, ProtocolEra::V1_21_1, "1.21.1", true, false, true, false, true),
        (PROTOCOL_1_21_4, ProtocolEra::V1_21_4, "1.21.4", true, false, true, false, true),
        (PROTOCOL_26_X_MIN, ProtocolEra::V26x, "26.x", true, false, true, false, true),
        (PROTOCOL_26_X, ProtocolEra::V26x, "26.x", true, false, true, false, true),
        (900, ProtocolEra::V26x, "26.x", true, false, true, false, true),
    ];

    assert_eq!(ProtocolEra::ALL.len(), 10);
    assert_eq!(PROTOCOL_1_7_10, 5);
    assert_eq!(PROTOCOL_26_X_MIN, 770);
    assert_eq!(PROTOCOL_26_X, 775);

    for (proto, era, name, cfg, dashed, anon_nbt, chunk_mask, compression) in expected {
        let classified = ProtocolEra::from_protocol(proto).expect("valid protocol");
        assert_eq!(classified, era, "proto={proto}");
        assert_eq!(classified.canonical_name(), name);
        assert_eq!(classified.has_configuration_phase(), cfg, "cfg proto={proto}");
        assert_eq!(classified.uses_dashed_login_uuid(), dashed, "uuid proto={proto}");
        assert_eq!(classified.uses_anonymous_network_nbt(), anon_nbt, "nbt proto={proto}");
        assert_eq!(
            classified.uses_legacy_1_7_10_chunk_bitmask(),
            chunk_mask,
            "chunk proto={proto}"
        );
        assert_eq!(
            classified.has_compression_packet(),
            compression,
            "compression proto={proto}"
        );
    }

    // Boundary checks between eras.
    assert_eq!(ProtocolEra::from_protocol(734), Ok(ProtocolEra::V1_12_2));
    assert!(ProtocolEra::from_protocol(734).unwrap().uses_dashed_login_uuid());
    assert_eq!(ProtocolEra::from_protocol(735), Ok(ProtocolEra::V1_16_5));
    assert!(!ProtocolEra::from_protocol(735).unwrap().uses_dashed_login_uuid());
    assert_eq!(ProtocolEra::from_protocol(763), Ok(ProtocolEra::V1_20_1));
    assert!(!ProtocolEra::from_protocol(763).unwrap().has_configuration_phase());
    assert_eq!(ProtocolEra::from_protocol(764), Ok(ProtocolEra::V1_21_1));
    assert!(ProtocolEra::from_protocol(764).unwrap().has_configuration_phase());
    assert!(ProtocolEra::from_protocol(764).unwrap().uses_anonymous_network_nbt());

    // Fail closed for pre-1.7.10 and invalid protocols.
    for bad in [4, 0, -1, i32::MIN] {
        assert_eq!(ProtocolEra::from_protocol(bad), Err(ProtoError::InvalidData));
    }
}

#[test]
fn minecraft_1_7_10_packet_ids_and_codecs_roundtrip() {
    assert_eq!(Handshake1710::ID, 0x00);
    assert_eq!(LoginStart1710C2S::ID, 0x00);
    assert_eq!(LoginSuccess1710S2C::ID, 0x02);
    assert_eq!(JoinGame1710S2C::ID, 0x01);
    assert_eq!(SpawnPosition1710S2C::ID, 0x05);
    assert_eq!(KeepAlive1710::ID, 0x00);
    assert_eq!(ChatMessage1710S2C::ID, 0x02);
    assert_eq!(ChatMessage1710C2S::ID, 0x01);
    const { assert!(!LoginSuccess1710S2C::SUPPORTS_SET_COMPRESSION) };
    assert!(!LoginSuccess1710S2C::supports_compression());

    // Handshake1710 with \0FML\0 detection & host stripping.
    let fml_hs = Handshake1710 {
        protocol_version: PROTOCOL_1_7_10,
        server_address: format!("legacy.mc-hyper.local{FML_HANDSHAKE_MARKER}"),
        server_port: 25565,
        next_state: 2,
    };
    assert!(fml_hs.is_forge_fml());
    assert_eq!(fml_hs.clean_host(), "legacy.mc-hyper.local");
    assert_packet_roundtrip(&fml_hs);

    let vanilla_hs = Handshake1710 {
        protocol_version: PROTOCOL_1_7_10,
        server_address: "plain.mc-hyper.local".to_owned(),
        server_port: 25577,
        next_state: 1,
    };
    assert!(!vanilla_hs.is_forge_fml());
    assert_eq!(vanilla_hs.clean_host(), "plain.mc-hyper.local");
    assert_packet_roundtrip(&vanilla_hs);

    // LoginStart1710C2S & LoginSuccess1710S2C (dashed UUID).
    assert_packet_roundtrip(&LoginStart1710C2S {
        username: "RetroSteve".to_owned(),
    });
    assert_packet_roundtrip(&LoginSuccess1710S2C {
        uuid_dashed: "01234567-89ab-4def-8123-456789abcdef".to_owned(),
        username: "RetroSteve".to_owned(),
    });

    // JoinGame1710S2C: verify exact i8 dimension wire layout (single signed byte).
    let join_nether = JoinGame1710S2C {
        entity_id: -77,
        gamemode: 0x08 | 1,
        dimension: -1,
        difficulty: 2,
        max_players: 60,
        level_type: "BIOMESOP".to_owned(),
    };
    let join_bytes = join_nether.encode();
    // 4 (entity_id) + 1 (gamemode) + 1 (dimension i8) + 1 (difficulty)
    // + 1 (max_players) + 1 (VarInt str len=8) + 8 ("BIOMESOP") = 17 bytes.
    assert_eq!(join_bytes.len(), 17);
    assert_eq!(join_bytes[5], 0xFF);
    assert_packet_roundtrip(&join_nether);
    assert_packet_roundtrip(&JoinGame1710S2C {
        entity_id: 42,
        gamemode: 0,
        dimension: 1,
        difficulty: 3,
        max_players: 20,
        level_type: "default".to_owned(),
    });

    // SpawnPosition1710S2C: three separate i32s = exactly 12 bytes (NOT 8-byte packed).
    let spawn = SpawnPosition1710S2C {
        x: -12_345,
        y: 72,
        z: -98_765,
    };
    let spawn_bytes = spawn.encode();
    assert_eq!(spawn_bytes.len(), 12);
    assert_packet_roundtrip(&spawn);

    // KeepAlive1710: 32-bit i32 = exactly 4 bytes (NOT i64).
    for ka_id in [1_i32, -999_999, i32::MIN, i32::MAX] {
        let ka = KeepAlive1710 { id: ka_id };
        assert_eq!(ka.encode().len(), 4);
        assert_packet_roundtrip(&ka);
    }

    // ChatMessage1710S2C (JSON string only) & ChatMessage1710C2S.
    assert_packet_roundtrip(&ChatMessage1710S2C {
        json_data: "{\"text\":\"Welcome to 1.7.10\"}".to_owned(),
    });
    assert_packet_roundtrip(&ChatMessage1710C2S {
        message: "/forge tps".to_owned(),
    });
}

#[test]
fn minecraft_1_7_10_status_json_is_strict_and_modinfo_valid() {
    let mods = vec![
        ForgeModInfoEntry {
            modid: "Forge".to_owned(),
            version: "10.13.4.1614".to_owned(),
        },
        ForgeModInfoEntry {
            modid: "thaum\"craft".to_owned(),
            version: "4.2.3.5\nbuild".to_owned(),
        },
    ];
    let json = build_1_7_10_status_json("1.7.10 \"Retro\"\tNode\nOnline", 100, 7, &mods);
    let parsed = JsonParser::parse(&json).expect("valid 1.7.10 status JSON");
    let JsonVal::Object(root) = parsed else {
        panic!("expected root JSON object");
    };
    let Some(JsonVal::Object(version)) = root.get("version") else {
        panic!("missing version");
    };
    assert_eq!(version.get("name"), Some(&JsonVal::Str("1.7.10".to_owned())));
    assert_eq!(version.get("protocol"), Some(&JsonVal::Num(5)));

    let Some(JsonVal::Object(players)) = root.get("players") else {
        panic!("missing players");
    };
    assert_eq!(players.get("max"), Some(&JsonVal::Num(100)));
    assert_eq!(players.get("online"), Some(&JsonVal::Num(7)));

    let Some(JsonVal::Object(desc)) = root.get("description") else {
        panic!("missing description");
    };
    assert_eq!(
        desc.get("text"),
        Some(&JsonVal::Str("1.7.10 \"Retro\"\tNode\nOnline".to_owned()))
    );

    let Some(JsonVal::Object(modinfo)) = root.get("modinfo") else {
        panic!("missing modinfo");
    };
    assert_eq!(modinfo.get("type"), Some(&JsonVal::Str("FML".to_owned())));
    let Some(JsonVal::Array(mod_list)) = modinfo.get("modList") else {
        panic!("missing modList");
    };
    assert_eq!(mod_list.len(), 2);
}

#[test]
fn minecraft_26_x_packet_ids_codecs_and_status_json() {
    assert_eq!(Handshake26x::ID, 0x00);
    assert_eq!(LoginStart26xC2S::ID, 0x00);
    assert_eq!(LoginSuccess26xS2C::ID, 0x02);
    assert_eq!(ClientInfo26xC2S::ID, 0x00);

    let hs = Handshake26x {
        protocol_version: PROTOCOL_26_X,
        server_address: "play.mc-hyper.gg\0FML3\0".to_owned(),
        server_port: 25565,
        next_state: 2,
    };
    assert!(hs.is_26_x());
    assert_eq!(hs.clean_host(), "play.mc-hyper.gg");
    assert_packet_roundtrip(&hs);

    let older_hs = Handshake26x {
        protocol_version: 769,
        server_address: "old.example".to_owned(),
        server_port: 25565,
        next_state: 2,
    };
    assert!(!older_hs.is_26_x());

    // Status JSON echoes client protocol >= 770 and sets enforcesSecureChat: false.
    for echoed_proto in [770, 775, 789] {
        let json = build_26_x_status_json("26.1", echoed_proto, "MC Hyper \"26.x\"", 250, 19)
            .expect("valid 26.x status json");
        let parsed = JsonParser::parse(&json).expect("parse 26.x status JSON");
        let JsonVal::Object(root) = parsed else {
            panic!("expected root JSON object");
        };
        let Some(JsonVal::Object(version)) = root.get("version") else {
            panic!("missing version");
        };
        assert_eq!(version.get("name"), Some(&JsonVal::Str("26.1".to_owned())));
        assert_eq!(
            version.get("protocol"),
            Some(&JsonVal::Num(i64::from(echoed_proto)))
        );
        assert_eq!(root.get("enforcesSecureChat"), Some(&JsonVal::Bool(false)));
    }
    assert_eq!(
        build_26_x_status_json("1.21.4", 769, "too old", 10, 0),
        Err(ProtoError::InvalidData)
    );
    assert_eq!(
        build_26_x_status_json("", 775, "empty version", 10, 0),
        Err(ProtoError::InvalidData)
    );

    let uuid = [
        0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x47, 0x88, 0x99, 0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF,
        0x01,
    ];
    assert_packet_roundtrip(&LoginStart26xC2S {
        username: "ModernAlex".to_owned(),
        uuid,
    });
    assert_packet_roundtrip(&LoginSuccess26xS2C {
        uuid,
        username: "ModernAlex".to_owned(),
        properties_count: 0,
    });
    assert_packet_roundtrip(&LoginSuccess26xS2C {
        uuid,
        username: "SignedAlex".to_owned(),
        properties_count: 2,
    });

    assert_packet_roundtrip(&ClientInfo26xC2S {
        locale: "en_us".to_owned(),
        view_distance: 16,
        chat_mode: 1,
        chat_colors: true,
        skin_parts: 0x7F,
        main_hand: 1,
        text_filtering: false,
        allow_server_listings: true,
        particle_status: 2,
    });
}

#[test]
fn malformed_wire_inputs_fail_closed() {
    // Negative properties_count in LoginSuccess26xS2C fails closed.
    let mut bad_login_success = WireWriter::new();
    bad_login_success.write_uuid(&[0x42; 16]);
    bad_login_success.write_string("BadProps");
    bad_login_success.write_varint(-1);
    assert_eq!(
        LoginSuccess26xS2C::decode(&bad_login_success.into_bytes()),
        Err(ProtoError::InvalidData)
    );

    // Invalid boolean byte (2) in ClientInfo26xC2S fails closed.
    let mut bad_client_info = WireWriter::new();
    bad_client_info.write_string("en_us");
    bad_client_info.write_u8(12);
    bad_client_info.write_varint(0);
    bad_client_info.write_u8(2); // invalid bool
    bad_client_info.write_u8(0x7F);
    bad_client_info.write_varint(1);
    bad_client_info.write_bool(false);
    bad_client_info.write_bool(true);
    bad_client_info.write_varint(0);
    assert_eq!(
        ClientInfo26xC2S::decode(&bad_client_info.into_bytes()),
        Err(ProtoError::InvalidData)
    );

    // Invalid UTF-8 in 1.7.10 ChatMessage1710C2S fails closed.
    let mut bad_utf8 = WireWriter::new();
    bad_utf8.write_varint(2);
    bad_utf8.write_raw(&[0xFF, 0xFE]);
    assert_eq!(
        ChatMessage1710C2S::decode(&bad_utf8.into_bytes()),
        Err(ProtoError::InvalidUtf8)
    );
}

#[test]
fn multi_frame_endpoint_session_roundtrips() {
    // 1.7.10 session: Handshake -> LoginStart -> LoginSuccess (no compression!)
    // -> JoinGame -> SpawnPosition -> KeepAlive -> ChatMessage S2C/C2S.
    let hs_1710 = Handshake1710 {
        protocol_version: PROTOCOL_1_7_10,
        server_address: "play.retro.net\0FML\0".to_owned(),
        server_port: 25565,
        next_state: 2,
    };
    let login_start_1710 = LoginStart1710C2S {
        username: "FmlPlayer".to_owned(),
    };
    let login_success_1710 = LoginSuccess1710S2C {
        uuid_dashed: "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee".to_owned(),
        username: "FmlPlayer".to_owned(),
    };
    let join_1710 = JoinGame1710S2C {
        entity_id: 501,
        gamemode: 0,
        dimension: 0,
        difficulty: 2,
        max_players: 40,
        level_type: "default".to_owned(),
    };
    let spawn_1710 = SpawnPosition1710S2C {
        x: 128,
        y: 65,
        z: -256,
    };
    let ka_1710 = KeepAlive1710 { id: 0x1234_5678 };
    let chat_s2c_1710 = ChatMessage1710S2C {
        json_data: "{\"text\":\"hello\"}".to_owned(),
    };
    let chat_c2s_1710 = ChatMessage1710C2S {
        message: "hi server".to_owned(),
    };

    let mut wire_1710 = Vec::new();
    wire_1710.extend(encode_frame(Handshake1710::ID, &hs_1710.encode()));
    wire_1710.extend(encode_frame(LoginStart1710C2S::ID, &login_start_1710.encode()));
    wire_1710.extend(encode_frame(
        LoginSuccess1710S2C::ID,
        &login_success_1710.encode(),
    ));
    wire_1710.extend(encode_frame(JoinGame1710S2C::ID, &join_1710.encode()));
    wire_1710.extend(encode_frame(SpawnPosition1710S2C::ID, &spawn_1710.encode()));
    wire_1710.extend(encode_frame(KeepAlive1710::ID, &ka_1710.encode()));
    wire_1710.extend(encode_frame(ChatMessage1710S2C::ID, &chat_s2c_1710.encode()));
    wire_1710.extend(encode_frame(ChatMessage1710C2S::ID, &chat_c2s_1710.encode()));

    let mut c1710 = Cursor::new(wire_1710);
    let f0 = read_frame_from(&mut c1710, 65_536).unwrap();
    let decoded_hs = Handshake1710::decode(&f0.payload).unwrap();
    assert_eq!(decoded_hs, hs_1710);
    let era_1710 = ProtocolEra::from_protocol(decoded_hs.protocol_version).unwrap();
    assert!(!era_1710.has_compression_packet());
    assert!(era_1710.uses_legacy_1_7_10_chunk_bitmask());

    assert_eq!(
        LoginStart1710C2S::decode(&read_frame_from(&mut c1710, 65_536).unwrap().payload).unwrap(),
        login_start_1710
    );
    assert_eq!(
        LoginSuccess1710S2C::decode(&read_frame_from(&mut c1710, 65_536).unwrap().payload).unwrap(),
        login_success_1710
    );
    assert_eq!(
        JoinGame1710S2C::decode(&read_frame_from(&mut c1710, 65_536).unwrap().payload).unwrap(),
        join_1710
    );
    assert_eq!(
        SpawnPosition1710S2C::decode(&read_frame_from(&mut c1710, 65_536).unwrap().payload).unwrap(),
        spawn_1710
    );
    assert_eq!(
        KeepAlive1710::decode(&read_frame_from(&mut c1710, 65_536).unwrap().payload).unwrap(),
        ka_1710
    );
    assert_eq!(
        ChatMessage1710S2C::decode(&read_frame_from(&mut c1710, 65_536).unwrap().payload).unwrap(),
        chat_s2c_1710
    );
    assert_eq!(
        ChatMessage1710C2S::decode(&read_frame_from(&mut c1710, 65_536).unwrap().payload).unwrap(),
        chat_c2s_1710
    );
    assert_eq!(
        read_frame_from(&mut c1710, 65_536),
        Err(ProtoError::Truncated)
    );

    // 26.x session: Handshake -> LoginStart -> LoginSuccess -> ClientInfo (Config).
    let uuid = [0x9A; 16];
    let hs_26x = Handshake26x {
        protocol_version: PROTOCOL_26_X,
        server_address: "26x.mc-hyper.gg".to_owned(),
        server_port: 25565,
        next_state: 2,
    };
    let login_start_26x = LoginStart26xC2S {
        username: "Player26x".to_owned(),
        uuid,
    };
    let login_success_26x = LoginSuccess26xS2C {
        uuid,
        username: "Player26x".to_owned(),
        properties_count: 1,
    };
    let client_info_26x = ClientInfo26xC2S {
        locale: "fr_fr".to_owned(),
        view_distance: 24,
        chat_mode: 0,
        chat_colors: true,
        skin_parts: 0x3B,
        main_hand: 0,
        text_filtering: true,
        allow_server_listings: false,
        particle_status: 1,
    };

    let mut wire_26x = Vec::new();
    wire_26x.extend(encode_frame(Handshake26x::ID, &hs_26x.encode()));
    wire_26x.extend(encode_frame(LoginStart26xC2S::ID, &login_start_26x.encode()));
    wire_26x.extend(encode_frame(
        LoginSuccess26xS2C::ID,
        &login_success_26x.encode(),
    ));
    wire_26x.extend(encode_frame(ClientInfo26xC2S::ID, &client_info_26x.encode()));

    let mut c26x = Cursor::new(wire_26x);
    let f_hs26 = read_frame_from(&mut c26x, 65_536).unwrap();
    let decoded_hs26 = Handshake26x::decode(&f_hs26.payload).unwrap();
    assert_eq!(decoded_hs26, hs_26x);
    let era_26x = ProtocolEra::from_protocol(decoded_hs26.protocol_version).unwrap();
    assert!(era_26x.has_configuration_phase());
    assert!(era_26x.uses_anonymous_network_nbt());
    assert!(!era_26x.uses_dashed_login_uuid());

    assert_eq!(
        LoginStart26xC2S::decode(&read_frame_from(&mut c26x, 65_536).unwrap().payload).unwrap(),
        login_start_26x
    );
    assert_eq!(
        LoginSuccess26xS2C::decode(&read_frame_from(&mut c26x, 65_536).unwrap().payload).unwrap(),
        login_success_26x
    );
    assert_eq!(
        ClientInfo26xC2S::decode(&read_frame_from(&mut c26x, 65_536).unwrap().payload).unwrap(),
        client_info_26x
    );
    assert_eq!(
        read_frame_from(&mut c26x, 65_536),
        Err(ProtoError::Truncated)
    );
}
