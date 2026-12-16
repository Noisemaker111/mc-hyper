//! Wire compliance for the NeoForge 1.21.1 Configuration handshake
//! codecs in `neoforge_1_21_1`. Every payload round-trips non-zero
//! input through encode -> decode -> equality and through
//! `CustomPayloadPacket::encode`/`decode` wrapping; truncated,
//! trailing-garbage, negative-count, and invalid-identifier input is
//! rejected.

use std::fmt::Debug;

use mchyper_proto::ProtoError;
use mchyper_proto::codec::WireWriter;
use mchyper_proto::neoforge_1_21_1::{
    CHANNEL_COMMON_REGISTER, CHANNEL_COMMON_VERSION, CHANNEL_NEOFORGE_CONFIG_FILE,
    CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_COMPLETED, CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_START,
    CHANNEL_NEOFORGE_KNOWN_DATA_MAPS, CHANNEL_NEOFORGE_KNOWN_DATA_MAPS_REPLY,
    CHANNEL_NEOFORGE_MODDED_NETWORK_QUERY, CHANNEL_NEOFORGE_MODDED_NETWORK_SETUP,
    CHANNEL_NEOFORGE_SYNC_TIERS, CommonRegisterPayload, CommonVersionPayload, ConfigFilePayload,
    FrozenRegistrySyncCompletedPayload, FrozenRegistrySyncStartPayload, KnownDataMapKey,
    KnownRegistryDataMapsPayload, ModdedNetworkComponent, ModdedNetworkQueryPayload,
    ModdedNetworkSetupPayload, neoforge_1_21_1_config_handshake_burst,
};
use mchyper_proto::plugin_channel::CustomPayloadPacket;

fn check<T: Debug + PartialEq>(
    value: &T,
    encode: impl Fn(&T) -> Vec<u8>,
    decode: impl Fn(&[u8]) -> Result<T, ProtoError>,
    to_custom: impl Fn(&T) -> CustomPayloadPacket,
    channel: &str,
) {
    let encoded = encode(value);
    assert!(!encoded.is_empty(), "non-empty input must encode non-empty");
    assert_eq!(decode(&encoded).expect("decode own encoding"), *value);

    // Custom-payload wrapping round-trips and carries the channel.
    let packet = to_custom(value);
    assert_eq!(packet.channel, channel);
    assert_eq!(packet.data, encoded);
    let wire = packet.encode();
    let frame = CustomPayloadPacket::decode(&wire).expect("custom frame");
    assert_eq!(frame, packet);
    assert_eq!(decode(&frame.data).expect("decode wrapped body"), *value);

    // Trailing garbage and truncation fail closed.
    let mut trailing = encoded.clone();
    trailing.push(0xA5);
    assert_eq!(decode(&trailing), Err(ProtoError::TrailingBytes));
    let mut truncated = encoded;
    truncated.pop();
    assert!(decode(&truncated).is_err(), "truncated body must be rejected");
    assert!(decode(&[]).is_err(), "empty body must be rejected");
}

fn component(id: &str, version: &str, optional: bool) -> ModdedNetworkComponent {
    ModdedNetworkComponent {
        id: id.to_owned(),
        version: version.to_owned(),
        optional,
    }
}

#[test]
fn channel_constants_are_exact() {
    assert_eq!(CHANNEL_COMMON_REGISTER, "c:register");
    assert_eq!(CHANNEL_COMMON_VERSION, "c:version");
    assert_eq!(
        CHANNEL_NEOFORGE_MODDED_NETWORK_QUERY,
        "neoforge:modded_network_query"
    );
    assert_eq!(
        CHANNEL_NEOFORGE_MODDED_NETWORK_SETUP,
        "neoforge:modded_network_setup"
    );
    assert_eq!(
        CHANNEL_NEOFORGE_KNOWN_DATA_MAPS,
        "neoforge:known_registry_data_maps"
    );
    assert_eq!(
        CHANNEL_NEOFORGE_KNOWN_DATA_MAPS_REPLY,
        "neoforge:known_registry_data_maps_reply"
    );
    assert_eq!(CHANNEL_NEOFORGE_CONFIG_FILE, "neoforge:config_file");
    assert_eq!(
        CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_START,
        "neoforge:frozen_registry_sync_start"
    );
    assert_eq!(
        CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_COMPLETED,
        "neoforge:frozen_registry_sync_completed"
    );
    assert_eq!(CHANNEL_NEOFORGE_SYNC_TIERS, "neoforge:sync_tiers");
}

