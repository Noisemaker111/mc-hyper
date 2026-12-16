//! Wire compliance proof tests for Minecraft 1.20.1 (protocol 763,
//! Forge FML3 / Fabric).
//!
//! Covers every 1.20.1 packet with non-zero and negative values, frame
//! round-trips, Forge `\0FML3\0` / `\0FML2\0` handshake detection, strict
//! `forgeData` Status JSON parsing, named-root `registry_codec` NBT
//! validation, signed `ChatCommand763C2S` trailer handling, and
//! fail-closed negative controls (empty, every truncated prefix,
//! trailing garbage, invalid NBT, non-finite floats, invalid booleans).

use std::collections::BTreeMap;
use std::io::Cursor;

use mchyper_proto::ProtoError;
use mchyper_proto::codec::{WireWriter, encode_frame, read_frame_from};
use mchyper_proto::packets::Packet;
use mchyper_proto::wire_1_20_1::{
    ChatCommand763C2S, FML2_HANDSHAKE_MARKER, FML3_HANDSHAKE_MARKER, Forge763ModEntry,
    Handshake763, KeepAlive763C2S, KeepAlive763S2C, LoginPlay763S2C, LoginStart763C2S,
    LoginSuccess763S2C, PROTOCOL_1_20_1, SetCompression763S2C, SetDefaultSpawnPosition763S2C,
    SynchronizePlayerPosition763S2C, SystemChat763S2C, WireBlockPos, build_1_20_1_status_json,
    minimal_1_20_1_registry_codec_nbt, validate_named_nbt,
};

fn assert_packet_roundtrip<P: Packet + PartialEq + std::fmt::Debug>(packet: &P) {
    let encoded = packet.encode();
    assert!(!encoded.is_empty(), "packet payload must be non-empty");
    let decoded = P::decode(&encoded).expect("decode own payload");
    assert_eq!(&decoded, packet);

    // Frame round-trip with exact 1.20.1 packet ID.
    let framed = encode_frame(P::ID, &encoded);
    let mut cursor = Cursor::new(framed);
    let frame = read_frame_from(&mut cursor, 1024 * 1024).expect("read frame");
    assert_eq!(frame.packet_id, P::ID);
    assert_eq!(
        P::decode(&frame.payload).expect("decode framed payload"),
        *packet
    );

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
                    let rest = std::str::from_utf8(&self.bytes[start..self.pos])
                        .map_err(|e| e.to_string())?;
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
        let slice =
            std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|e| e.to_string())?;
        let n = slice.parse::<i64>().map_err(|e| e.to_string())?;
        Ok(JsonVal::Num(n))
    }
}

#[test]
fn protocol_constants_and_packet_ids_match_1_20_1_spec() {
    assert_eq!(PROTOCOL_1_20_1, 763);
    assert_eq!(FML3_HANDSHAKE_MARKER, "\0FML3\0");
    assert_eq!(FML2_HANDSHAKE_MARKER, "\0FML2\0");

    assert_eq!(Handshake763::ID, 0x00);
    assert_eq!(LoginStart763C2S::ID, 0x00);
    assert_eq!(SetCompression763S2C::ID, 0x03);
    assert_eq!(LoginSuccess763S2C::ID, 0x02);
    assert_eq!(LoginPlay763S2C::ID, 0x28);
    assert_eq!(SetDefaultSpawnPosition763S2C::ID, 0x50);
    assert_eq!(SynchronizePlayerPosition763S2C::ID, 0x3C);
    assert_eq!(KeepAlive763S2C::ID, 0x23);
    assert_eq!(KeepAlive763C2S::ID, 0x12);
    assert_eq!(SystemChat763S2C::ID, 0x64);
    assert_eq!(ChatCommand763C2S::ID, 0x04);
}

