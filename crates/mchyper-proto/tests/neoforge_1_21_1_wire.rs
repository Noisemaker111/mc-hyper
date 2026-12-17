//! Wire compliance for the real NeoForge 21.1.267 Configuration
//! handshake codecs in `neoforge_1_21_1`. Every payload round-trips
//! non-zero input through encode -> decode -> equality and through
//! `CustomPayloadPacket::encode`/`decode` wrapping; truncated,
//! trailing-garbage, negative-count, invalid-identifier, invalid-ordinal,
//! and invalid-boolean input is rejected.

use std::fmt::Debug;

use mchyper_proto::ProtoError;
use mchyper_proto::codec::WireWriter;
use mchyper_proto::neoforge_1_21_1::{
    CHANNEL_COMMON_REGISTER, CHANNEL_COMMON_VERSION, CHANNEL_NEOFORGE_CONFIG_FILE,
    CHANNEL_NEOFORGE_FROZEN_REGISTRY, CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_COMPLETED,
    CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_START, CHANNEL_NEOFORGE_KNOWN_DATA_MAPS,
    CHANNEL_NEOFORGE_KNOWN_DATA_MAPS_REPLY, CHANNEL_NEOFORGE_MODDED_NETWORK_QUERY,
    CHANNEL_NEOFORGE_MODDED_NETWORK_SETUP, CHANNEL_NEOFORGE_NETWORK, CHANNEL_NEOFORGE_REGISTER,
    CHANNEL_NEOFORGE_SYNC_TIERS, COMMON_PROTOCOL_CONFIGURATION, COMMON_PROTOCOL_PLAY,
    CommonRegisterPayload, CommonVersionPayload, ConfigFilePayload, ConnectionProtocol,
    FrozenRegistryPayload, FrozenRegistrySyncCompletedPayload, FrozenRegistrySyncStartPayload,
    KnownDataMapKey, KnownRegistryDataMapsPayload, KnownRegistryDataMapsReplyPayload,
    ModdedNetworkComponent, ModdedNetworkPayload, ModdedNetworkQueryPayload,
    ModdedNetworkSetupPayload, NetworkChannel, NetworkChannelEntry, PacketFlow,
    neoforge_1_21_1_config_handshake_burst, neoforge_1_21_1_negotiated_burst,
    neoforge_1_21_1_negotiated_burst_with_configs,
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
    assert!(
        decode(&truncated).is_err(),
        "truncated body must be rejected"
    );
    // Empty-body rejection is payload-specific (the completed marker):
    // every payload here except FrozenRegistrySyncCompleted requires at
    // least a count/version byte, so empty must be rejected.
    assert!(decode(&[]).is_err(), "empty body must be rejected");
}

fn component(
    id: &str,
    version: &str,
    flow: Option<PacketFlow>,
    optional: bool,
) -> ModdedNetworkComponent {
    ModdedNetworkComponent::new(id, version, flow, optional)
}