#[test]
fn common_version_roundtrips_and_defaults_to_1() {
    assert_eq!(CommonVersionPayload::default().versions, vec![1]);
    let value = CommonVersionPayload {
        versions: vec![1, 2, 300],
    };
    check(
        &value,
        CommonVersionPayload::encode,
        CommonVersionPayload::decode,
        CommonVersionPayload::to_custom_payload,
        CHANNEL_COMMON_VERSION,
    );
    assert_eq!(
        CommonVersionPayload::decode(&CommonVersionPayload::default().encode()),
        Ok(CommonVersionPayload::default())
    );
    let empty = CommonVersionPayload { versions: Vec::new() };
    assert_eq!(
        CommonVersionPayload::decode(&empty.encode()),
        Ok(empty)
    );
}

#[test]
fn common_register_roundtrips_channels() {
    let value = CommonRegisterPayload {
        version: 1,
        channels: vec![
            "neoforge:modded_network_query".to_owned(),
            "mymod:channel".to_owned(),
            "minecraft:brand".to_owned(),
        ],
    };
    check(
        &value,
        CommonRegisterPayload::encode,
        CommonRegisterPayload::decode,
        CommonRegisterPayload::to_custom_payload,
        CHANNEL_COMMON_REGISTER,
    );
    let decoded = CommonRegisterPayload::decode(&value.encode()).expect("decode");
    assert_eq!(decoded.version, 1);
    assert_eq!(decoded.channels.len(), 3);
}

#[test]
fn modded_network_component_and_query_roundtrip() {
    let single = component("mymod:channel", "1", true);
    assert_eq!(
        ModdedNetworkComponent::decode(&single.encode()),
        Ok(single.clone())
    );
    let mut trailing = single.encode();
    trailing.push(0x00);
    assert_eq!(
        ModdedNetworkComponent::decode(&trailing),
        Err(ProtoError::TrailingBytes)
    );

    let value = ModdedNetworkQueryPayload {
        configuration_components: vec![
            component("neoforge:config_file", "1", true),
            component("mymod:config_sync", "2", false),
        ],
        play_components: vec![component("mymod:play_sync", "1", true)],
    };
    check(
        &value,
        ModdedNetworkQueryPayload::encode,
        ModdedNetworkQueryPayload::decode,
        ModdedNetworkQueryPayload::to_custom_payload,
        CHANNEL_NEOFORGE_MODDED_NETWORK_QUERY,
    );
    let decoded = ModdedNetworkQueryPayload::decode(&value.encode()).expect("decode");
    assert!(!decoded.configuration_components[1].optional);
    assert_eq!(decoded.play_components[0].id, "mymod:play_sync");
}

#[test]
fn modded_network_setup_roundtrips_pairs() {
    let value = ModdedNetworkSetupPayload {
        protocol_version: 1,
        configuration_channels: vec![
            ("neoforge:config_file".to_owned(), "1".to_owned()),
            ("mymod:config_sync".to_owned(), "2".to_owned()),
        ],
        play_channels: vec![("mymod:play_sync".to_owned(), "1".to_owned())],
    };
    check(
        &value,
        ModdedNetworkSetupPayload::encode,
        ModdedNetworkSetupPayload::decode,
        ModdedNetworkSetupPayload::to_custom_payload,
        CHANNEL_NEOFORGE_MODDED_NETWORK_SETUP,
    );
    let decoded = ModdedNetworkSetupPayload::decode(&value.encode()).expect("decode");
    assert_eq!(decoded.protocol_version, 1);
    assert_eq!(decoded.configuration_channels[1].1, "2");
    assert_eq!(decoded.play_channels.len(), 1);
}

