//! Wire compliance tests for Legacy Minecraft 1.12.2 (protocol 340,
//! Forge FML) codecs and Minecraft 1.21.1 (protocol 767) `RespawnS2C`.
//!
//! Every codec is checked with non-zero and negative values, frame
//! round-trips, strict JSON validation for 1.12.2 Status, and negative
//! controls (empty input, every truncated prefix, and trailing bytes).

use std::collections::BTreeMap;
use std::io::Cursor;

use mchyper_proto::ProtoError;
use mchyper_proto::codec::{BlockPos, WireWriter, encode_frame, read_frame_from};
use mchyper_proto::legacy_1_12_2::{
    ChatMessage112C2S, ChatMessage112S2C, FML_HANDSHAKE_MARKER, ForgeModInfoEntry, Handshake112,
    JoinGame112S2C, KeepAlive112C2S, KeepAlive112S2C, LoginStart112C2S, LoginSuccess112S2C,
    PLAY_RESPAWN_S2C_ID, PROTOCOL_1_12_2, PlayerPosLook112S2C, RespawnS2C, SetCompression112S2C,
    SpawnPosition112S2C, WireBlockPos, build_1_12_2_status_json, pack_position_1_12_2,
    unpack_position_1_12_2,
};
use mchyper_proto::packets::Packet;