#[test]
fn channel_constants_are_exact_neoforge_21_1_267() {
    assert_eq!(CHANNEL_COMMON_REGISTER, "c:register");
    assert_eq!(CHANNEL_COMMON_VERSION, "c:version");
    // NOTE: `neoforge:register`, NOT `neoforge:modded_network_query`.
    assert_eq!(CHANNEL_NEOFORGE_REGISTER, "neoforge:register");
    assert_eq!(CHANNEL_NEOFORGE_MODDED_NETWORK_QUERY, "neoforge:register");
    // NOTE: `neoforge:network`, NOT `neoforge:modded_network_setup`.
    assert_eq!(CHANNEL_NEOFORGE_NETWORK, "neoforge:network");
    assert_eq!(CHANNEL_NEOFORGE_MODDED_NETWORK_SETUP, "neoforge:network");
    assert_eq!(
        CHANNEL_NEOFORGE_KNOWN_DATA_MAPS,
        "neoforge:known_registry_data_maps"
    );
    assert_eq!(
        CHANNEL_NEOFORGE_KNOWN_DATA_MAPS_REPLY,
        "neoforge:known_registry_data_maps_reply"
    );
    assert_eq!(CHANNEL_NEOFORGE_CONFIG_FILE, "neoforge:config_file");
    assert_eq!(CHANNEL_NEOFORGE_FROZEN_REGISTRY, "neoforge:frozen_registry");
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
fn protocol_and_flow_ordinals_are_exact() {
    assert_eq!(ConnectionProtocol::Handshaking.ordinal(), 0);
    assert_eq!(ConnectionProtocol::Play.ordinal(), 1);
    assert_eq!(ConnectionProtocol::Status.ordinal(), 2);
    assert_eq!(ConnectionProtocol::Login.ordinal(), 3);
    assert_eq!(ConnectionProtocol::Configuration.ordinal(), 4);
    for protocol in ConnectionProtocol::ALL {
        assert_eq!(
            ConnectionProtocol::from_ordinal(protocol.ordinal()),
            Ok(protocol)
        );
    }
    assert_eq!(
        ConnectionProtocol::from_ordinal(-1),
        Err(ProtoError::InvalidData)
    );
    assert_eq!(
        ConnectionProtocol::from_ordinal(5),
        Err(ProtoError::InvalidData)
    );
    assert_eq!(ConnectionProtocol::Configuration.id(), "configuration");
    assert_eq!(ConnectionProtocol::Play.id(), "play");

    assert_eq!(PacketFlow::Serverbound.ordinal(), 0);
    assert_eq!(PacketFlow::Clientbound.ordinal(), 1);
    assert_eq!(PacketFlow::from_ordinal(2), Err(ProtoError::InvalidData));
    assert_eq!(PacketFlow::from_ordinal(-1), Err(ProtoError::InvalidData));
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
    let empty = CommonVersionPayload {
        versions: Vec::new(),
    };
    assert_eq!(CommonVersionPayload::decode(&empty.encode()), Ok(empty));
    // Exact bytes: count 1 + version 1.
    assert_eq!(CommonVersionPayload::default().encode(), vec![0x01, 0x01]);
}

#[test]
fn common_register_carries_protocol_string_between_version_and_channels() {
    let value = CommonRegisterPayload {
        version: 1,
        protocol: COMMON_PROTOCOL_CONFIGURATION.to_owned(),
        channels: vec![
            "neoforge:register".to_owned(),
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
    assert_eq!(decoded.protocol, "configuration");
    assert_eq!(decoded.channels.len(), 3);

    // Exact bytes: version, protocol string, count, channels.
    let mut w = WireWriter::new();
    w.write_varint(1);
    w.write_string("play");
    w.write_varint(1);
    w.write_string("mymod:channel");
    let play_value = CommonRegisterPayload::play(vec!["mymod:channel".to_owned()]);
    assert_eq!(play_value.encode(), w.into_bytes());
    assert_eq!(
        CommonRegisterPayload::configuration(vec![]).protocol,
        COMMON_PROTOCOL_CONFIGURATION
    );
    assert_eq!(
        CommonRegisterPayload::play(vec![]).protocol,
        COMMON_PROTOCOL_PLAY
    );

    // Unknown protocol ids are rejected.
    let bad = CommonRegisterPayload {
        version: 1,
        protocol: "login".to_owned(),
        channels: vec!["mymod:channel".to_owned()],
    };
    assert_eq!(
        CommonRegisterPayload::decode(&bad.encode()),
        Err(ProtoError::InvalidData)
    );
}

#[test]
fn modded_network_component_and_query_roundtrip_exact_map_shape() {
    let single = component("mymod:channel", "1", Some(PacketFlow::Clientbound), true);
    assert_eq!(
        ModdedNetworkComponent::decode(&single.encode()),
        Ok(single.clone())
    );
    let no_flow = component("mymod:other", "2", None, false);
    assert_eq!(
        ModdedNetworkComponent::decode(&no_flow.encode()),
        Ok(no_flow)
    );
    let mut trailing = single.encode();
    trailing.push(0x00);
    assert_eq!(
        ModdedNetworkComponent::decode(&trailing),
        Err(ProtoError::TrailingBytes)
    );

    let value = ModdedNetworkQueryPayload::from_configuration_and_play(
        vec![
            component(
                "neoforge:config_file",
                "1",
                Some(PacketFlow::Clientbound),
                true,
            ),
            component(
                "neoforge:frozen_registry_sync_start",
                "1",
                Some(PacketFlow::Clientbound),
                true,
            ),
            component("mymod:config_sync", "2", None, false),
        ],
        vec![component(
            "mymod:play_sync",
            "1",
            Some(PacketFlow::Serverbound),
            true,
        )],
    );
    check(
        &value,
        ModdedNetworkQueryPayload::encode,
        ModdedNetworkQueryPayload::decode,
        ModdedNetworkQueryPayload::to_custom_payload,
        CHANNEL_NEOFORGE_REGISTER,
    );
    let decoded = ModdedNetworkQueryPayload::decode(&value.encode()).expect("decode");
    assert!(!decoded.configuration_components()[2].optional);
    assert_eq!(decoded.play_components()[0].id, "mymod:play_sync");
    assert_eq!(
        decoded.play_components()[0].flow,
        Some(PacketFlow::Serverbound)
    );
    assert!(decoded.offers(
        ConnectionProtocol::Configuration,
        "neoforge:frozen_registry_sync_start"
    ));
    assert!(!decoded.offers(ConnectionProtocol::Play, "neoforge:config_file"));

    // Exact empty-query bytes (the S2C trigger): a single zero byte.
    assert_eq!(ModdedNetworkQueryPayload::empty().encode(), vec![0x00]);
    let packet = ModdedNetworkQueryPayload::empty_query_packet();
    assert_eq!(packet.channel, "neoforge:register");
    assert_eq!(packet.data, vec![0x00]);
    assert_eq!(
        ModdedNetworkQueryPayload::decode(&[0x00]),
        Ok(ModdedNetworkQueryPayload::empty())
    );

    // Exact bytes for one play component: map count, protocol ordinal
    // (play=1), component count, id, version, flow-present, flow, optional.
    let mut w = WireWriter::new();
    w.write_varint(1); // map count
    w.write_varint(1); // play ordinal
    w.write_varint(1); // component count
    w.write_string("mymod:play_sync");
    w.write_string("1");
    w.write_bool(true);
    w.write_varint(0); // serverbound
    w.write_bool(true);
    let one = ModdedNetworkQueryPayload {
        by_protocol: vec![(
            ConnectionProtocol::Play,
            vec![component(
                "mymod:play_sync",
                "1",
                Some(PacketFlow::Serverbound),
                true,
            )],
        )],
    };
    assert_eq!(one.encode(), w.into_bytes());
}

#[test]
fn modded_network_payload_roundtrips_nested_maps() {
    let value = ModdedNetworkPayload {
        by_protocol: vec![
            (
                ConnectionProtocol::Configuration,
                vec![
                    NetworkChannelEntry::new("neoforge:config_file", "1"),
                    NetworkChannelEntry {
                        channel: "mymod:config_sync".to_owned(),
                        network_channel: NetworkChannel::new("mymod:config_sync", "2"),
                    },
                ],
            ),
            (
                ConnectionProtocol::Play,
                vec![NetworkChannelEntry::new("mymod:play_sync", "1")],
            ),
        ],
    };
    check(
        &value,
        ModdedNetworkPayload::encode,
        ModdedNetworkPayload::decode,
        ModdedNetworkPayload::to_custom_payload,
        CHANNEL_NEOFORGE_NETWORK,
    );
    let decoded = ModdedNetworkPayload::decode(&value.encode()).expect("decode");
    assert_eq!(
        decoded.channel_ids(ConnectionProtocol::Configuration),
        vec!["neoforge:config_file", "mymod:config_sync"]
    );
    assert_eq!(
        decoded.entries_for(ConnectionProtocol::Configuration)[1]
            .network_channel
            .chosen_version,
        "2"
    );
    assert_eq!(
        decoded.channel_ids(ConnectionProtocol::Play),
        vec!["mymod:play_sync"]
    );

    // The legacy alias name still resolves to the same type/channel.
    let _: ModdedNetworkSetupPayload = value.clone();
    assert_eq!(ModdedNetworkSetupPayload::CHANNEL, "neoforge:network");

    // from_configuration_and_play pairs (channel, version).
    let built = ModdedNetworkPayload::from_configuration_and_play(
        &[("neoforge:config_file".to_owned(), "1".to_owned())],
        &[],
    );
    assert_eq!(ModdedNetworkPayload::decode(&built.encode()), Ok(built));

    // Exact bytes: outer count, protocol (configuration=4), inner
    // count, map key string, channel id string, chosen version string.
    let mut w = WireWriter::new();
    w.write_varint(1);
    w.write_varint(4);
    w.write_varint(1);
    w.write_string("neoforge:config_file");
    w.write_string("neoforge:config_file");
    w.write_string("1");
    let one = ModdedNetworkPayload {
        by_protocol: vec![(
            ConnectionProtocol::Configuration,
            vec![NetworkChannelEntry::new("neoforge:config_file", "1")],
        )],
    };
    assert_eq!(one.encode(), w.into_bytes());
}

#[test]
fn negotiated_setup_echoes_every_offered_component() {
    let query = ModdedNetworkQueryPayload::from_configuration_and_play(
        vec![
            component(
                "neoforge:frozen_registry_sync_start",
                "1",
                Some(PacketFlow::Clientbound),
                true,
            ),
            component("mymod:mandatory", "3", None, false),
        ],
        vec![component("neoforge:split", "1", None, true)],
    );
    let setup = ModdedNetworkPayload::from_query(&query);
    assert_eq!(
        setup.channel_ids(ConnectionProtocol::Configuration),
        vec!["neoforge:frozen_registry_sync_start", "mymod:mandatory"]
    );
    assert_eq!(
        setup.entries_for(ConnectionProtocol::Configuration)[1]
            .network_channel
            .chosen_version,
        "3"
    );
    assert_eq!(
        setup.channel_ids(ConnectionProtocol::Play),
        vec!["neoforge:split"]
    );
    assert_eq!(ModdedNetworkPayload::negotiate(&query), setup);
    // Round-trips on the real channel.
    let packet = setup.to_custom_payload();
    assert_eq!(packet.channel, "neoforge:network");
    assert_eq!(ModdedNetworkPayload::decode(&packet.data), Ok(setup));
}

#[test]
fn known_registry_data_maps_roundtrip_grouped_by_registry_and_reply() {
    let value = KnownRegistryDataMapsPayload {
        data_maps: vec![
            KnownDataMapKey {
                registry: "minecraft:block".to_owned(),
                id: "mymod:flammable".to_owned(),
                synced_version: "1".to_owned(),
            },
            KnownDataMapKey {
                registry: "minecraft:block".to_owned(),
                id: "mymod:mineable".to_owned(),
                synced_version: "2".to_owned(),
            },
            KnownDataMapKey {
                registry: "minecraft:item".to_owned(),
                id: "mymod:extra_loot".to_owned(),
                synced_version: "1".to_owned(),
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

    // Empty map is a single zero byte.
    assert_eq!(KnownRegistryDataMapsPayload::default().encode(), vec![0x00]);
    assert_eq!(
        KnownRegistryDataMapsPayload::decode(&[0x00]),
        Ok(KnownRegistryDataMapsPayload::default())
    );

    // Exact bytes: registry count, registry, item count, id, synced version.
    let mut w = WireWriter::new();
    w.write_varint(1);
    w.write_string("minecraft:item");
    w.write_varint(1);
    w.write_string("mymod:extra_loot");
    w.write_string("1");
    let one = KnownRegistryDataMapsPayload {
        data_maps: vec![KnownDataMapKey {
            registry: "minecraft:item".to_owned(),
            id: "mymod:extra_loot".to_owned(),
            synced_version: "1".to_owned(),
        }],
    };
    assert_eq!(one.encode(), w.into_bytes());

    // The same body travels on the reply channel unchanged, and the
    // dedicated reply payload mirrors it.
    let reply = value.to_custom_payload_reply();
    assert_eq!(reply.channel, CHANNEL_NEOFORGE_KNOWN_DATA_MAPS_REPLY);
    let frame = CustomPayloadPacket::decode(&reply.encode()).expect("reply frame");
    assert_eq!(
        KnownRegistryDataMapsPayload::decode(&frame.data),
        Ok(value.clone())
    );
    let reply_payload = KnownRegistryDataMapsReplyPayload::mirror(&value);
    assert_eq!(reply_payload.encode(), value.encode());
    assert_eq!(
        KnownRegistryDataMapsReplyPayload::decode(&value.encode()),
        Ok(reply_payload.clone())
    );
    assert_eq!(
        reply_payload.to_custom_payload().channel,
        CHANNEL_NEOFORGE_KNOWN_DATA_MAPS_REPLY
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
    // Empty is a single zero byte.
    assert_eq!(
        FrozenRegistrySyncStartPayload::default().encode(),
        vec![0x00]
    );
    assert_eq!(
        FrozenRegistrySyncStartPayload::decode(&[0x00]),
        Ok(FrozenRegistrySyncStartPayload::default())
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
    assert_eq!(
        packet.channel,
        CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_COMPLETED
    );
    assert!(packet.data.is_empty());
    let frame = CustomPayloadPacket::decode(&packet.encode()).expect("custom frame");
    assert_eq!(frame, packet);
    assert_eq!(
        FrozenRegistrySyncCompletedPayload::decode(&frame.data),
        Ok(value)
    );
}

#[test]
fn negotiated_burst_puts_network_first_and_echoes_offered_sync_channels() {
    let query = ModdedNetworkQueryPayload::from_configuration_and_play(
        vec![
            component(
                "neoforge:frozen_registry_sync_start",
                "1",
                Some(PacketFlow::Clientbound),
                true,
            ),
            component(
                "neoforge:known_registry_data_maps",
                "1",
                Some(PacketFlow::Clientbound),
                true,
            ),
            component(
                "neoforge:config_file",
                "1",
                Some(PacketFlow::Clientbound),
                true,
            ),
        ],
        vec![component("mymod:play_sync", "1", None, true)],
    );
    let burst = neoforge_1_21_1_negotiated_burst(&query);
    let channels: Vec<&str> = burst.iter().map(|p| p.channel.as_str()).collect();
    assert_eq!(
        channels,
        vec![
            CHANNEL_NEOFORGE_NETWORK,
            CHANNEL_COMMON_VERSION,
            CHANNEL_COMMON_REGISTER,
            CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_START,
            CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_COMPLETED,
            CHANNEL_NEOFORGE_KNOWN_DATA_MAPS,
            CHANNEL_NEOFORGE_CONFIG_FILE,
            CHANNEL_NEOFORGE_CONFIG_FILE,
        ],
        "neoforge:network must precede every modded payload"
    );
    for packet in &burst {
        let frame = CustomPayloadPacket::decode(&packet.encode()).expect("custom frame");
        assert_eq!(&frame, packet);
    }
    let setup = ModdedNetworkPayload::decode(&burst[0].data).expect("network body");
    assert!(setup.offers(ConnectionProtocol::Configuration, "neoforge:config_file"));
    assert_eq!(
        CommonVersionPayload::decode(&burst[1].data),
        Ok(CommonVersionPayload::default())
    );
    let register = CommonRegisterPayload::decode(&burst[2].data).expect("c:register body");
    assert_eq!(register.protocol, COMMON_PROTOCOL_CONFIGURATION);
    assert_eq!(
        register.channels,
        setup.channel_ids(ConnectionProtocol::Configuration)
    );
    assert_eq!(
        FrozenRegistrySyncStartPayload::decode(&burst[3].data),
        Ok(FrozenRegistrySyncStartPayload::default())
    );
    assert_eq!(
        FrozenRegistrySyncCompletedPayload::decode(&burst[4].data),
        Ok(FrozenRegistrySyncCompletedPayload)
    );
    assert_eq!(
        KnownRegistryDataMapsPayload::decode(&burst[5].data),
        Ok(KnownRegistryDataMapsPayload::default())
    );
    let neoforge_config =
        ConfigFilePayload::decode(&burst[6].data).expect("decode neoforge-server.toml");
    assert_eq!(neoforge_config.file_name, "neoforge-server.toml");
    assert_eq!(neoforge_config.contents, b"\n");
    let play_mod_config =
        ConfigFilePayload::decode(&burst[7].data).expect("decode mymod-server.toml");
    assert_eq!(play_mod_config.file_name, "mymod-server.toml");
    assert_eq!(play_mod_config.contents, b"\n");

    // Without frozen/known offers, only network + c:version + c:register.
    let bare = ModdedNetworkQueryPayload::from_configuration_and_play(vec![], vec![]);
    let burst = neoforge_1_21_1_negotiated_burst(&bare);
    let channels: Vec<&str> = burst.iter().map(|p| p.channel.as_str()).collect();
    assert_eq!(
        channels,
        vec![
            CHANNEL_NEOFORGE_NETWORK,
            CHANNEL_COMMON_VERSION,
            CHANNEL_COMMON_REGISTER
        ]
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
    assert_eq!(burst.len(), 6);
    let channels: Vec<&str> = burst.iter().map(|p| p.channel.as_str()).collect();
    assert_eq!(
        channels,
        vec![
            CHANNEL_NEOFORGE_NETWORK,
            CHANNEL_COMMON_VERSION,
            CHANNEL_COMMON_REGISTER,
            CHANNEL_NEOFORGE_KNOWN_DATA_MAPS,
            CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_START,
            CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_COMPLETED,
        ]
    );
    for packet in &burst {
        let frame = CustomPayloadPacket::decode(&packet.encode()).expect("custom frame");
        assert_eq!(&frame, packet);
    }
    let setup = ModdedNetworkPayload::decode(&burst[0].data).expect("setup body");
    assert_eq!(
        setup.channel_ids(ConnectionProtocol::Configuration),
        vec!["neoforge:config_file", "mymod:config_sync"]
    );
    assert_eq!(
        setup.entries_for(ConnectionProtocol::Configuration)[1]
            .network_channel
            .chosen_version,
        "2"
    );
    assert_eq!(
        setup.channel_ids(ConnectionProtocol::Play),
        vec!["mymod:play_sync"]
    );
    assert_eq!(
        CommonVersionPayload::decode(&burst[1].data),
        Ok(CommonVersionPayload::default())
    );
    let register = CommonRegisterPayload::decode(&burst[2].data).expect("c:register body");
    assert_eq!(register.protocol, COMMON_PROTOCOL_CONFIGURATION);
    assert_eq!(
        KnownRegistryDataMapsPayload::decode(&burst[3].data),
        Ok(KnownRegistryDataMapsPayload::default())
    );
    assert_eq!(
        FrozenRegistrySyncStartPayload::decode(&burst[4].data),
        Ok(FrozenRegistrySyncStartPayload::default())
    );
    assert_eq!(
        FrozenRegistrySyncCompletedPayload::decode(&burst[5].data),
        Ok(FrozenRegistrySyncCompletedPayload)
    );
    assert!(burst[5].data.is_empty());

    // Empty channel lists still produce the full ordered sequence.
    let empty_burst = neoforge_1_21_1_config_handshake_burst(&[], &[]);
    assert_eq!(empty_burst.len(), 6);
    let setup = ModdedNetworkPayload::decode(&empty_burst[0].data).expect("setup body");
    assert!(
        setup
            .entries_for(ConnectionProtocol::Configuration)
            .is_empty()
    );
    assert!(setup.entries_for(ConnectionProtocol::Play).is_empty());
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
    // c:register channel count (after version + protocol).
    let mut w = WireWriter::new();
    w.write_varint(1);
    w.write_string("configuration");
    w.write_varint(-3);
    assert_eq!(
        CommonRegisterPayload::decode(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );
    // neoforge:register map count.
    let mut w = WireWriter::new();
    w.write_varint(-1);
    assert_eq!(
        ModdedNetworkQueryPayload::decode(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );
    // neoforge:register component count (after a valid protocol ordinal).
    let mut w = WireWriter::new();
    w.write_varint(1);
    w.write_varint(4);
    w.write_varint(-2);
    assert_eq!(
        ModdedNetworkQueryPayload::decode(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );
    // neoforge:network outer count.
    let mut w = WireWriter::new();
    w.write_varint(-1);
    assert_eq!(
        ModdedNetworkPayload::decode(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );
    // neoforge:network inner count.
    let mut w = WireWriter::new();
    w.write_varint(1);
    w.write_varint(4);
    w.write_varint(-4);
    assert_eq!(
        ModdedNetworkPayload::decode(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );
    // known_registry_data_maps registry count.
    let mut w = WireWriter::new();
    w.write_varint(-1);
    assert_eq!(
        KnownRegistryDataMapsPayload::decode(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );
    // known_registry_data_maps item count.
    let mut w = WireWriter::new();
    w.write_varint(1);
    w.write_string("minecraft:item");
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
    for bad in [
        "register",
        "",
        ":path",
        "ns:path:extra",
        "my mod:path",
    ] {
        let value = CommonRegisterPayload {
            version: 1,
            protocol: COMMON_PROTOCOL_CONFIGURATION.to_owned(),
            channels: vec![bad.to_owned()],
        };
        assert_eq!(
            CommonRegisterPayload::decode(&value.encode()),
            Err(ProtoError::InvalidData),
            "channel {bad:?} must be rejected"
        );
    }
    // Component id with no colon.
    let bad_component = component("channel", "1", None, true);
    assert_eq!(
        ModdedNetworkComponent::decode(&bad_component.encode()),
        Err(ProtoError::InvalidData)
    );
    let bad_query = ModdedNetworkQueryPayload::from_configuration_and_play(
        vec![component("channel", "1", None, true)],
        Vec::new(),
    );
    assert_eq!(
        ModdedNetworkQueryPayload::decode(&bad_query.encode()),
        Err(ProtoError::InvalidData)
    );
    // Network map key and channel id with no colon.
    for bad_setup in [
        ModdedNetworkPayload {
            by_protocol: vec![(
                ConnectionProtocol::Configuration,
                vec![NetworkChannelEntry::new("channel", "1")],
            )],
        },
        ModdedNetworkPayload {
            by_protocol: vec![(
                ConnectionProtocol::Configuration,
                vec![NetworkChannelEntry {
                    channel: "mymod:channel".to_owned(),
                    network_channel: NetworkChannel::new("channel", "1"),
                }],
            )],
        },
    ] {
        assert_eq!(
            ModdedNetworkPayload::decode(&bad_setup.encode()),
            Err(ProtoError::InvalidData)
        );
    }
    // Known-data-map registry and id with no colon.
    for bad_key in [
        KnownDataMapKey {
            registry: "item".to_owned(),
            id: "mymod:extra".to_owned(),
            synced_version: "1".to_owned(),
        },
        KnownDataMapKey {
            registry: "minecraft:item".to_owned(),
            id: "extra".to_owned(),
            synced_version: "1".to_owned(),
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
fn truncated_invalid_bool_and_invalid_ordinals_are_rejected() {
    // Map count promises a protocol entry that is not present.
    let mut w = WireWriter::new();
    w.write_varint(1);
    w.write_varint(4);
    w.write_varint(1);
    w.write_string("mymod:channel");
    assert!(ModdedNetworkQueryPayload::decode(&w.into_bytes()).is_err());
    // Boolean byte other than 0/1 (flow-present flag).
    let mut w = WireWriter::new();
    w.write_string("mymod:channel");
    w.write_string("1");
    w.write_u8(2);
    assert_eq!(
        ModdedNetworkComponent::decode(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );
    // Boolean byte other than 0/1 (optional flag after absent flow).
    let mut w = WireWriter::new();
    w.write_string("mymod:channel");
    w.write_string("1");
    w.write_bool(false);
    w.write_u8(7);
    assert_eq!(
        ModdedNetworkComponent::decode(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );
    // Flow ordinal outside 0..=1.
    let mut w = WireWriter::new();
    w.write_varint(1);
    w.write_varint(4);
    w.write_varint(1);
    w.write_string("mymod:channel");
    w.write_string("1");
    w.write_bool(true);
    w.write_varint(2);
    w.write_bool(true);
    assert_eq!(
        ModdedNetworkQueryPayload::decode(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );
    // Protocol ordinal outside 0..=4, in both maps.
    for bad_ordinal in [5, -1, 99] {
        let mut w = WireWriter::new();
        w.write_varint(1);
        w.write_varint(bad_ordinal);
        w.write_varint(0);
        let bytes = w.into_bytes();
        assert_eq!(
            ModdedNetworkQueryPayload::decode(&bytes),
            Err(ProtoError::InvalidData)
        );
        assert_eq!(
            ModdedNetworkPayload::decode(&bytes),
            Err(ProtoError::InvalidData)
        );
    }
    // Duplicate protocol entries in a map are rejected.
    let mut w = WireWriter::new();
    w.write_varint(2);
    w.write_varint(4);
    w.write_varint(0);
    w.write_varint(4);
    w.write_varint(0);
    assert_eq!(
        ModdedNetworkQueryPayload::decode(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );
    // Every payload rejects a lone continuation byte (truncated VarInt).
    assert!(CommonVersionPayload::decode(&[0x80]).is_err());
    assert!(CommonRegisterPayload::decode(&[0x80]).is_err());
    assert!(ModdedNetworkQueryPayload::decode(&[0x80]).is_err());
    assert!(ModdedNetworkPayload::decode(&[0x80]).is_err());
    assert!(KnownRegistryDataMapsPayload::decode(&[0x80]).is_err());
    assert!(ConfigFilePayload::decode(&[0x80]).is_err());
    assert!(FrozenRegistrySyncStartPayload::decode(&[0x80]).is_err());
    assert!(FrozenRegistryPayload::decode(&[0x80]).is_err());
}

#[test]
fn frozen_registry_roundtrips_and_rejects_invalid_input() {
    let value = FrozenRegistryPayload {
        registry_name: "minecraft:item".to_owned(),
        ids: vec![
            (0, "minecraft:air".to_owned()),
            (1, "alpha:widget".to_owned()),
            (42, "beta:gadget".to_owned()),
        ],
        aliases: vec![
            ("alpha:old_widget".to_owned(), "alpha:widget".to_owned()),
            ("beta:old_gadget".to_owned(), "beta:gadget".to_owned()),
        ],
    };
    check(
        &value,
        FrozenRegistryPayload::encode,
        FrozenRegistryPayload::decode,
        FrozenRegistryPayload::to_custom_payload,
        CHANNEL_NEOFORGE_FROZEN_REGISTRY,
    );
    assert_eq!(
        FrozenRegistryPayload::decode(&value.encode()),
        Ok(value.clone())
    );

    // Exact bytes: registry string, id count + (VarInt id, string)
    // pairs, alias count + (from string, to string) pairs.
    let mut w = WireWriter::new();
    w.write_string("minecraft:item");
    w.write_varint(1);
    w.write_varint(7);
    w.write_string("alpha:widget");
    w.write_varint(1);
    w.write_string("alpha:old_widget");
    w.write_string("alpha:widget");
    let one = FrozenRegistryPayload {
        registry_name: "minecraft:item".to_owned(),
        ids: vec![(7, "alpha:widget".to_owned())],
        aliases: vec![(
            "alpha:old_widget".to_owned(),
            "alpha:widget".to_owned(),
        )],
    };
    assert_eq!(one.encode(), w.into_bytes());

    // Negative id.
    let mut w = WireWriter::new();
    w.write_string("minecraft:item");
    w.write_varint(1);
    w.write_varint(-1);
    w.write_string("alpha:widget");
    w.write_varint(0);
    assert_eq!(
        FrozenRegistryPayload::decode(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );

    // Duplicate numeric id.
    let mut w = WireWriter::new();
    w.write_string("minecraft:item");
    w.write_varint(2);
    w.write_varint(5);
    w.write_string("alpha:widget");
    w.write_varint(5);
    w.write_string("alpha:other");
    w.write_varint(0);
    assert_eq!(
        FrozenRegistryPayload::decode(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );

    // Negative ids and aliases counts.
    let mut w = WireWriter::new();
    w.write_string("minecraft:item");
    w.write_varint(-1);
    assert_eq!(
        FrozenRegistryPayload::decode(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );
    let mut w = WireWriter::new();
    w.write_string("minecraft:item");
    w.write_varint(0);
    w.write_varint(-2);
    assert_eq!(
        FrozenRegistryPayload::decode(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );

    // Invalid registry name, id name, and alias endpoints. Encode
    // fails closed, and a hand-built body carrying the same invalid
    // identifier is rejected by decode with InvalidData.
    for bad_registry in ["item", "", ":item", "ns:a:b", "my mod:item"] {
        let bad = FrozenRegistryPayload {
            registry_name: bad_registry.to_owned(),
            ..FrozenRegistryPayload::default()
        };
        assert!(
            FrozenRegistryPayload::decode(&bad.encode()).is_err(),
            "registry {bad_registry:?} must be rejected"
        );
        assert!(bad.try_encode().is_err());
        let mut w = WireWriter::new();
        w.write_string(bad_registry);
        w.write_varint(0);
        w.write_varint(0);
        assert_eq!(
            FrozenRegistryPayload::decode(&w.into_bytes()),
            Err(ProtoError::InvalidData),
            "hand-built registry {bad_registry:?} must be rejected"
        );
    }
    let bad_id = FrozenRegistryPayload {
        registry_name: "minecraft:item".to_owned(),
        ids: vec![(1, "not_namespaced".to_owned())],
        aliases: Vec::new(),
    };
    assert!(FrozenRegistryPayload::decode(&bad_id.encode()).is_err());
    assert!(bad_id.try_encode().is_err());
    let mut w = WireWriter::new();
    w.write_string("minecraft:item");
    w.write_varint(1);
    w.write_varint(1);
    w.write_string("not_namespaced");
    w.write_varint(0);
    assert_eq!(
        FrozenRegistryPayload::decode(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );
    for (from, to) in [
        ("bad", "alpha:widget"),
        ("alpha:old", "bad"),
        ("alpha:old", "ns:a:b"),
    ] {
        let bad_alias = FrozenRegistryPayload {
            registry_name: "minecraft:item".to_owned(),
            ids: Vec::new(),
            aliases: vec![(from.to_owned(), to.to_owned())],
        };
        assert!(FrozenRegistryPayload::decode(&bad_alias.encode()).is_err());
        assert!(bad_alias.try_encode().is_err());
        let mut w = WireWriter::new();
        w.write_string("minecraft:item");
        w.write_varint(0);
        w.write_varint(1);
        w.write_string(from);
        w.write_string(to);
        assert_eq!(
            FrozenRegistryPayload::decode(&w.into_bytes()),
            Err(ProtoError::InvalidData)
        );
    }

    // Duplicate alias keys.
    let mut w = WireWriter::new();
    w.write_string("minecraft:item");
    w.write_varint(0);
    w.write_varint(2);
    w.write_string("alpha:old");
    w.write_string("alpha:new");
    w.write_string("alpha:old");
    w.write_string("alpha:other");
    assert_eq!(
        FrozenRegistryPayload::decode(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );
    let duplicate_alias = FrozenRegistryPayload {
        registry_name: "minecraft:item".to_owned(),
        ids: Vec::new(),
        aliases: vec![
            ("alpha:old".to_owned(), "alpha:new".to_owned()),
            ("alpha:old".to_owned(), "alpha:other".to_owned()),
        ],
    };
    assert!(duplicate_alias.try_encode().is_err());

    // Negative id on encode fails closed to an empty (undecodable) body.
    let negative_id = FrozenRegistryPayload {
        registry_name: "minecraft:item".to_owned(),
        ids: vec![(-3, "alpha:widget".to_owned())],
        aliases: Vec::new(),
    };
    assert!(negative_id.try_encode().is_err());
    assert!(FrozenRegistryPayload::decode(&negative_id.encode()).is_err());
    // Duplicate numeric id on encode also fails closed.
    let duplicate_id = FrozenRegistryPayload {
        registry_name: "minecraft:item".to_owned(),
        ids: vec![
            (1, "alpha:widget".to_owned()),
            (1, "alpha:other".to_owned()),
        ],
        aliases: Vec::new(),
    };
    assert!(duplicate_id.try_encode().is_err());
    assert!(FrozenRegistryPayload::decode(&duplicate_id.encode()).is_err());

    // Truncation and trailing bytes.
    for prefix_len in [1, 2, 4, 8] {
        if prefix_len < value.encode().len() {
            assert!(
                FrozenRegistryPayload::decode(&value.encode()[..prefix_len]).is_err(),
                "truncated to {prefix_len} bytes must be rejected"
            );
        }
    }
    let mut trailing = value.encode();
    trailing.push(0x00);
    assert_eq!(
        FrozenRegistryPayload::decode(&trailing),
        Err(ProtoError::TrailingBytes)
    );
}

#[test]
fn negotiated_burst_derives_server_configs_structurally_from_offered_channels() {
    let query = ModdedNetworkQueryPayload::from_configuration_and_play(
        vec![
            component(
                "neoforge:config_file",
                "1",
                Some(PacketFlow::Clientbound),
                true,
            ),
            component("alpha:sync", "1", None, true),
            component("c:core", "1", None, true),
            component("neoforge:extra", "1", None, true),
            component("minecraft:brand", "1", None, true),
        ],
        vec![
            component(
                "gamma:play_sync",
                "1",
                Some(PacketFlow::Serverbound),
                true,
            ),
            component("alpha:other", "2", None, true),
        ],
    );
    let burst = neoforge_1_21_1_negotiated_burst(&query);
    let configs: Vec<ConfigFilePayload> = burst
        .iter()
        .filter(|packet| packet.channel == CHANNEL_NEOFORGE_CONFIG_FILE)
        .map(|packet| ConfigFilePayload::decode(&packet.data).expect("decode config file"))
        .collect();
    let names: Vec<&str> = configs
        .iter()
        .map(|config| config.file_name.as_str())
        .collect();
    assert_eq!(
        names,
        vec![
            "neoforge-server.toml",
            "alpha-server.toml",
            "gamma-server.toml"
        ]
    );
    assert!(configs.iter().all(|config| config.contents == b"\n"));

    // Explicit disk configs override generated defaults and add
    // additional `*-server.toml` files; frozen registries populate the
    // sync-start access list and are followed by each payload then the
    // completed marker.
    let extra_configs = vec![
        ConfigFilePayload {
            file_name: "alpha-server.toml".to_owned(),
            contents: b"enabled = true\n".to_vec(),
        },
        ConfigFilePayload {
            file_name: "delta-server.toml".to_owned(),
            contents: b"x = 1\n".to_vec(),
        },
    ];
    let frozen = vec![FrozenRegistryPayload {
        registry_name: "alpha:widget".to_owned(),
        ids: vec![
            (0, "alpha:widget".to_owned()),
            (1, "alpha:gadget".to_owned()),
        ],
        aliases: vec![(
            "alpha:old_widget".to_owned(),
            "alpha:widget".to_owned(),
        )],
    }];
    let query_with_frozen = ModdedNetworkQueryPayload::from_configuration_and_play(
        vec![
            component(
                "neoforge:config_file",
                "1",
                Some(PacketFlow::Clientbound),
                true,
            ),
            component(
                CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_START,
                "1",
                Some(PacketFlow::Clientbound),
                true,
            ),
            component(
                CHANNEL_NEOFORGE_FROZEN_REGISTRY,
                "1",
                Some(PacketFlow::Clientbound),
                true,
            ),
        ],
        vec![],
    );
    let burst = neoforge_1_21_1_negotiated_burst_with_configs(
        &query_with_frozen,
        &extra_configs,
        &frozen,
    );
    let channels: Vec<&str> = burst.iter().map(|p| p.channel.as_str()).collect();
    assert_eq!(
        channels,
        vec![
            CHANNEL_NEOFORGE_NETWORK,
            CHANNEL_COMMON_VERSION,
            CHANNEL_COMMON_REGISTER,
            CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_START,
            CHANNEL_NEOFORGE_FROZEN_REGISTRY,
            CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_COMPLETED,
            CHANNEL_NEOFORGE_CONFIG_FILE,
            CHANNEL_NEOFORGE_CONFIG_FILE,
            CHANNEL_NEOFORGE_CONFIG_FILE,
        ]
    );
    assert_eq!(
        FrozenRegistrySyncStartPayload::decode(&burst[3].data),
        Ok(FrozenRegistrySyncStartPayload {
            to_access: vec!["alpha:widget".to_owned()],
        })
    );
    assert_eq!(
        FrozenRegistryPayload::decode(&burst[4].data),
        Ok(frozen[0].clone())
    );
    assert_eq!(
        FrozenRegistrySyncCompletedPayload::decode(&burst[5].data),
        Ok(FrozenRegistrySyncCompletedPayload)
    );
    let emitted: Vec<ConfigFilePayload> = burst[6..]
        .iter()
        .map(|packet| ConfigFilePayload::decode(&packet.data).expect("decode config"))
        .collect();
    assert_eq!(
        emitted,
        vec![
            ConfigFilePayload {
                file_name: "neoforge-server.toml".to_owned(),
                contents: b"\n".to_vec(),
            },
            ConfigFilePayload {
                file_name: "alpha-server.toml".to_owned(),
                contents: b"enabled = true\n".to_vec(),
            },
            ConfigFilePayload {
                file_name: "delta-server.toml".to_owned(),
                contents: b"x = 1\n".to_vec(),
            },
        ]
    );

    // Frozen registries are not sent unless the client offered the
    // frozen-registry channel; the access list stays empty.
    let query_no_frozen_channel = ModdedNetworkQueryPayload::from_configuration_and_play(
        vec![component(
            CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_START,
            "1",
            Some(PacketFlow::Clientbound),
            true,
        )],
        vec![],
    );
    let burst = neoforge_1_21_1_negotiated_burst_with_configs(
        &query_no_frozen_channel,
        &[],
        &frozen,
    );
    assert!(
        burst
            .iter()
            .all(|packet| packet.channel != CHANNEL_NEOFORGE_FROZEN_REGISTRY)
    );
    assert_eq!(
        FrozenRegistrySyncStartPayload::decode(&burst[3].data),
        Ok(FrozenRegistrySyncStartPayload::default())
    );
    assert_eq!(
        FrozenRegistrySyncCompletedPayload::decode(&burst[4].data),
        Ok(FrozenRegistrySyncCompletedPayload)
    );
}

#[test]
fn decode_with_diagnostic_reports_exact_field_offset_and_offending_value() {
    // Bad protocol ordinal.
    let mut w = WireWriter::new();
    w.write_varint(1);
    w.write_varint(9);
    w.write_varint(0);
    let bytes = w.into_bytes();
    assert_eq!(
        ModdedNetworkQueryPayload::decode(&bytes),
        Err(ProtoError::InvalidData)
    );
    let diag = ModdedNetworkQueryPayload::decode_with_diagnostic(&bytes)
        .expect_err("bad protocol ordinal must be rejected");
    assert!(diag.contains("field protocol"), "protocol field: {diag}");
    assert!(diag.contains("byte offset 1"), "protocol offset: {diag}");
    assert!(diag.contains("ordinal 9"), "offending ordinal: {diag}");

    // Bad identifier (missing namespace separator).
    let mut w = WireWriter::new();
    w.write_varint(1);
    w.write_varint(4); // configuration
    w.write_varint(1);
    w.write_string("missingcolon");
    w.write_string("1");
    w.write_bool(false);
    w.write_bool(true);
    let bytes = w.into_bytes();
    assert_eq!(
        ModdedNetworkQueryPayload::decode(&bytes),
        Err(ProtoError::InvalidData)
    );
    let diag = ModdedNetworkQueryPayload::decode_with_diagnostic(&bytes)
        .expect_err("bad identifier must be rejected");
    assert!(diag.contains("field id"), "id field: {diag}");
    assert!(diag.contains("byte offset 3"), "id offset: {diag}");
    assert!(diag.contains("missingcolon"), "offending id snippet: {diag}");

    // Bad flow ordinal.
    let mut w = WireWriter::new();
    w.write_varint(1);
    w.write_varint(4);
    w.write_varint(1);
    w.write_string("mymod:channel");
    w.write_string("1");
    w.write_bool(true);
    w.write_varint(7);
    w.write_bool(true);
    let bytes = w.into_bytes();
    assert_eq!(
        ModdedNetworkQueryPayload::decode(&bytes),
        Err(ProtoError::InvalidData)
    );
    let diag = ModdedNetworkQueryPayload::decode_with_diagnostic(&bytes)
        .expect_err("bad flow ordinal must be rejected");
    assert!(diag.contains("field flow_ordinal"), "flow field: {diag}");
    assert!(diag.contains("ordinal 7"), "offending flow: {diag}");
    assert!(diag.contains("byte offset"), "flow offset: {diag}");

    // Bad boolean flags name flow_present / optional, and trailing bytes.
    let mut w = WireWriter::new();
    w.write_varint(1);
    w.write_varint(4);
    w.write_varint(1);
    w.write_string("mymod:channel");
    w.write_string("1");
    w.write_u8(2);
    let diag = ModdedNetworkQueryPayload::decode_with_diagnostic(&w.into_bytes())
        .expect_err("bad flow_present must be rejected");
    assert!(diag.contains("field flow_present"), "bool field: {diag}");
    assert!(diag.contains("2"), "offending bool byte: {diag}");

    let mut w = WireWriter::new();
    w.write_varint(1);
    w.write_varint(4);
    w.write_varint(1);
    w.write_string("mymod:channel");
    w.write_string("1");
    w.write_bool(false);
    w.write_u8(9);
    let diag = ModdedNetworkQueryPayload::decode_with_diagnostic(&w.into_bytes())
        .expect_err("bad optional must be rejected");
    assert!(diag.contains("field optional"), "optional field: {diag}");
    assert!(diag.contains("9"), "offending optional byte: {diag}");

    let mut trailing = ModdedNetworkQueryPayload::empty().encode();
    trailing.push(0xAB);
    assert_eq!(
        ModdedNetworkQueryPayload::decode(&trailing),
        Err(ProtoError::TrailingBytes)
    );
    let diag = ModdedNetworkQueryPayload::decode_with_diagnostic(&trailing)
        .expect_err("trailing bytes must be rejected");
    assert!(diag.contains("field trailing"), "trailing field: {diag}");
    assert!(diag.contains("ab"), "trailing byte hex: {diag}");

    // Negative counts report map_count / component_count with offsets.
    let mut w = WireWriter::new();
    w.write_varint(-1);
    let diag = ModdedNetworkQueryPayload::decode_with_diagnostic(&w.into_bytes())
        .expect_err("negative map count must be rejected");
    assert!(diag.contains("field map_count"), "map count: {diag}");
    assert!(diag.contains("byte offset 0"), "map count offset: {diag}");
    assert!(diag.contains("-1"), "map count value: {diag}");

    let mut w = WireWriter::new();
    w.write_varint(1);
    w.write_varint(4);
    w.write_varint(-2);
    let diag = ModdedNetworkQueryPayload::decode_with_diagnostic(&w.into_bytes())
        .expect_err("negative component count must be rejected");
    assert!(diag.contains("field component_count"), "count field: {diag}");
    assert!(diag.contains("byte offset 2"), "count offset: {diag}");
    assert!(diag.contains("-2"), "count value: {diag}");
}

#[test]
fn large_two_hundred_component_query_roundtrips_over_5kb() {
    let components: Vec<ModdedNetworkComponent> = (0..200)
        .map(|i| {
            component(
                &format!("largemod{}:network/channel_{}", i % 13, i),
                &format!("1.0.{}", i),
                if i % 3 == 0 {
                    Some(PacketFlow::Serverbound)
                } else if i % 3 == 1 {
                    Some(PacketFlow::Clientbound)
                } else {
                    None
                },
                i % 2 == 0,
            )
        })
        .collect();
    let query = ModdedNetworkQueryPayload::from_configuration_and_play(
        components,
        vec![component(
            "mymod:play_sync",
            "1",
            Some(PacketFlow::Serverbound),
            true,
        )],
    );
    let encoded = query.encode();
    assert!(
        encoded.len() > 5_000,
        "expected >5KB payload, got {} bytes",
        encoded.len()
    );
    assert_eq!(query.configuration_components().len(), 200);
    assert_eq!(
        ModdedNetworkQueryPayload::decode(&encoded).expect("decode 200-component query"),
        query
    );
    assert_eq!(
        ModdedNetworkQueryPayload::decode_with_diagnostic(&encoded)
            .expect("diagnostic decode 200-component query"),
        query
    );
    let packet = query.to_custom_payload();
    let frame = CustomPayloadPacket::decode(&packet.encode()).expect("custom frame");
    assert_eq!(frame.channel, CHANNEL_NEOFORGE_REGISTER);
    assert_eq!(
        ModdedNetworkQueryPayload::decode(&frame.data).expect("decode wrapped query"),
        query
    );
}

#[test]
fn empty_path_resource_location_roundtrips_in_query_and_setup() {
    let query = ModdedNetworkQueryPayload::from_configuration_and_play(
        vec![component(
            "neoforge:config_file",
            "1",
            Some(PacketFlow::Clientbound),
            false,
        )],
        vec![
            component("modns:", "1", None, false),
            component("modns:sync", "1", Some(PacketFlow::Serverbound), true),
        ],
    );
    let encoded = query.encode();
    let decoded = ModdedNetworkQueryPayload::decode(&encoded).expect("empty path query decode");
    assert_eq!(decoded, query);
    assert_eq!(
        ModdedNetworkQueryPayload::decode_with_diagnostic(&encoded)
            .expect("empty path query diagnostic decode"),
        query
    );

    let setup = ModdedNetworkPayload::from_query(&decoded);
    let setup_bytes = setup.encode();
    let setup_decoded = ModdedNetworkPayload::decode(&setup_bytes).expect("empty path setup decode");
    assert_eq!(setup_decoded, setup);
    assert_eq!(
        setup_decoded.channel_ids(ConnectionProtocol::Play),
        vec!["modns:".to_owned(), "modns:sync".to_owned()]
    );
}