#[test]
fn known_registry_data_maps_roundtrip_and_reply_channel() {
    let key = KnownDataMapKey {
        registry: "minecraft:item".to_owned(),
        id: "mymod:extra_loot".to_owned(),
    };
    assert_eq!(KnownDataMapKey::decode(&key.encode()), Ok(key));

    let value = KnownRegistryDataMapsPayload {
        data_maps: vec![
            KnownDataMapKey {
                registry: "minecraft:block".to_owned(),
                id: "mymod:flammable".to_owned(),
            },
            KnownDataMapKey {
                registry: "minecraft:item".to_owned(),
                id: "mymod:extra_loot".to_owned(),
            },
        ],
    };
    check(
        &value,
        KnownRegistryDataMapsPayload::encode,
        KnownRegistryDataMapsPayload::decode,
        KnownRegistryDataMapsPayload::to_custom_payload,
        CHANNEL_NEOFORGE_KNOWN_DATA_MAPS,
    );

    // The same body travels on the reply channel unchanged.
    let reply = value.to_custom_payload_reply();
    assert_eq!(reply.channel, CHANNEL_NEOFORGE_KNOWN_DATA_MAPS_REPLY);
    let frame = CustomPayloadPacket::decode(&reply.encode()).expect("reply frame");
    assert_eq!(
        KnownRegistryDataMapsPayload::decode(&frame.data),
        Ok(value.clone())
    );
}

#[test]
fn config_file_roundtrips_name_and_contents() {
    let value = ConfigFilePayload {
        file_name: "server.toml".to_owned(),
        contents: b"[section]\nkey = \"value\"\ncount = 42\n".to_vec(),
    };
    check(
        &value,
        ConfigFilePayload::encode,
        ConfigFilePayload::decode,
        ConfigFilePayload::to_custom_payload,
        CHANNEL_NEOFORGE_CONFIG_FILE,
    );
    let decoded = ConfigFilePayload::decode(&value.encode()).expect("decode");
    assert_eq!(decoded.file_name, "server.toml");
    assert_eq!(decoded.contents.len(), value.contents.len());
    assert!(!decoded.contents.is_empty());
}

#[test]
fn frozen_registry_sync_start_roundtrips_registries() {
    let value = FrozenRegistrySyncStartPayload {
        to_access: vec![
            "minecraft:block".to_owned(),
            "minecraft:item".to_owned(),
            "mymod:widget".to_owned(),
        ],
    };
    check(
        &value,
        FrozenRegistrySyncStartPayload::encode,
        FrozenRegistrySyncStartPayload::decode,
        FrozenRegistrySyncStartPayload::to_custom_payload,
        CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_START,
    );
}

#[test]
fn frozen_registry_sync_completed_is_empty_marker() {
    let value = FrozenRegistrySyncCompletedPayload;
    assert!(value.encode().is_empty());
    assert_eq!(
        FrozenRegistrySyncCompletedPayload::decode(&value.encode()),
        Ok(value)
    );
    assert_eq!(
        FrozenRegistrySyncCompletedPayload::decode(&[0x00]),
        Err(ProtoError::TrailingBytes)
    );
    let packet = value.to_custom_payload();
    assert_eq!(packet.channel, CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_COMPLETED);
    assert!(packet.data.is_empty());
    let frame = CustomPayloadPacket::decode(&packet.encode()).expect("custom frame");
    assert_eq!(frame, packet);
    assert_eq!(
        FrozenRegistrySyncCompletedPayload::decode(&frame.data),
        Ok(value)
    );
}