#[test]
fn handshake_1_20_1_fml3_detection_and_roundtrip() {
    let fml3_hs = Handshake763 {
        protocol_version: PROTOCOL_1_20_1,
        server_address: "mc.example.com\0FML3\0".to_owned(),
        server_port: 25565,
        next_state: 2,
    };
    assert!(fml3_hs.is_forge_fml3());
    assert_eq!(fml3_hs.clean_host(), "mc.example.com");
    assert_packet_roundtrip(&fml3_hs);

    let fml2_hs = Handshake763 {
        protocol_version: PROTOCOL_1_20_1,
        server_address: "legacy.example.com\0FML2\0".to_owned(),
        server_port: 25566,
        next_state: 1,
    };
    assert!(!fml2_hs.is_forge_fml3());
    assert_eq!(fml2_hs.clean_host(), "legacy.example.com");
    assert_packet_roundtrip(&fml2_hs);

    let fabric_hs = Handshake763 {
        protocol_version: PROTOCOL_1_20_1,
        server_address: "fabric.example.com".to_owned(),
        server_port: 25577,
        next_state: 2,
    };
    assert!(!fabric_hs.is_forge_fml3());
    assert_eq!(fabric_hs.clean_host(), "fabric.example.com");
    assert_packet_roundtrip(&fabric_hs);
}

#[test]
fn status_json_1_20_1_is_strict_json_with_protocol_763_and_forge_data() {
    let mods = [
        Forge763ModEntry {
            mod_id: "forge".to_owned(),
            mod_marker: "47.2.0".to_owned(),
        },
        Forge763ModEntry {
            mod_id: "create\"addon".to_owned(),
            mod_marker: "0.5.1\\f\n1".to_owned(),
        },
    ];
    let motd = "MC Hyper \"1.20.1\" \\ Forge FML3\nLine2";
    let raw = build_1_20_1_status_json(motd, 250, 17, &mods);

    let parsed = JsonParser::parse(&raw).expect("status output must parse as strict JSON");
    let JsonVal::Object(root) = parsed else {
        panic!("expected root JSON object");
    };

    let Some(JsonVal::Object(version)) = root.get("version") else {
        panic!("missing version object");
    };
    assert_eq!(version.get("name"), Some(&JsonVal::Str("1.20.1".to_owned())));
    assert_eq!(version.get("protocol"), Some(&JsonVal::Num(763)));

    let Some(JsonVal::Object(players)) = root.get("players") else {
        panic!("missing players object");
    };
    assert_eq!(players.get("max"), Some(&JsonVal::Num(250)));
    assert_eq!(players.get("online"), Some(&JsonVal::Num(17)));

    let Some(JsonVal::Object(desc)) = root.get("description") else {
        panic!("missing description object");
    };
    assert_eq!(desc.get("text"), Some(&JsonVal::Str(motd.to_owned())));

    let Some(JsonVal::Object(forge_data)) = root.get("forgeData") else {
        panic!("missing forgeData object");
    };
    assert_eq!(
        forge_data.get("fmlNetworkVersion"),
        Some(&JsonVal::Num(3))
    );
    assert_eq!(forge_data.get("channels"), Some(&JsonVal::Array(vec![])));

    let Some(JsonVal::Array(mod_list)) = forge_data.get("mods") else {
        panic!("missing forgeData.mods array");
    };
    assert_eq!(mod_list.len(), 2);

    let JsonVal::Object(first) = &mod_list[0] else {
        panic!("expected mod object");
    };
    assert_eq!(first.get("modId"), Some(&JsonVal::Str("forge".to_owned())));
    assert_eq!(
        first.get("modmarker"),
        Some(&JsonVal::Str("47.2.0".to_owned()))
    );

    let JsonVal::Object(second) = &mod_list[1] else {
        panic!("expected mod object");
    };
    assert_eq!(
        second.get("modId"),
        Some(&JsonVal::Str("create\"addon".to_owned()))
    );
    assert_eq!(
        second.get("modmarker"),
        Some(&JsonVal::Str("0.5.1\\f\n1".to_owned()))
    );
}

