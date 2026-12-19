//! Fabric API 0.116.18+1.21.1 (SHA-256 1cb46442dda6d3be9979a2619610eb1c1f6641cd7ed7cb3eec058589ce9eed46).
//! Captured with FriendlyByteBuf.writeResourceLocation followed by the Java
//! BrandPayload, RegistrationPayload, DirectRegistryPacketHandler.Payload
//! and SyncCompletePayload codecs. Configuration ping/pong use their own codecs.
use super::*;

const BRAND: &[u8] = b"\x0fminecraft:brand\x06fabric";
const VANILLA: &[u8] = b"\x0fminecraft:brand\x07vanilla";
const REGISTER: &[u8] = b"\x12minecraft:registerfabric:registry/sync/complete";
const PING: &[u8] = b"\x00\xfa\xb7\x1c";
const OFFER: &[u8] = b"\x12minecraft:registerfabric:registry/sync/direct";
const END: &[u8] = b"\x1bfabric:registry/sync/direct";
const COMPLETE: &[u8] = b"\x1dfabric:registry/sync/complete";

#[test]
fn direct_registry_configuration() {
    // Only use the server's shared counters. Drive the frame handler
    // synchronously to observe deferral without timing out a socket.
    let server = VanillaSessionServer::bind_with_chunks(
        "127.0.0.1:0",
        VanillaSessionConfig::default(),
        temp_world_dir(),
        false,
        vec![],
        vec![],
        2,
    )
    .unwrap();
    let settings = SessionSettings {
        captured_mod_registries: BTreeMap::from([(
            "minecraft:item".into(),
            vec!["probe:switch".into(), "probe:other".into()],
        )]),
        ..Default::default()
    };
    let selected = SelectKnownPacksC2S {
        packs: known_packs(),
    }
    .encode();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    #[derive(PartialEq)]
    enum Case {
        NoOffer,
        Malformed,
        PacksFirst,
        CompleteFirst,
        VanillaBrand,
    }
    for case in [
        Case::NoOffer,
        Case::Malformed,
        Case::PacksFirst,
        Case::CompleteFirst,
        Case::VanillaBrand,
    ] {
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let (mut socket, _) = listener.accept().unwrap();
        let mut conn = ConnState::new(PeerWriter::new(socket.try_clone().unwrap()));
        conn.phase = Phase::AwaitKnownPacks;
        conn.writer.threshold = Some(COMPRESSION_THRESHOLD);
        let mut reader = client.try_clone().unwrap();
        let mut send = |conn: &mut ConnState, id, bytes: &[u8]| {
            client
                .write_all(&encode_compressed_frame(id, bytes, COMPRESSION_THRESHOLD).unwrap())
                .unwrap();
            let frame = read_compressed_frame_from(
                &mut socket,
                COMPRESSION_THRESHOLD,
                DEFAULT_MAX_PACKET_BYTES,
            )
            .unwrap();
            handle_frame(&server.state, &[], &settings, &frame, conn)
        };
        let mut read = |id| {
            let frame = read_compressed_frame_from(
                &mut reader,
                COMPRESSION_THRESHOLD,
                DEFAULT_MAX_PACKET_BYTES,
            )
            .unwrap();
            assert_eq!(frame.packet_id, id);
            frame.payload
        };
        let before = server.modded_registry_syncs_sent();
        let brand = match case {
            Case::NoOffer | Case::VanillaBrand => VANILLA,
            _ => BRAND,
        };
        assert!(send(&mut conn, 2, brand));
        assert_eq!(conn.registry_sync, RegistrySync::AwaitFabricRegistration);
        assert_eq!(read(1), REGISTER);
        assert_eq!(read(5), PING);
        if case != Case::CompleteFirst {
            assert!(send(&mut conn, SelectKnownPacksC2S::ID, &selected));
            assert!(conn.select_known_packs_received);
            assert_eq!(conn.phase, Phase::AwaitKnownPacks);
        }
        if case != Case::NoOffer {
            // Neither an unsolicited completion nor the pong may skip the task.
            assert!(send(&mut conn, 2, COMPLETE));
            assert_eq!(conn.registry_sync, RegistrySync::AwaitFabricRegistration);
            assert!(send(&mut conn, 2, OFFER));
            let data = read(1);
            // Stock BuiltInRegistries.ITEM, then probe:other and probe:switch at
            // 1333 and 1334 in Object2IntLinkedOpenHashMap insertion order.
            assert_eq!(data.len(), 32796);
            assert_eq!(
                mchyper_mmt::sha256_hex(&data),
                "2f0b0f74935fbac892b19665bfaa4f0e33e417e58a04206e230d41d81ef33110"
            );
            assert_eq!(read(1), END);
            assert!(send(&mut conn, 5, PING));
            assert!(send(&mut conn, 2, OFFER));
            assert_eq!(server.modded_registry_syncs_sent(), before + 1);
            assert_eq!(conn.phase, Phase::AwaitKnownPacks);
            if case == Case::Malformed {
                assert!(!send(&mut conn, 2, &[COMPLETE, &[1]].concat()));
                assert_eq!(conn.registry_sync, RegistrySync::AwaitFabricComplete);
                assert_eq!(conn.phase, Phase::AwaitKnownPacks);
                continue;
            }
            assert!(send(&mut conn, 2, COMPLETE));
            if case == Case::CompleteFirst {
                assert_eq!(conn.phase, Phase::AwaitKnownPacks);
                assert!(send(&mut conn, SelectKnownPacksC2S::ID, &selected));
            }
            assert_eq!(conn.item_protocol_table.lookup("probe:switch"), Some(1334));
        } else {
            assert!(send(&mut conn, 5, PING));
            assert_eq!(server.modded_registry_syncs_sent(), before);
            assert_eq!(conn.item_protocol_table.lookup("probe:switch"), None);
        }
        assert_eq!(conn.phase, Phase::AwaitFinishAck);
        for registry in minimal_vanilla_1_21_1_registries() {
            assert_eq!(read(RegistryDataS2C::ID), registry.encode());
        }
        assert_eq!(
            read(UpdateTagsS2C::ID),
            build_real_1_21_1_tags(None).encode()
        );
        assert!(read(mchyper_proto::packets::FinishConfiguration::ID).is_empty());
    }
}

#[test]
fn registry_packets_java_vectors() {
    // Both sync.tsv generations produced by tools/parity/RegistryPackets.java.
    for (base, delta) in [(7000, [0xd8, 0x36]), (9200, [0xf0, 0x47])] {
        let table = FrozenRegistryPayload {
            registry_name: "minecraft:item".into(),
            ids: vec![
                (0, "minecraft:air".into()),
                (base, "probe:switch".into()),
                (base + 1, "probe:other".into()),
            ],
            aliases: vec![],
        };
        let mut expected = b"\x01\0\x01\x04item\x02\0\x01\0\x01\x03air\x05probe\x01".to_vec();
        expected.extend(delta);
        expected.extend(b"\x02\x06switch\x05other");
        expected.resize(256, 0);
        assert_eq!(fabric_sync::encode(&[table]).unwrap(), expected);
    }
}