#[test]
fn handshake_burst_is_clean_ordered_s2c_sequence() {
    let config_channels = vec![
        ("neoforge:config_file".to_owned(), "1".to_owned()),
        ("mymod:config_sync".to_owned(), "2".to_owned()),
    ];
    let play_channels = vec![("mymod:play_sync".to_owned(), "1".to_owned())];
    let burst = neoforge_1_21_1_config_handshake_burst(&config_channels, &play_channels);
    assert_eq!(burst.len(), 5);
    let channels: Vec<&str> = burst.iter().map(|p| p.channel.as_str()).collect();
    assert_eq!(
        channels,
        vec![
            CHANNEL_COMMON_VERSION,
            CHANNEL_NEOFORGE_MODDED_NETWORK_SETUP,
            CHANNEL_NEOFORGE_KNOWN_DATA_MAPS,
            CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_START,
            CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_COMPLETED,
        ]
    );
    // Every packet survives CustomPayloadPacket encode/decode unchanged
    // and its body strictly decodes as its payload type.
    for packet in &burst {
        let frame = CustomPayloadPacket::decode(&packet.encode()).expect("custom frame");
        assert_eq!(&frame, packet);
    }
    assert_eq!(
        CommonVersionPayload::decode(&burst[0].data),
        Ok(CommonVersionPayload::default())
    );
    let setup = ModdedNetworkSetupPayload::decode(&burst[1].data).expect("setup body");
    assert_eq!(setup.protocol_version, 1);
    assert_eq!(setup.configuration_channels, config_channels);
    assert_eq!(setup.play_channels, play_channels);
    assert_eq!(
        KnownRegistryDataMapsPayload::decode(&burst[2].data),
        Ok(KnownRegistryDataMapsPayload::default())
    );
    assert_eq!(
        FrozenRegistrySyncStartPayload::decode(&burst[3].data),
        Ok(FrozenRegistrySyncStartPayload::default())
    );
    assert_eq!(
        FrozenRegistrySyncCompletedPayload::decode(&burst[4].data),
        Ok(FrozenRegistrySyncCompletedPayload)
    );
    assert!(burst[4].data.is_empty());

    // Empty channel lists still produce the full ordered sequence.
    let empty_burst = neoforge_1_21_1_config_handshake_burst(&[], &[]);
    assert_eq!(empty_burst.len(), 5);
    let setup = ModdedNetworkSetupPayload::decode(&empty_burst[1].data).expect("setup body");
    assert!(setup.configuration_channels.is_empty());
    assert!(setup.play_channels.is_empty());
}

