//! Multi-era wire compatibility: 1.7.10 through 26.1 protocol adapter
//! plus Forge/FML, NeoForge, Fabric and Bukkit/Paper/Bungee custom
//! channel codecs. Every test drives non-zero input -> state mutation
//! (round-trip / classification / parsed host) -> asserted output.

use mchyper_proto::ProtoError;
use mchyper_proto::plugin_channel::{
    ChannelEcosystem, CustomPayloadPacket, HandshakeMarker, classify_channel,
    decode_register_channels, encode_register_channels, parse_handshake_host,
};
use mchyper_proto::version_adapter::{
    CanonicalPacketKind, SupportedProtocol, from_wire_packet_id, wire_packet_id,
};

#[test]
fn all_nine_eras_bijective_and_config_phase_accurate() {
    let expected: [(SupportedProtocol, &str, i32, bool); 9] = [
        (SupportedProtocol::V1_7_10, "1.7.10", 5, false),
        (SupportedProtocol::V1_12_2, "1.12.2", 340, false),
        (SupportedProtocol::V1_16_5, "1.16.5", 754, false),
        (SupportedProtocol::V1_18_2, "1.18.2", 758, false),
        (SupportedProtocol::V1_19_2, "1.19.2", 760, false),
        (SupportedProtocol::V1_20_1, "1.20.1", 763, false),
        (SupportedProtocol::V1_21_1, "1.21.1", 767, true),
        (SupportedProtocol::V1_21_4, "1.21.4", 769, true),
        (SupportedProtocol::V26_1, "26.1", 770, true),
    ];
    assert_eq!(SupportedProtocol::ALL.len(), 9);
    assert_eq!(SupportedProtocol::ALL, expected.map(|e| e.0));

    for (proto, name, wire, config_phase) in expected {
        assert_eq!(proto.version_name(), name);
        assert_eq!(proto.wire_version(), wire);
        assert_eq!(SupportedProtocol::from_wire_version(wire), Some(proto));
        assert_eq!(proto.uses_configuration_phase(), config_phase, "{name}");

        // Bijective round-trip for every canonical kind in every era.
        for kind in CanonicalPacketKind::ALL {
            let id = wire_packet_id(proto, kind);
            let back =
                from_wire_packet_id(proto, kind.connection_state(), id, kind.is_clientbound());
            assert_eq!(back, Some(kind), "{name} {kind:?} id {id:#x}");
            // Wrong direction must not resolve to this kind (1.7.10
            // shares the keep-alive id across directions).
            assert_ne!(
                from_wire_packet_id(proto, kind.connection_state(), id, !kind.is_clientbound(),),
                Some(kind),
                "{name} {kind:?} wrong direction",
            );
        }
        // Ids are unique within (state, direction) in this era.
        for (i, a) in CanonicalPacketKind::ALL.iter().enumerate() {
            for b in CanonicalPacketKind::ALL.iter().skip(i + 1) {
                if a.connection_state() == b.connection_state()
                    && a.is_clientbound() == b.is_clientbound()
                {
                    assert_ne!(
                        wire_packet_id(proto, *a),
                        wire_packet_id(proto, *b),
                        "{name} {a:?} vs {b:?}",
                    );
                }
            }
        }

        // Status JSON carries version, counts, escaped MOTD and both
        // legacy and modern mod-loader payloads.
        let json = proto.status_json("A \"quoted\" MOTD", 3, 20, 2);
        assert!(json.contains(&format!("\"name\":\"{name}\"")), "{json}");
        assert!(json.contains(&format!("\"protocol\":{wire}")), "{json}");
        assert!(json.contains("\"online\":3"), "{json}");
        assert!(json.contains("\"max\":20"), "{json}");
        assert!(json.contains("A \\\"quoted\\\" MOTD"), "{json}");
        assert!(json.contains("\"modinfo\""), "{json}");
        assert!(json.contains("\"FML\""), "{json}");
        assert!(json.contains("\"forgeData\""), "{json}");
        assert!(json.contains("\"neoforgeData\""), "{json}");
        assert!(json.contains("\"modCount\":2"), "{json}");
    }
    assert_eq!(SupportedProtocol::from_wire_version(999), None);
    assert_eq!(SupportedProtocol::from_wire_version(-1), None);
}