fn assert_packet_roundtrip<P: Packet + PartialEq + std::fmt::Debug>(packet: &P) {
    let encoded = packet.encode();
    assert!(!encoded.is_empty(), "packet payload must be non-empty");
    let decoded = P::decode(&encoded).expect("decode own payload");
    assert_eq!(&decoded, packet);

    // Frame round-trip with packet ID.
    let framed = encode_frame(P::ID, &encoded);
    let mut cursor = Cursor::new(framed);
    let frame = read_frame_from(&mut cursor, 1024 * 1024).expect("read frame");
    assert_eq!(frame.packet_id, P::ID);
    assert_eq!(P::decode(&frame.payload).expect("decode framed payload"), *packet);

    // Negative control 1: trailing garbage bytes fail closed.
    let mut trailing = encoded.clone();
    trailing.push(0x5A);
    assert_eq!(P::decode(&trailing), Err(ProtoError::TrailingBytes));

    // Negative control 2: empty and every truncated prefix fail closed.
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
            Some(b'-' | b'0'..=b'9') => self.parse_number(),
            other => Err(format!("unexpected token at {}: {:?}", self.pos, other)),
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
fn protocol_constants_and_packet_ids_match_spec() {
    assert_eq!(PROTOCOL_1_12_2, 340);
    assert_eq!(FML_HANDSHAKE_MARKER, "\0FML\0");
    assert_eq!(PLAY_RESPAWN_S2C_ID, 0x47);

    assert_eq!(Handshake112::ID, 0x00);
    assert_eq!(LoginStart112C2S::ID, 0x00);
    assert_eq!(SetCompression112S2C::ID, 0x03);
    assert_eq!(LoginSuccess112S2C::ID, 0x02);
    assert_eq!(JoinGame112S2C::ID, 0x23);
    assert_eq!(SpawnPosition112S2C::ID, 0x46);
    assert_eq!(PlayerPosLook112S2C::ID, 0x2F);
    assert_eq!(KeepAlive112S2C::ID, 0x1F);
    assert_eq!(KeepAlive112C2S::ID, 0x0B);
    assert_eq!(ChatMessage112S2C::ID, 0x0F);
    assert_eq!(ChatMessage112C2S::ID, 0x02);
    assert_eq!(RespawnS2C::ID, 0x47);
}

#[test]
fn handshake_1_12_2_forge_fml_detection_and_roundtrip() {
    let forge_hs = Handshake112 {
        protocol_version: PROTOCOL_1_12_2,
        server_address: "play.example.com\0FML\0".to_owned(),
        server_port: 25565,
        next_state: 2,
    };
    assert!(forge_hs.is_forge_fml());
    assert_eq!(forge_hs.clean_host(), "play.example.com");
    assert_packet_roundtrip(&forge_hs);

    let vanilla_hs = Handshake112 {
        protocol_version: PROTOCOL_1_12_2,
        server_address: "vanilla.example.com".to_owned(),
        server_port: 25577,
        next_state: 1,
    };
    assert!(!vanilla_hs.is_forge_fml());
    assert_eq!(vanilla_hs.clean_host(), "vanilla.example.com");
    assert_packet_roundtrip(&vanilla_hs);
}

#[test]
fn status_json_1_12_2_is_strict_json_with_protocol_340_and_modlist() {
    let mods = [
        ForgeModInfoEntry {
            modid: "forge".to_owned(),
            version: "14.23.5.2860".to_owned(),
        },
        ForgeModInfoEntry {
            modid: "rlcraft\"core".to_owned(),
            version: "2.9.3\\beta\n1".to_owned(),
        },
    ];
    let motd = "MC Hyper \"1.12.2\" \\ Forge\nLine2";
    let raw = build_1_12_2_status_json(motd, 150, 42, &mods);

    let parsed = JsonParser::parse(&raw).expect("status output must parse as strict JSON");
    let JsonVal::Object(root) = parsed else {
        panic!("expected root JSON object");
    };

    let Some(JsonVal::Object(version)) = root.get("version") else {
        panic!("missing version object");
    };
    assert_eq!(version.get("name"), Some(&JsonVal::Str("1.12.2".to_owned())));
    assert_eq!(version.get("protocol"), Some(&JsonVal::Num(340)));

    let Some(JsonVal::Object(players)) = root.get("players") else {
        panic!("missing players object");
    };
    assert_eq!(players.get("max"), Some(&JsonVal::Num(150)));
    assert_eq!(players.get("online"), Some(&JsonVal::Num(42)));

    let Some(JsonVal::Object(desc)) = root.get("description") else {
        panic!("missing description object");
    };
    assert_eq!(desc.get("text"), Some(&JsonVal::Str(motd.to_owned())));

    let Some(JsonVal::Object(modinfo)) = root.get("modinfo") else {
        panic!("missing modinfo object");
    };
    assert_eq!(modinfo.get("type"), Some(&JsonVal::Str("FML".to_owned())));
    let Some(JsonVal::Array(mod_list)) = modinfo.get("modList") else {
        panic!("missing modList array");
    };
    assert_eq!(mod_list.len(), 2);
    let JsonVal::Object(first) = &mod_list[0] else {
        panic!("expected object");
    };
    assert_eq!(first.get("modid"), Some(&JsonVal::Str("forge".to_owned())));
    assert_eq!(
        first.get("version"),
        Some(&JsonVal::Str("14.23.5.2860".to_owned()))
    );
    let JsonVal::Object(second) = &mod_list[1] else {
        panic!("expected object");
    };
    assert_eq!(
        second.get("modid"),
        Some(&JsonVal::Str("rlcraft\"core".to_owned()))
    );
    assert_eq!(
        second.get("version"),
        Some(&JsonVal::Str("2.9.3\\beta\n1".to_owned()))
    );
}

#[test]
fn position_1_12_2_packing_roundtrips_signed_coords_and_differs_from_1_14() {
    let cases = [
        WireBlockPos::new(0, 0, 0),
        WireBlockPos::new(123, 64, 456),
        WireBlockPos::new(-1, -1, -1),
        WireBlockPos::new(-33_554_432, -2_048, -33_554_432),
        WireBlockPos::new(33_554_431, 2_047, 33_554_431),
        WireBlockPos::new(-4096, -64, 98_765),
        WireBlockPos::new(100_000, 255, -200_000),
    ];

    for pos in cases {
        let packed = pack_position_1_12_2(pos);
        let unpacked = unpack_position_1_12_2(packed);
        assert_eq!(unpacked, pos, "1.12.2 pack roundtrip failed for {pos:?}");

        // Verify bit layout matches ((x & 0x3FFFFFF) << 38) | ((y & 0xFFF) << 26) | (z & 0x3FFFFFF).
        let expected = (((pos.x & 0x3FF_FFFF) as i64) << 38)
            | (((pos.y & 0xFFF) as i64) << 26)
            | ((pos.z & 0x3FF_FFFF) as i64);
        assert_eq!(packed, expected);

        // Verify 1.12.2 bit layout differs from 1.14+ layout whenever y and z don't share identical all-0/all-1 patterns.
        if !(pos.y == 0 && pos.z == 0) && !(pos.y == -1 && pos.z == -1) {
            assert_ne!(
                packed,
                BlockPos::new(pos.x, pos.y, pos.z).pack(),
                "1.12.2 packing must differ from 1.14+ for {pos:?}"
            );
        }
    }
}

#[test]
fn all_1_12_2_login_and_play_packets_roundtrip_and_reject_bad_inputs() {
    assert_packet_roundtrip(&LoginStart112C2S {
        username: "Steve_112".to_owned(),
    });
    assert_packet_roundtrip(&SetCompression112S2C { threshold: 256 });
    assert_packet_roundtrip(&SetCompression112S2C { threshold: -1 });
    assert_packet_roundtrip(&LoginSuccess112S2C {
        uuid_dashed: "069a79f4-44e9-4726-a5be-fca90e38aaf5".to_owned(),
        username: "Notch".to_owned(),
    });

    // Overworld, Nether (-1), End (1), and custom modded dimension (-7).
    for dim in [0, -1, 1, -7] {
        assert_packet_roundtrip(&JoinGame112S2C {
            entity_id: -42_001,
            gamemode: 1,
            dimension: dim,
            difficulty: 3,
            max_players: 200,
            level_type: "BIOMESOP".to_owned(),
            reduced_debug_info: dim < 0,
        });
    }

    assert_packet_roundtrip(&SpawnPosition112S2C {
        location: WireBlockPos::new(-1024, -12, 2048),
    });
    assert_packet_roundtrip(&PlayerPosLook112S2C {
        x: -1234.5,
        y: -32.25,
        z: 9876.125,
        yaw: -135.5,
        pitch: 42.25,
        flags: 0x1F,
        teleport_id: -77,
    });
    assert_packet_roundtrip(&KeepAlive112S2C {
        id: -0x0123_4567_89AB_CDEF,
    });
    assert_packet_roundtrip(&KeepAlive112C2S {
        id: 0x7FFF_FFFF_0000_0001,
    });
    assert_packet_roundtrip(&ChatMessage112S2C {
        json_data: "{\"text\":\"Welcome to RLCraft!\"}".to_owned(),
        position: 1,
    });
    assert_packet_roundtrip(&ChatMessage112C2S {
        message: "/forge tps".to_owned(),
    });

    // Reject non-finite floats in PlayerPosLook112S2C.
    let mut bad_float = WireWriter::new();
    bad_float.write_f64(f64::NAN);
    bad_float.write_f64(64.0);
    bad_float.write_f64(0.0);
    bad_float.write_f32(0.0);
    bad_float.write_f32(0.0);
    bad_float.write_u8(0);
    bad_float.write_varint(1);
    assert_eq!(
        PlayerPosLook112S2C::decode(&bad_float.into_bytes()),
        Err(ProtoError::InvalidData)
    );

    // Reject non-boolean byte in JoinGame112S2C.
    let mut bad_bool = WireWriter::new();
    bad_bool.write_i32(1);
    bad_bool.write_u8(0);
    bad_bool.write_i32(0);
    bad_bool.write_u8(2);
    bad_bool.write_u8(20);
    bad_bool.write_string("default");
    bad_bool.write_u8(2);
    assert_eq!(
        JoinGame112S2C::decode(&bad_bool.into_bytes()),
        Err(ProtoError::InvalidData)
    );
}

#[test]
fn respawn_1_21_1_roundtrips_all_dimensions_with_and_without_death_location() {
    let dims = [
        (0, "minecraft:overworld", false, false, -1i8, 0x00),
        (1, "minecraft:the_nether", false, false, 0i8, RespawnS2C::KEEP_ATTRIBUTES),
        (2, "minecraft:the_end", false, true, 1i8, RespawnS2C::KEEP_METADATA),
        (
            17,
            "custom:mining_dim",
            true,
            false,
            2i8,
            RespawnS2C::KEEP_ATTRIBUTES | RespawnS2C::KEEP_METADATA,
        ),
    ];

    for (dim_type, dim_name, is_debug, is_flat, prev_mode, data_kept) in dims {
        let without_death = RespawnS2C {
            dimension_type: dim_type,
            dimension_name: dim_name.to_owned(),
            hashed_seed: -9_123_456_789_012_345,
            gamemode: 0,
            previous_gamemode: prev_mode,
            is_debug,
            is_flat,
            death_location: None,
            portal_cooldown: 15,
            data_kept,
        };
        assert!(!without_death.has_death_location());
        assert_packet_roundtrip(&without_death);

        let with_death = RespawnS2C {
            death_location: Some((
                "minecraft:the_nether".to_owned(),
                WireBlockPos::new(-512, -32, 1024),
            )),
            ..without_death.clone()
        };
        assert!(with_death.has_death_location());
        assert_packet_roundtrip(&with_death);
    }
}