#[test]
fn minimal_registry_codec_nbt_is_valid_named_root_nbt() {
    let nbt = minimal_1_20_1_registry_codec_nbt();
    assert!(nbt.len() > 32);
    assert_eq!(&nbt[..3], &[0x0A, 0x00, 0x00]);
    assert_eq!(nbt.last().copied(), Some(0x00));
    validate_named_nbt(&nbt).expect("minimal registry codec must be valid named root NBT");

    // Truncated and trailing-byte NBT must fail closed.
    assert!(validate_named_nbt(&[]).is_err());
    assert!(validate_named_nbt(&nbt[..nbt.len() - 1]).is_err());
    let mut with_trailing = nbt.clone();
    with_trailing.push(0x00);
    assert_eq!(
        validate_named_nbt(&with_trailing),
        Err(ProtoError::TrailingBytes)
    );
    // Anonymous NBT (missing 2-byte root name length) must fail named NBT validation.
    assert!(validate_named_nbt(&[0x0A, 0x00]).is_err());
}

#[test]
fn all_1_20_1_login_and_play_packets_roundtrip_and_fail_closed() {
    let uuid = [
        0x06, 0x9a, 0x79, 0xf4, 0x44, 0xe9, 0x47, 0x26, 0xa5, 0xbe, 0xfc, 0xa9, 0x0e, 0x38, 0xaa,
        0xf5,
    ];

    // LoginStart763C2S both with and without UUID.
    assert_packet_roundtrip(&LoginStart763C2S {
        username: "Steve_763".to_owned(),
        player_uuid: Some(uuid),
    });
    assert_packet_roundtrip(&LoginStart763C2S {
        username: "OfflinePlayer".to_owned(),
        player_uuid: None,
    });

    // SetCompression763S2C (positive and negative threshold).
    assert_packet_roundtrip(&SetCompression763S2C { threshold: 256 });
    assert_packet_roundtrip(&SetCompression763S2C { threshold: -1 });

    // LoginSuccess763S2C.
    assert_packet_roundtrip(&LoginSuccess763S2C {
        uuid,
        username: "Alex_763".to_owned(),
        properties_count: 0,
    });

    // LoginPlay763S2C with 3 dimensions + validated named-root NBT codec,
    // negative entity_id, previous_gamemode (-1), negative hashed_seed.
    let registry_codec_nbt = minimal_1_20_1_registry_codec_nbt();
    validate_named_nbt(&registry_codec_nbt).expect("valid codec NBT");
    let login_play = LoginPlay763S2C {
        entity_id: -42_763,
        is_hardcore: false,
        gamemode: 1,
        previous_gamemode: -1,
        dimension_names: vec![
            "minecraft:overworld".to_owned(),
            "minecraft:the_nether".to_owned(),
            "minecraft:the_end".to_owned(),
        ],
        registry_codec_nbt: registry_codec_nbt.clone(),
        dimension_type: "minecraft:overworld".to_owned(),
        dimension_name: "minecraft:overworld".to_owned(),
        hashed_seed: -9_123_456_789_012_345,
        max_players: 200,
        view_distance: 12,
        simulation_distance: 10,
        reduced_debug_info: false,
        enable_respawn_screen: true,
        is_debug: false,
        is_flat: true,
        has_death_location: false,
        portal_cooldown: 15,
    };
    assert_packet_roundtrip(&login_play);

    // Also test LoginPlay763S2C with has_death_location = true and negative portal_cooldown.
    assert_packet_roundtrip(&LoginPlay763S2C {
        has_death_location: true,
        previous_gamemode: 2,
        is_hardcore: true,
        portal_cooldown: -5,
        ..login_play
    });

    // SetDefaultSpawnPosition763S2C (modern 1.14+ packed coords + negative coords/angle).
    assert_packet_roundtrip(&SetDefaultSpawnPosition763S2C {
        location: WireBlockPos::new(-1024, -48, 2048),
        angle: -135.25,
    });

    // SynchronizePlayerPosition763S2C (negative coords and angles).
    assert_packet_roundtrip(&SynchronizePlayerPosition763S2C {
        x: -1234.5,
        y: -32.25,
        z: 9876.125,
        yaw: -179.5,
        pitch: -45.75,
        flags: 0x1F,
        teleport_id: -77,
    });

    // KeepAlive S2C & C2S with negative and large 64-bit IDs.
    assert_packet_roundtrip(&KeepAlive763S2C {
        id: -0x0123_4567_89AB_CDEF,
    });
    assert_packet_roundtrip(&KeepAlive763C2S {
        id: 0x7FFF_FFFF_0000_0001,
    });

    // SystemChat763S2C (chat box and action bar overlay).
    assert_packet_roundtrip(&SystemChat763S2C {
        json_content: "{\"text\":\"Welcome to 1.20.1 Forge!\"}".to_owned(),
        overlay: false,
    });
    assert_packet_roundtrip(&SystemChat763S2C {
        json_content: "{\"text\":\"Overlay alert\"}".to_owned(),
        overlay: true,
    });

    // ChatCommand763C2S (non-zero and negative timestamp/salt).
    assert_packet_roundtrip(&ChatCommand763C2S {
        command: "forge tps".to_owned(),
        timestamp: -1_700_000_000_123,
        salt: -0x55AA_1122_3344_5566,
    });
}