#[test]
fn negative_varint_counts_are_rejected() {
    // c:version count.
    let mut w = WireWriter::new();
    w.write_varint(-1);
    assert_eq!(
        CommonVersionPayload::decode(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );
    // c:register channel count (after the version).
    let mut w = WireWriter::new();
    w.write_varint(1);
    w.write_varint(-3);
    assert_eq!(
        CommonRegisterPayload::decode(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );
    // modded_network_query first count.
    let mut w = WireWriter::new();
    w.write_varint(-1);
    assert_eq!(
        ModdedNetworkQueryPayload::decode(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );
    // modded_network_query play count (after an empty config list).
    let mut w = WireWriter::new();
    w.write_varint(0);
    w.write_varint(-2);
    assert_eq!(
        ModdedNetworkQueryPayload::decode(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );
    // modded_network_setup configuration count (after protocol version).
    let mut w = WireWriter::new();
    w.write_varint(1);
    w.write_varint(-1);
    assert_eq!(
        ModdedNetworkSetupPayload::decode(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );
    // modded_network_setup play count.
    let mut w = WireWriter::new();
    w.write_varint(1);
    w.write_varint(0);
    w.write_varint(-4);
    assert_eq!(
        ModdedNetworkSetupPayload::decode(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );
    // known_registry_data_maps count.
    let mut w = WireWriter::new();
    w.write_varint(-1);
    assert_eq!(
        KnownRegistryDataMapsPayload::decode(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );
    // config_file contents length.
    let mut w = WireWriter::new();
    w.write_string("server.toml");
    w.write_varint(-1);
    assert_eq!(
        ConfigFilePayload::decode(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );
    // frozen_registry_sync_start count.
    let mut w = WireWriter::new();
    w.write_varint(-1);
    assert_eq!(
        FrozenRegistrySyncStartPayload::decode(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );
}

#[test]
fn invalid_identifiers_without_colon_are_rejected() {
    // c:register channel with no colon, and an empty channel.
    for bad in ["register", "", ":path", "ns:", "ns:path:extra", "my mod:path"] {
        let value = CommonRegisterPayload {
            version: 1,
            channels: vec![bad.to_owned()],
        };
        assert_eq!(
            CommonRegisterPayload::decode(&value.encode()),
            Err(ProtoError::InvalidData),
            "channel {bad:?} must be rejected"
        );
    }
    // Component id with no colon.
    let bad_component = component("channel", "1", true);
    assert_eq!(
        ModdedNetworkComponent::decode(&bad_component.encode()),
        Err(ProtoError::InvalidData)
    );
    let bad_query = ModdedNetworkQueryPayload {
        configuration_components: vec![component("channel", "1", true)],
        play_components: Vec::new(),
    };
    assert_eq!(
        ModdedNetworkQueryPayload::decode(&bad_query.encode()),
        Err(ProtoError::InvalidData)
    );
    // Setup channel with no colon.
    let bad_setup = ModdedNetworkSetupPayload {
        protocol_version: 1,
        configuration_channels: vec![("channel".to_owned(), "1".to_owned())],
        play_channels: Vec::new(),
    };
    assert_eq!(
        ModdedNetworkSetupPayload::decode(&bad_setup.encode()),
        Err(ProtoError::InvalidData)
    );
    // Known-data-map registry and id with no colon.
    for bad_key in [
        KnownDataMapKey {
            registry: "item".to_owned(),
            id: "mymod:extra".to_owned(),
        },
        KnownDataMapKey {
            registry: "minecraft:item".to_owned(),
            id: "extra".to_owned(),
        },
    ] {
        let value = KnownRegistryDataMapsPayload {
            data_maps: vec![bad_key],
        };
        assert_eq!(
            KnownRegistryDataMapsPayload::decode(&value.encode()),
            Err(ProtoError::InvalidData)
        );
    }
    // Frozen-registry-sync-start registry with no colon.
    let bad_start = FrozenRegistrySyncStartPayload {
        to_access: vec!["block".to_owned()],
    };
    assert_eq!(
        FrozenRegistrySyncStartPayload::decode(&bad_start.encode()),
        Err(ProtoError::InvalidData)
    );
}

#[test]
fn truncated_and_invalid_bool_bodies_are_rejected() {
    // Count promises components that are not present.
    let mut w = WireWriter::new();
    w.write_varint(2);
    w.write_string("mymod:channel");
    assert!(ModdedNetworkQueryPayload::decode(&w.into_bytes()).is_err());
    // Boolean byte other than 0/1.
    let mut w = WireWriter::new();
    w.write_string("mymod:channel");
    w.write_string("1");
    w.write_u8(2);
    assert_eq!(
        ModdedNetworkComponent::decode(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );
    // Every payload rejects a lone continuation byte (truncated VarInt).
    assert!(CommonVersionPayload::decode(&[0x80]).is_err());
    assert!(CommonRegisterPayload::decode(&[0x80]).is_err());
    assert!(ModdedNetworkQueryPayload::decode(&[0x80]).is_err());
    assert!(ModdedNetworkSetupPayload::decode(&[0x80]).is_err());
    assert!(KnownRegistryDataMapsPayload::decode(&[0x80]).is_err());
    assert!(ConfigFilePayload::decode(&[0x80]).is_err());
    assert!(FrozenRegistrySyncStartPayload::decode(&[0x80]).is_err());
}