#[test]
fn forge_fml1_fml2_neoforge_fabric_bukkit_channel_roundtrips() {
    // Ecosystem classification across all six ecosystems.
    let cases: [(&str, ChannelEcosystem); 12] = [
        ("minecraft:brand", ChannelEcosystem::Vanilla),
        ("minecraft:settings", ChannelEcosystem::Vanilla),
        ("FML|HS", ChannelEcosystem::ForgeFml1),
        ("FML", ChannelEcosystem::ForgeFml1),
        ("fml:handshake", ChannelEcosystem::ForgeFml2),
        ("fml:loginwrapper", ChannelEcosystem::ForgeFml2),
        ("neoforge:register", ChannelEcosystem::NeoForge),
        ("c:register", ChannelEcosystem::NeoForge),
        ("fabric:registry/sync", ChannelEcosystem::Fabric),
        ("fabric-networking-api-v1", ChannelEcosystem::Fabric),
        ("minecraft:register", ChannelEcosystem::BukkitPaper),
        ("REGISTER", ChannelEcosystem::BukkitPaper),
    ];
    for (channel, expected) in cases {
        assert_eq!(classify_channel(channel), expected, "{channel}");
        // BungeeCord channel also classifies as BukkitPaper.
        assert_eq!(
            classify_channel("bungeecord:main"),
            ChannelEcosystem::BukkitPaper
        );
    }

    // NUL-delimited register codec round-trip (mutation between).
    let channels = [
        "minecraft:register",
        "fml:handshake",
        "fabric:registry/sync",
    ];
    let encoded = encode_register_channels(&channels);
    assert_eq!(
        encoded,
        b"minecraft:register\0fml:handshake\0fabric:registry/sync".to_vec()
    );
    let decoded = decode_register_channels(&encoded).expect("decode register");
    assert_eq!(decoded, channels.map(String::from));
    // A trailing-NUL variant from Bukkit/Velocity decodes identically.
    let mut trailing = encoded.clone();
    trailing.push(0);
    assert_eq!(
        decode_register_channels(&trailing).expect("decode trailing"),
        decoded
    );
    // Single REGISTER channel.
    let single = encode_register_channels(&["REGISTER"]);
    assert_eq!(single, b"REGISTER".to_vec());
    assert_eq!(
        decode_register_channels(&single).expect("single"),
        vec!["REGISTER".to_owned()]
    );

    // CustomPayloadPacket round-trip with non-zero binary payload.
    let packet = CustomPayloadPacket {
        channel: "fml:loginwrapper".to_owned(),
        data: vec![0x01, 0x02, 0x7F, 0x00, 0xFF, 42],
    };
    let wire = packet.encode();
    let back = CustomPayloadPacket::decode(&wire).expect("payload decode");
    assert_eq!(back, packet);
    assert_eq!(back.ecosystem(), ChannelEcosystem::ForgeFml2);
    let neo = CustomPayloadPacket::new("neoforge:register", vec![9, 8, 7]);
    assert_eq!(
        CustomPayloadPacket::decode(&neo.encode()).expect("neo"),
        neo
    );
    assert_eq!(neo.ecosystem(), ChannelEcosystem::NeoForge);
    let fabric = CustomPayloadPacket::new("fabric:registry/sync", vec![1]);
    assert_eq!(
        CustomPayloadPacket::decode(&fabric.encode()).expect("fabric"),
        fabric
    );

    // Handshake host markers.
    let fml1 = parse_handshake_host("play.example.com\0FML\0");
    assert_eq!(fml1.clean_host, "play.example.com");
    assert_eq!(fml1.marker, HandshakeMarker::ForgeFml1);
    assert!(fml1.is_forge());

    let fml2 = parse_handshake_host("play.example.com\0FML2\0");
    assert_eq!(fml2.clean_host, "play.example.com");
    assert_eq!(fml2.marker, HandshakeMarker::ForgeFml2);

    let fml3 = parse_handshake_host("play.example.com\0FML3\0");
    assert_eq!(fml3.clean_host, "play.example.com");
    assert_eq!(fml3.marker, HandshakeMarker::ForgeFml3);

    let fml1_extra = parse_handshake_host(concat!("localhost", "\0", "FML", "\0", "2"));
    assert_eq!(fml1_extra.marker, HandshakeMarker::ForgeFml1);
    assert_eq!(fml1_extra.extra_fields, vec!["2".to_owned()]);

    let bungee = parse_handshake_host(concat!(
        "mc.example.net",
        "\0",
        "203.0.113.7",
        "\0",
        "00000000-0000-0000-0000-000000000001",
        "\0",
        "[]"
    ));
    assert_eq!(bungee.clean_host, "mc.example.net");
    assert_eq!(bungee.marker, HandshakeMarker::BungeeCord);
    assert!(bungee.is_bungeecord());
    assert_eq!(bungee.extra_fields[0], "203.0.113.7");
    assert_eq!(
        bungee.extra_fields[1],
        "00000000-0000-0000-0000-000000000001"
    );
    assert_eq!(bungee.extra_fields[2], "[]");

    let plain = parse_handshake_host("plain.example.com");
    assert_eq!(plain.clean_host, "plain.example.com");
    assert_eq!(plain.marker, HandshakeMarker::None);
    assert!(plain.extra_fields.is_empty());
}