#[test]
fn wire_1_20_1_rejects_malformed_fields_and_decodes_signed_command_trailer() {
    // Reject non-finite floats in SetDefaultSpawnPosition763S2C and SynchronizePlayerPosition763S2C.
    let mut bad_spawn = WireWriter::new();
    bad_spawn.write_block_pos(WireBlockPos::new(10, 64, -10));
    bad_spawn.write_f32(f32::NAN);
    assert_eq!(
        SetDefaultSpawnPosition763S2C::decode(&bad_spawn.into_bytes()),
        Err(ProtoError::InvalidData)
    );

    let mut bad_pos = WireWriter::new();
    bad_pos.write_f64(f64::INFINITY);
    bad_pos.write_f64(64.0);
    bad_pos.write_f64(0.0);
    bad_pos.write_f32(0.0);
    bad_pos.write_f32(0.0);
    bad_pos.write_u8(0);
    bad_pos.write_varint(1);
    assert_eq!(
        SynchronizePlayerPosition763S2C::decode(&bad_pos.into_bytes()),
        Err(ProtoError::InvalidData)
    );

    // Reject negative properties_count in LoginSuccess763S2C.
    let mut bad_login_success = WireWriter::new();
    bad_login_success.write_uuid(&[1u8; 16]);
    bad_login_success.write_string("BadProps");
    bad_login_success.write_varint(-1);
    assert_eq!(
        LoginSuccess763S2C::decode(&bad_login_success.into_bytes()),
        Err(ProtoError::InvalidData)
    );

    // Reject non-boolean byte in SystemChat763S2C.
    let mut bad_chat = WireWriter::new();
    bad_chat.write_string("{\"text\":\"hi\"}");
    bad_chat.write_u8(2);
    assert_eq!(
        SystemChat763S2C::decode(&bad_chat.into_bytes()),
        Err(ProtoError::InvalidData)
    );

    // ChatCommand763C2S decodes a real 1.20.1 wire payload carrying a signed
    // argument (String + 256-byte signature) and non-zero ack bitset, while
    // still failing closed if trailing bytes or truncation are present.
    let mut signed_cmd = WireWriter::new();
    signed_cmd.write_string("say hello");
    signed_cmd.write_i64(1_700_000_000_000);
    signed_cmd.write_i64(987_654_321);
    signed_cmd.write_varint(1); // 1 argument signature
    signed_cmd.write_string("message");
    signed_cmd.write_raw(&[0xABu8; 256]);
    signed_cmd.write_varint(3); // ack offset
    signed_cmd.write_raw(&[0x01, 0x02, 0x03]); // FixedBitSet(20)
    let signed_bytes = signed_cmd.into_bytes();

    let decoded = ChatCommand763C2S::decode(&signed_bytes).expect("decode signed command");
    assert_eq!(
        decoded,
        ChatCommand763C2S {
            command: "say hello".to_owned(),
            timestamp: 1_700_000_000_000,
            salt: 987_654_321,
        }
    );

    let mut signed_trailing = signed_bytes.clone();
    signed_trailing.push(0xFF);
    assert_eq!(
        ChatCommand763C2S::decode(&signed_trailing),
        Err(ProtoError::TrailingBytes)
    );
    assert!(ChatCommand763C2S::decode(&signed_bytes[..signed_bytes.len() - 1]).is_err());
}
