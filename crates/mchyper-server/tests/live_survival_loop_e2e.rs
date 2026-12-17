//! Live Survival gameplay loop E2E proof over loopback TCP:
//! - Block break (`PlayerActionC2S`) spawns a real dropped item entity
//!   (`SpawnEntityS2C`) at the broken block's center.
//! - Live 20-TPS ticking runs gravity + magnet pickup -> broadcasts
//!   `RemoveEntitiesS2C` and syncs the picked-up cobblestone into the
//!   player's hotbar via `ContainerSetSlotS2C`.
//! - `/inv` reports the real picked-up item count; `/craft planks`
//!   fails cleanly when oak logs are missing (negative control, zero
//!   inventory mutation); `/time` advances live with the tick clock.
//! - Two-player combat (`InteractEntityC2S` Attack) reduces the victim's
//!   health (`20.0 -> 16.0`) and sends `SetHealthS2C` to the victim.

use std::io::Write as _;
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use mchyper_proto::codec::{
    BlockPos as WireBlockPos, DEFAULT_MAX_PACKET_BYTES, RawFrame, encode_compressed_frame,
    encode_frame, read_compressed_frame_from, read_frame_from,
};
use mchyper_proto::gameplay_1_21_1::{
    RemoveEntitiesS2C, SetHealthS2C, SetPlayerPositionC2S, SpawnEntityS2C,
};
use mchyper_proto::interaction_1_21_1::{InteractAction, InteractEntityC2S};
use mchyper_proto::modded_sync::ContainerSetSlotS2C;
use mchyper_proto::packets::{
    AcknowledgeFinishConfiguration, BlockUpdate, FinishConfiguration, Handshake, LoginAcknowledged,
    LoginStart, LoginSuccess, Packet, SetCompression, SynchronizePlayerPosition,
};
use mchyper_proto::vanilla_1_21_1::{
    AcknowledgeBlockChangeS2C, ChatCommandC2S, ChunkBatchReceivedC2S, ConfirmTeleportationC2S,
    PROTOCOL_1_21_1, PlayKeepAliveC2S, PlayKeepAliveS2C, PlayerActionC2S, SelectKnownPacksC2S,
    SelectKnownPacksS2C, SystemChatMessageS2C, VanillaPlayLoginS2C,
};
use mchyper_server::vanilla_session::{VanillaSessionConfig, VanillaSessionServer};

struct SurvivalClient {
    stream: TcpStream,
    threshold: Option<i32>,
}

impl SurvivalClient {
    fn connect(addr: SocketAddr) -> Self {
        let stream = TcpStream::connect(addr).expect("connect survival client");
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .expect("read timeout");
        stream
            .set_write_timeout(Some(Duration::from_secs(10)))
            .expect("write timeout");
        stream.set_nodelay(true).expect("nodelay");
        Self {
            stream,
            threshold: None,
        }
    }

    fn send<P: Packet>(&mut self, packet: &P) {
        let frame = match self.threshold {
            Some(thr) => {
                encode_compressed_frame(P::ID, &packet.encode(), thr).expect("encode compressed")
            }
            None => encode_frame(P::ID, &packet.encode()),
        };
        self.stream.write_all(&frame).expect("write packet");
        self.stream.flush().expect("flush packet");
    }

    fn read_raw(&mut self) -> RawFrame {
        match self.threshold {
            Some(thr) => {
                read_compressed_frame_from(&mut self.stream, thr, DEFAULT_MAX_PACKET_BYTES)
                    .expect("read compressed frame")
            }
            None => {
                read_frame_from(&mut self.stream, DEFAULT_MAX_PACKET_BYTES).expect("read frame")
            }
        }
    }

    fn read_until<P: Packet>(&mut self, label: &str) -> P {
        let deadline = Instant::now() + Duration::from_secs(8);
        while Instant::now() < deadline {
            let frame = self.read_raw();
            if frame.packet_id == PlayKeepAliveS2C::ID
                && let Ok(ka) = PlayKeepAliveS2C::decode(&frame.payload)
            {
                self.send(&PlayKeepAliveC2S {
                    keep_alive_id: ka.keep_alive_id,
                });
                if P::ID == PlayKeepAliveS2C::ID {
                    return P::decode(&frame.payload).expect("decode keepalive");
                }
                continue;
            }
            if frame.packet_id == P::ID {
                return P::decode(&frame.payload).expect(label);
            }
        }
        panic!("timed out waiting for {label}");
    }