#[test]
fn malformed_channel_payloads_fail_closed() {
    // Non-UTF-8 register payload.
    assert_eq!(
        decode_register_channels(&[0xFF, 0xFE, 0x00, b'a']),
        Err(ProtoError::InvalidUtf8)
    );
    // Empty payload and empty channel entries.
    assert_eq!(decode_register_channels(&[]), Err(ProtoError::InvalidData));
    assert_eq!(decode_register_channels(&[0]), Err(ProtoError::InvalidData));
    assert_eq!(
        decode_register_channels(b"a\0\0b"),
        Err(ProtoError::InvalidData)
    );
    assert_eq!(
        decode_register_channels(b"\0a"),
        Err(ProtoError::InvalidData)
    );
    // Oversized payload.
    let oversized = vec![b'a'; 40_000];
    assert_eq!(
        decode_register_channels(&oversized),
        Err(ProtoError::TooLarge)
    );

    // Truncated / malformed CustomPayloadPacket frames.
    let good = CustomPayloadPacket::new("minecraft:register", vec![1, 2, 3]);
    let wire = good.encode();
    assert!(wire.len() > 3);
    // Truncated inside the channel string.
    assert_eq!(
        CustomPayloadPacket::decode(&wire[..2]),
        Err(ProtoError::Truncated)
    );
    assert_eq!(CustomPayloadPacket::decode(&[]), Err(ProtoError::Truncated));
    // Invalid UTF-8 in the channel string: VarInt len 2 + 0xFF 0xFE.
    assert_eq!(
        CustomPayloadPacket::decode(&[0x02, 0xFF, 0xFE]),
        Err(ProtoError::InvalidUtf8)
    );
    // Empty channel name (length 0) is rejected.
    assert_eq!(
        CustomPayloadPacket::decode(&[0x00, 0x01]),
        Err(ProtoError::InvalidData)
    );
    // Declared channel length far beyond the input: truncated.
    assert_eq!(
        CustomPayloadPacket::decode(&[0x7F, b'a']),
        Err(ProtoError::Truncated)
    );
    // Mutation proof: one altered payload byte does not decode to the original.
    let mut tampered = wire.clone();
    let last = tampered.len() - 1;
    tampered[last] ^= 0xFF;
    let decoded = CustomPayloadPacket::decode(&tampered).expect("tampered payload still frames");
    assert_ne!(decoded, good);
    assert_eq!(decoded.channel, good.channel);
}