    fn join_play(&mut self, username: &str) -> (i32, SynchronizePlayerPosition) {
        self.send(&Handshake {
            protocol_version: PROTOCOL_1_21_1,
            server_addr: "127.0.0.1".to_owned(),
            server_port: 25565,
            next_state: 2,
        });
        self.send(&LoginStart {
            name: username.to_owned(),
            uuid: [0u8; 16],
        });

        // SetCompression + LoginSuccess
        let frame = self.read_raw();
        if frame.packet_id == SetCompression::ID {
            let comp = SetCompression::decode(&frame.payload).expect("decode compression");
            if comp.threshold >= 0 {
                self.threshold = Some(comp.threshold);
            }
            let next = self.read_raw();
            assert_eq!(next.packet_id, LoginSuccess::ID, "expected LoginSuccess");
        } else {
            assert_eq!(frame.packet_id, LoginSuccess::ID, "expected LoginSuccess");
        }
        self.send(&LoginAcknowledged);

        let known: SelectKnownPacksS2C = self.read_until("SelectKnownPacksS2C");
        self.send(&SelectKnownPacksC2S { packs: known.packs });
        let _: FinishConfiguration = self.read_until("FinishConfiguration");
        self.send(&AcknowledgeFinishConfiguration);

        let login: VanillaPlayLoginS2C = self.read_until("VanillaPlayLoginS2C");
        let sync: SynchronizePlayerPosition = self.read_until("SynchronizePlayerPosition");
        self.send(&ConfirmTeleportationC2S {
            teleport_id: sync.teleport_id,
        });
        self.send(&ChunkBatchReceivedC2S {
            chunks_per_tick: 16.0,
        });
        (login.entity_id, sync)
    }

    fn disconnect(self) {
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

#[test]
fn live_survival_block_drop_pickup_hotbar_commands_and_pvp_damage() {
    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig {
        bind_addr: "127.0.0.1:0".to_owned(),
        desktop_join: false,
        multiplayer_visibility: true,
        live_tick_interval_ms: Some(15),
        survival_broadcasts: true,
        ..VanillaSessionConfig::default()
    })
    .expect("start survival session server");
    let addr = server.addr();

    let mut alice = SurvivalClient::connect(addr);
    let (alice_id, alice_sync) = alice.join_play("Alice");
    let mut bob = SurvivalClient::connect(addr);
    let (bob_id, _) = bob.join_play("Bob");
    assert_ne!(alice_id, bob_id);

    // Move Alice directly onto a known block coordinate so the broken
    // stone block's item drop spawns right within her magnet pickup radius.
    let target = WireBlockPos::new(2, 64, 2);
    alice.send(&SetPlayerPositionC2S {
        x: f64::from(target.x) + 0.5,
        y: f64::from(target.y) + 0.5,
        z: f64::from(target.z) + 0.5,
        on_ground: true,
    });

    // 1) Alice breaks the block -> BlockUpdate + Ack + SpawnEntityS2C (item drop).
    alice.send(&PlayerActionC2S {
        status: 2, // Finish digging
        location: target,
        face: 1,
        sequence: 7,
    });

    let mut saw_block_air = false;
    let mut saw_ack = false;
    let mut drop_entity_id: Option<i32> = None;
    let mut picked_up_drop = false;
    let mut synced_hotbar_slot: Option<ContainerSetSlotS2C> = None;

    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline
        && !(saw_block_air && saw_ack && drop_entity_id.is_some() && picked_up_drop && synced_hotbar_slot.is_some())
    {
        let frame = alice.read_raw();
        match frame.packet_id {
            x if x == PlayKeepAliveS2C::ID => {
                if let Ok(ka) = PlayKeepAliveS2C::decode(&frame.payload) {
                    alice.send(&PlayKeepAliveC2S {
                        keep_alive_id: ka.keep_alive_id,
                    });
                }
            }
            x if x == BlockUpdate::ID => {
                let upd = BlockUpdate::decode(&frame.payload).expect("decode BlockUpdate");
                if upd.pos == target && upd.block_state_id == 0 {
                    saw_block_air = true;
                }
            }
            x if x == AcknowledgeBlockChangeS2C::ID => {
                let ack = AcknowledgeBlockChangeS2C::decode(&frame.payload).expect("decode Ack");
                if ack.sequence == 7 {
                    saw_ack = true;
                }
            }
            x if x == SpawnEntityS2C::ID => {
                let spawn = SpawnEntityS2C::decode(&frame.payload).expect("decode SpawnEntity");
                // Item entity type id in 1.21.1 is 55 (or any non-player entity id).
                if spawn.entity_id != bob_id && spawn.entity_id != alice_id {
                    drop_entity_id = Some(spawn.entity_id);
                }
            }
            x if x == RemoveEntitiesS2C::ID => {
                let rem = RemoveEntitiesS2C::decode(&frame.payload).expect("decode RemoveEntities");
                if let Some(did) = drop_entity_id
                    && rem.entity_ids.contains(&did)
                {
                    picked_up_drop = true;
                }
            }
            x if x == ContainerSetSlotS2C::ID => {
                let slot = ContainerSetSlotS2C::decode(&frame.payload).expect("decode ContainerSetSlot");
                if slot.window_id == 0 && slot.item_count >= 1 && slot.item_id.is_some() {
                    synced_hotbar_slot = Some(slot);
                }
            }
            _ => {}
        }
    }

    assert!(saw_block_air, "expected BlockUpdate(air) for broken block");
    assert!(saw_ack, "expected AcknowledgeBlockChangeS2C(seq=7)");
    assert!(drop_entity_id.is_some(), "expected SpawnEntityS2C for item drop");
    assert!(picked_up_drop, "expected RemoveEntitiesS2C after magnet pickup");
    let slot = synced_hotbar_slot.expect("expected ContainerSetSlotS2C syncing picked-up item");
    assert!(
        (36..=44).contains(&slot.slot),
        "expected hotbar wire slot 36..=44, got {}",
        slot.slot
    );
    assert_eq!(slot.item_count, 1);

    // 2) /inv confirms the picked-up item is in Alice's Survival inventory.
    alice.send(&ChatCommandC2S {
        command: "inv".to_owned(),
    });
    let inv_msg: SystemChatMessageS2C = alice.read_until("/inv reply");
    let inv_text = String::from_utf8_lossy(&inv_msg.content_nbt);
    assert!(
        inv_text.contains("items=1"),
        "expected items=1 in /inv reply, got: {inv_text}"
    );

    // 3) Negative control: /craft planks without oak_log fails cleanly and leaves inventory unchanged.
    alice.send(&ChatCommandC2S {
        command: "craft planks".to_owned(),
    });
    let craft_msg: SystemChatMessageS2C = alice.read_until("/craft negative control reply");
    let craft_text = String::from_utf8_lossy(&craft_msg.content_nbt);
    assert!(
        craft_text.contains("missing ingredients") && craft_text.contains("items=1"),
        "expected failed craft with unchanged items=1, got: {craft_text}"
    );

    // 4) /time reports a live advancing world clock.
    alice.send(&ChatCommandC2S {
        command: "time".to_owned(),
    });
    let time_msg: SystemChatMessageS2C = alice.read_until("/time reply");
    let time_text = String::from_utf8_lossy(&time_msg.content_nbt);
    assert!(
        time_text.contains("/time: world_age=") && !time_text.contains("world_age=0 "),
        "expected advancing world_age > 0 in /time reply, got: {time_text}"
    );

    // 5) Two-player combat: Alice attacks Bob -> Bob receives SetHealthS2C(16.0).
    let _ = alice_sync;
    alice.send(&InteractEntityC2S {
        entity_id: bob_id,
        action: InteractAction::Attack,
        sneaking: false,
    });
    let bob_health = {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut damaged: Option<f32> = None;
        while Instant::now() < deadline {
            let frame = bob.read_raw();
            if frame.packet_id == SetHealthS2C::ID {
                let pkt = SetHealthS2C::decode(&frame.payload).expect("decode victim SetHealthS2C");
                if pkt.health < 20.0 {
                    damaged = Some(pkt.health);
                    break;
                }
            }
        }
        damaged.expect("expected victim Bob to receive SetHealthS2C with health < 20.0")
    };
    assert!(
        (bob_health - 16.0).abs() < 0.01,
        "expected Bob health 16.0 after 4.0 attack damage, got {bob_health}"
    );

    alice.disconnect();
    bob.disconnect();
    server.shutdown();
}
