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
    RemoveEntitiesS2C, SetHealthS2C, SetHeldItemC2S, SetPlayerPositionC2S, SpawnEntityS2C,
};
use mchyper_proto::interaction_1_21_1::{InteractAction, InteractEntityC2S};
use mchyper_proto::modded_sync::{
    ClickContainerC2S, CloseContainerC2S, ContainerSetSlotS2C, OpenScreenS2C,
};
use mchyper_proto::packets::{
    AcknowledgeFinishConfiguration, BlockUpdate, FinishConfiguration, Handshake, LoginAcknowledged,
    LoginStart, LoginSuccess, Packet, SetCompression, SynchronizePlayerPosition,
};
use mchyper_proto::vanilla_1_21_1::{
    AcknowledgeBlockChangeS2C, ChatCommandC2S, ChunkBatchReceivedC2S, ConfirmTeleportationC2S,
    PROTOCOL_1_21_1, PlayKeepAliveC2S, PlayKeepAliveS2C, PlayerActionC2S, SelectKnownPacksC2S,
    SelectKnownPacksS2C, SystemChatMessageS2C, UseItemOnC2S, VanillaPlayLoginS2C,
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

    fn send_chat_command(&mut self, command: &str) {
        self.send(&ChatCommandC2S {
            command: command.to_owned(),
        });
    }

    /// Reads until the next `SystemChatMessageS2C`, collecting any
    /// `SetHealthS2C` / `ContainerSetSlotS2C` packets that arrived first.
    fn read_chat_with_effects(
        &mut self,
        label: &str,
    ) -> (String, Vec<SetHealthS2C>, Vec<ContainerSetSlotS2C>) {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut healths = Vec::new();
        let mut slots = Vec::new();
        while Instant::now() < deadline {
            let frame = self.read_raw();
            if frame.packet_id == PlayKeepAliveS2C::ID
                && let Ok(ka) = PlayKeepAliveS2C::decode(&frame.payload)
            {
                self.send(&PlayKeepAliveC2S {
                    keep_alive_id: ka.keep_alive_id,
                });
                continue;
            }
            if frame.packet_id == SetHealthS2C::ID {
                healths.push(SetHealthS2C::decode(&frame.payload).expect("decode SetHealthS2C"));
                continue;
            }
            if frame.packet_id == ContainerSetSlotS2C::ID {
                slots.push(
                    ContainerSetSlotS2C::decode(&frame.payload)
                        .expect("decode ContainerSetSlotS2C"),
                );
                continue;
            }
            if frame.packet_id == SystemChatMessageS2C::ID {
                let msg =
                    SystemChatMessageS2C::decode(&frame.payload).expect("decode SystemChatMessage");
                return (
                    String::from_utf8_lossy(&msg.content_nbt).into_owned(),
                    healths,
                    slots,
                );
            }
        }
        panic!("timed out waiting for chat reply: {label}");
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

#[test]
fn live_held_block_placement_broadcasts_block_and_syncs_hotbar() {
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
    let (alice_id, _) = alice.join_play("Placer");
    let mut bob = SurvivalClient::connect(addr);
    let (bob_id, _) = bob.join_play("Watcher");
    assert_ne!(alice_id, bob_id);

    // /give puts oak planks into the empty hotbar slot 0 and syncs it.
    alice.send_chat_command("give minecraft:oak_planks 2");
    let (give_text, _, give_slots) = alice.read_chat_with_effects("/give reply");
    assert!(
        give_text.contains("/give: gave 2xminecraft:oak_planks"),
        "expected /give success reply, got: {give_text}"
    );
    assert!(
        give_slots.iter().any(|slot| {
            slot.window_id == 0 && slot.slot == 36 && slot.item_count == 2 && slot.item_id.is_some()
        }),
        "expected hotbar ContainerSetSlotS2C(slot=36,count=2), got: {give_slots:?}"
    );

    alice.send(&SetHeldItemC2S { slot: 0 });
    let place_pos = WireBlockPos::new(4, 64, 4);
    alice.send(&UseItemOnC2S {
        hand: 0,
        location: place_pos,
        face: 1,
        cursor_x: 0.5,
        cursor_y: 1.0,
        cursor_z: 0.5,
        inside_block: false,
        sequence: 41,
    });

    // oak_planks default block state id = 15, wire item id = 36 in 1.21.1.
    const OAK_PLANKS_STATE: i32 = 15;
    const OAK_PLANKS_ITEM: i32 = 36;
    let mut saw_ack = false;
    let mut saw_block_update = false;
    let mut saw_hotbar_decrement = false;
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline
        && !(saw_ack && saw_block_update && saw_hotbar_decrement)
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
            x if x == AcknowledgeBlockChangeS2C::ID => {
                let ack = AcknowledgeBlockChangeS2C::decode(&frame.payload).expect("decode Ack");
                if ack.sequence == 41 {
                    saw_ack = true;
                }
            }
            x if x == BlockUpdate::ID => {
                let update = BlockUpdate::decode(&frame.payload).expect("decode BlockUpdate");
                if update.pos == place_pos && update.block_state_id == OAK_PLANKS_STATE {
                    saw_block_update = true;
                }
            }
            x if x == ContainerSetSlotS2C::ID => {
                let slot = ContainerSetSlotS2C::decode(&frame.payload).expect("decode slot");
                if slot.window_id == 0
                    && slot.slot == 36
                    && slot.item_count == 1
                    && slot.item_id == Some(OAK_PLANKS_ITEM)
                {
                    saw_hotbar_decrement = true;
                }
            }
            _ => {}
        }
    }
    assert!(saw_ack, "expected AcknowledgeBlockChangeS2C(seq=41)");
    assert!(
        saw_block_update,
        "expected BlockUpdate at {place_pos:?} with oak_planks state {OAK_PLANKS_STATE}"
    );
    assert!(
        saw_hotbar_decrement,
        "expected ContainerSetSlotS2C decrementing hotbar slot 36 to 1x oak_planks"
    );

    let mut bob_saw_block = false;
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline && !bob_saw_block {
        let frame = bob.read_raw();
        match frame.packet_id {
            x if x == PlayKeepAliveS2C::ID => {
                if let Ok(ka) = PlayKeepAliveS2C::decode(&frame.payload) {
                    bob.send(&PlayKeepAliveC2S {
                        keep_alive_id: ka.keep_alive_id,
                    });
                }
            }
            x if x == BlockUpdate::ID => {
                let update = BlockUpdate::decode(&frame.payload).expect("decode BlockUpdate");
                if update.pos == place_pos && update.block_state_id == OAK_PLANKS_STATE {
                    bob_saw_block = true;
                }
            }
            _ => {}
        }
    }
    assert!(
        bob_saw_block,
        "expected peer Bob to receive BlockUpdate for placed oak_planks"
    );

    alice.disconnect();
    bob.disconnect();
    server.shutdown();
}

#[test]
fn live_eat_food_tracks_hunger_and_refuses_at_full_or_non_food() {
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
    let (alice_id, _) = alice.join_play("Eater");
    let mut bob = SurvivalClient::connect(addr);
    let (_bob_id, _) = bob.join_play("Puncher");

    alice.send_chat_command("give minecraft:bread 2");
    let (give_text, _, _) = alice.read_chat_with_effects("/give bread reply");
    assert!(
        give_text.contains("/give: gave 2xminecraft:bread"),
        "expected bread in Alice's inventory, got: {give_text}"
    );

    // Refuses when already full and leaves inventory untouched.
    alice.send_chat_command("eat");
    let (full_text, full_healths, full_slots) = alice.read_chat_with_effects("/eat full reply");
    assert!(
        full_text.contains("/eat: food is already full"),
        "expected full-food refusal, got: {full_text}"
    );
    assert!(
        full_healths.is_empty() && full_slots.is_empty(),
        "expected no health/slot sync packets on /eat error"
    );

    // Refuses non-food held item without mutating inventory.
    bob.send_chat_command("give minecraft:oak_planks 1");
    let (bob_give, _, _) = bob.read_chat_with_effects("/give planks reply");
    assert!(
        bob_give.contains("/give: gave 1xminecraft:oak_planks"),
        "expected oak_planks in Bob's inventory, got: {bob_give}"
    );
    bob.send_chat_command("eat");
    let (non_food_text, non_food_healths, non_food_slots) =
        bob.read_chat_with_effects("/eat non-food reply");
    assert!(
        non_food_text.contains("is not edible"),
        "expected non-food refusal, got: {non_food_text}"
    );
    assert!(
        non_food_healths.is_empty() && non_food_slots.is_empty(),
        "expected no health/slot sync packets on non-food /eat error"
    );
    bob.send_chat_command("inv");
    let inv_msg: SystemChatMessageS2C = bob.read_until("/inv after non-food /eat");
    let inv_text = String::from_utf8_lossy(&inv_msg.content_nbt);
    assert!(
        inv_text.contains("items=1"),
        "expected Bob inventory unchanged at items=1, got: {inv_text}"
    );

    // Bob hits Alice; live hunger/regen ticks drain saturation and drop food < 20.
    bob.send(&InteractEntityC2S {
        entity_id: alice_id,
        action: InteractAction::Attack,
        sneaking: false,
    });
    let deadline = Instant::now() + Duration::from_secs(12);
    let mut saw_low_food = false;
    while Instant::now() < deadline {
        let frame = alice.read_raw();
        match frame.packet_id {
            x if x == PlayKeepAliveS2C::ID => {
                if let Ok(ka) = PlayKeepAliveS2C::decode(&frame.payload) {
                    alice.send(&PlayKeepAliveC2S {
                        keep_alive_id: ka.keep_alive_id,
                    });
                }
            }
            x if x == SetHealthS2C::ID => {
                let health =
                    SetHealthS2C::decode(&frame.payload).expect("decode ticker SetHealthS2C");
                if health.food < 20 {
                    saw_low_food = true;
                    break;
                }
            }
            _ => {}
        }
    }
    assert!(
        saw_low_food,
        "expected live hunger/regen ticker to lower Alice's food below 20"
    );

    // /eat consumes held bread, restores food, and sends health + hotbar sync.
    alice.send_chat_command("eat");
    let (eat_text, eat_healths, eat_slots) = alice.read_chat_with_effects("/eat success reply");
    assert!(
        eat_text.contains("/eat: ate minecraft:bread food=20/20")
            && eat_text.contains("sat=")
            && eat_text.contains("hp="),
        "expected /eat success reply, got: {eat_text}"
    );
    assert!(
        eat_healths.iter().any(|health| health.food == 20),
        "expected SetHealthS2C with food=20 after eating, got: {eat_healths:?}"
    );
    assert!(
        eat_slots.iter().any(|slot| {
            slot.window_id == 0
                && slot.slot == 36
                && slot.item_count == 1
                && slot.item_id.is_some()
        }),
        "expected hotbar ContainerSetSlotS2C(slot=36,count=1) after eating, got: {eat_slots:?}"
    );

    alice.send_chat_command("inv");
    let inv_msg: SystemChatMessageS2C = alice.read_until("/inv after eating");
    let inv_text = String::from_utf8_lossy(&inv_msg.content_nbt);
    assert!(
        inv_text.contains("minecraft:breadx1") && inv_text.contains("food=20"),
        "expected one bread left and food=20, got: {inv_text}"
    );

    alice.disconnect();
    bob.disconnect();
    server.shutdown();
}

fn status_field(text: &str, key: &str) -> u32 {
    text.split_whitespace()
        .find_map(|token| token.strip_prefix(key))
        .and_then(|value| value.split('/').next())
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(0)
}

#[test]
fn live_furnace_load_ticks_smelt_and_take_delivers_stone() {
    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig {
        bind_addr: "127.0.0.1:0".to_owned(),
        desktop_join: false,
        multiplayer_visibility: true,
        live_tick_interval_ms: Some(5),
        survival_broadcasts: true,
        ..VanillaSessionConfig::default()
    })
    .expect("start survival session server");
    let addr = server.addr();

    let mut alice = SurvivalClient::connect(addr);
    let (_alice_id, _) = alice.join_play("Smelter");

    alice.send_chat_command("furnace load minecraft:cobblestone minecraft:coal");
    let (load_text, _, _) = alice.read_chat_with_effects("/furnace load reply");
    assert!(
        load_text.contains("/furnace load:")
            && load_text.contains("input=minecraft:cobblestone")
            && load_text.contains("fuel=minecraft:coal"),
        "expected furnace loaded reply, got: {load_text}"
    );

    let deadline = Instant::now() + Duration::from_secs(10);
    let mut saw_progress = false;
    let mut saw_output = false;
    let mut last_status = String::new();
    while Instant::now() < deadline && !saw_output {
        alice.send_chat_command("furnace status");
        let (status_text, _, _) = alice.read_chat_with_effects("/furnace status reply");
        last_status = status_text.clone();
        let burn = status_field(&status_text, "burn=");
        let cook = status_field(&status_text, "cook=");
        let output_count = status_field(&status_text, "output_count=");
        if burn > 0 || cook > 0 {
            saw_progress = true;
        }
        if output_count == 1 && status_text.contains("output=minecraft:stone") {
            saw_output = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    assert!(
        saw_progress,
        "expected live furnace burn/cook progress, last status: {last_status}"
    );
    assert!(
        saw_output,
        "expected furnace to smelt minecraft:stone output, last status: {last_status}"
    );

    alice.send_chat_command("furnace take");
    let (take_text, _, take_slots) = alice.read_chat_with_effects("/furnace take reply");
    assert!(
        take_text.contains("/furnace take: took 1xminecraft:stone"),
        "expected furnace take reply with stone, got: {take_text}"
    );
    assert!(
        take_slots.iter().any(|slot| {
            slot.window_id == 0
                && (36..=44).contains(&slot.slot)
                && slot.item_count == 1
                && slot.item_id.is_some()
        }),
        "expected hotbar ContainerSetSlotS2C for taken stone, got: {take_slots:?}"
    );

    alice.send_chat_command("inv");
    let inv_msg: SystemChatMessageS2C = alice.read_until("/inv after furnace take");
    let inv_text = String::from_utf8_lossy(&inv_msg.content_nbt);
    assert!(
        inv_text.contains("minecraft:stonex1"),
        "expected minecraft:stonex1 in Alice's inventory, got: {inv_text}"
    );

    alice.send_chat_command("furnace status");
    let (after_text, _, _) = alice.read_chat_with_effects("/furnace status after take");
    assert!(
        after_text.contains("output_count=0"),
        "expected furnace output emptied after take, got: {after_text}"
    );

    alice.disconnect();
    server.shutdown();
}

#[test]
fn live_crafting_table_and_furnace_gui_open_click_and_take_output() {
    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig {
        bind_addr: "127.0.0.1:0".to_owned(),
        desktop_join: false,
        multiplayer_visibility: true,
        live_tick_interval_ms: Some(20),
        survival_broadcasts: true,
        ..VanillaSessionConfig::default()
    })
    .expect("start survival session server");
    let addr = server.addr();

    let mut alice = SurvivalClient::connect(addr);
    let (_alice_id, _) = alice.join_play("GuiTester");

    const CRAFTING_TABLE_STATE: i32 = 4277;
    const FURNACE_STATE: i32 = 4295;
    let table_pos = WireBlockPos::new(4, 64, 4);
    let furnace_pos = WireBlockPos::new(6, 64, 6);

    // 1) Place a crafting table via UseItemOnC2S and right-click it.
    alice.send_chat_command("give minecraft:crafting_table 1");
    let (give_table, _, _) = alice.read_chat_with_effects("/give crafting_table reply");
    assert!(
        give_table.contains("/give: gave 1xminecraft:crafting_table"),
        "expected crafting table in inventory, got: {give_table}"
    );
    alice.send(&SetHeldItemC2S { slot: 0 });
    alice.send(&UseItemOnC2S {
        hand: 0,
        location: table_pos,
        face: 1,
        cursor_x: 0.5,
        cursor_y: 1.0,
        cursor_z: 0.5,
        inside_block: false,
        sequence: 20,
    });
    let ack: AcknowledgeBlockChangeS2C = alice.read_until("crafting table place ack");
    assert_eq!(ack.sequence, 20);
    let mut saw_table_block = false;
    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline && !saw_table_block {
        let frame = alice.read_raw();
        if frame.packet_id == BlockUpdate::ID {
            let update = BlockUpdate::decode(&frame.payload).expect("decode BlockUpdate");
            if update.pos == table_pos && update.block_state_id == CRAFTING_TABLE_STATE {
                saw_table_block = true;
            }
        } else if frame.packet_id == PlayKeepAliveS2C::ID
            && let Ok(ka) = PlayKeepAliveS2C::decode(&frame.payload)
        {
            alice.send(&PlayKeepAliveC2S {
                keep_alive_id: ka.keep_alive_id,
            });
        }
    }
    assert!(saw_table_block, "expected placed crafting_table block update");

    alice.send(&UseItemOnC2S {
        hand: 0,
        location: table_pos,
        face: 1,
        cursor_x: 0.5,
        cursor_y: 1.0,
        cursor_z: 0.5,
        inside_block: false,
        sequence: 21,
    });
    let ack: AcknowledgeBlockChangeS2C = alice.read_until("crafting table interact ack");
    assert_eq!(ack.sequence, 21);
    let crafting_open: OpenScreenS2C = alice.read_until("crafting table OpenScreenS2C");
    assert_eq!(crafting_open.window_type, 11);
    assert!(
        crafting_open
            .title_nbt
            .windows(b"Crafting".len())
            .any(|window| window == b"Crafting"),
        "expected Crafting title NBT, got {:?}",
        crafting_open.title_nbt
    );
    let crafting_window_id =
        u8::try_from(crafting_open.window_id).expect("crafting window id fits u8");
    alice.send(&CloseContainerC2S {
        window_id: crafting_window_id,
    });

    // 2) Place a furnace via UseItemOnC2S and load it at its block position.
    alice.send_chat_command("give minecraft:furnace 1");
    let (give_furnace, _, _) = alice.read_chat_with_effects("/give furnace reply");
    assert!(
        give_furnace.contains("/give: gave 1xminecraft:furnace"),
        "expected furnace in inventory, got: {give_furnace}"
    );
    alice.send(&SetHeldItemC2S { slot: 0 });
    alice.send(&UseItemOnC2S {
        hand: 0,
        location: furnace_pos,
        face: 1,
        cursor_x: 0.5,
        cursor_y: 1.0,
        cursor_z: 0.5,
        inside_block: false,
        sequence: 22,
    });
    let ack: AcknowledgeBlockChangeS2C = alice.read_until("furnace place ack");
    assert_eq!(ack.sequence, 22);
    let mut saw_furnace_block = false;
    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline && !saw_furnace_block {
        let frame = alice.read_raw();
        if frame.packet_id == BlockUpdate::ID {
            let update = BlockUpdate::decode(&frame.payload).expect("decode BlockUpdate");
            if update.pos == furnace_pos && update.block_state_id == FURNACE_STATE {
                saw_furnace_block = true;
            }
        } else if frame.packet_id == PlayKeepAliveS2C::ID
            && let Ok(ka) = PlayKeepAliveS2C::decode(&frame.payload)
        {
            alice.send(&PlayKeepAliveC2S {
                keep_alive_id: ka.keep_alive_id,
            });
        }
    }
    assert!(saw_furnace_block, "expected placed furnace block update");

    // Stand on the furnace block so /furnace load targets its position.
    alice.send(&SetPlayerPositionC2S {
        x: f64::from(furnace_pos.x) + 0.5,
        y: f64::from(furnace_pos.y),
        z: f64::from(furnace_pos.z) + 0.5,
        on_ground: true,
    });
    alice.send_chat_command("inv");
    let _: SystemChatMessageS2C = alice.read_until("position applied barrier");
    alice.send_chat_command("furnace load minecraft:cobblestone minecraft:coal");
    let (load_text, _, _) = alice.read_chat_with_effects("/furnace load reply");
    assert!(
        load_text.contains("/furnace load:")
            && load_text.contains("(6,64,6)")
            && load_text.contains("input=minecraft:cobblestone")
            && load_text.contains("fuel=minecraft:coal"),
        "expected furnace loaded at (6,64,6), got: {load_text}"
    );

    // 3) Right-click the furnace -> OpenScreenS2C(13) + live slot syncs.
    alice.send(&UseItemOnC2S {
        hand: 0,
        location: furnace_pos,
        face: 1,
        cursor_x: 0.5,
        cursor_y: 1.0,
        cursor_z: 0.5,
        inside_block: false,
        sequence: 23,
    });
    let ack: AcknowledgeBlockChangeS2C = alice.read_until("furnace open ack");
    assert_eq!(ack.sequence, 23);
    let furnace_open: OpenScreenS2C = alice.read_until("furnace OpenScreenS2C");
    assert_eq!(furnace_open.window_type, 13);
    assert!(
        furnace_open
            .title_nbt
            .windows(b"Furnace".len())
            .any(|window| window == b"Furnace"),
        "expected Furnace title NBT, got {:?}",
        furnace_open.title_nbt
    );
    let furnace_window_id = u8::try_from(furnace_open.window_id).expect("furnace id fits u8");
    let mut initial_slots: Vec<ContainerSetSlotS2C> = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline && initial_slots.len() < 3 {
        let frame = alice.read_raw();
        match frame.packet_id {
            x if x == PlayKeepAliveS2C::ID => {
                if let Ok(ka) = PlayKeepAliveS2C::decode(&frame.payload) {
                    alice.send(&PlayKeepAliveC2S {
                        keep_alive_id: ka.keep_alive_id,
                    });
                }
            }
            x if x == ContainerSetSlotS2C::ID => {
                let slot = ContainerSetSlotS2C::decode(&frame.payload).expect("decode slot");
                if slot.window_id == i8::try_from(furnace_window_id).unwrap_or(0) {
                    initial_slots.push(slot);
                }
            }
            _ => {}
        }
    }
    assert_eq!(initial_slots.len(), 3, "expected 3 live furnace slot syncs");
    assert_eq!(
        (
            initial_slots[0].slot,
            initial_slots[0].item_count,
            initial_slots[0].item_id
        ),
        (0, 1, Some(35)),
        "expected slot 0 = 1x cobblestone (wire 35), got {:?}",
        initial_slots[0]
    );
    // The first smelting tick consumes the coal. It can run between the
    // load reply and OpenScreen. Verify the burn below in either ordering.
    let fuel = &initial_slots[1];
    assert_eq!(fuel.slot, 1);
    assert!(
        matches!((fuel.item_count, fuel.item_id), (1, Some(803)) | (0, None)),
        "expected coal or its consumed slot, got {fuel:?}"
    );
    assert_eq!(
        (initial_slots[2].slot, initial_slots[2].item_count),
        (2, 0),
        "expected slot 2 output empty before smelting, got {:?}",
        initial_slots[2]
    );

    // 4) Wait for smelting to finish, then click slot 2 through the open window.
    let deadline = Instant::now() + Duration::from_secs(12);
    let mut saw_output = false;
    let mut last_status = String::new();
    while Instant::now() < deadline && !saw_output {
        alice.send_chat_command("furnace status");
        let (status_text, _, _) = alice.read_chat_with_effects("/furnace status reply");
        last_status = status_text;
        if status_field(&last_status, "output_count=") == 1
            && last_status.contains("output=minecraft:stone")
        {
            let burn = status_field(&last_status, "burn=");
            assert!(
                (1..1600).contains(&burn) && last_status.contains("/1600 cook="),
                "stone must come from an active coal burn, got {last_status}"
            );
            saw_output = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    assert!(
        saw_output,
        "expected furnace to smelt stone, last status: {last_status}"
    );

    alice.send(&ClickContainerC2S {
        window_id: furnace_window_id,
        state_id: initial_slots[0].state_id,
        slot: 2,
        button: 0,
        mode: 0,
        changed_slots: Vec::new(),
        carried_count: 0,
        carried_item_id: None,
    });
    let mut saw_output_cleared = false;
    let mut saw_hotbar_stone = false;
    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline && !(saw_output_cleared && saw_hotbar_stone) {
        let frame = alice.read_raw();
        match frame.packet_id {
            x if x == PlayKeepAliveS2C::ID => {
                if let Ok(ka) = PlayKeepAliveS2C::decode(&frame.payload) {
                    alice.send(&PlayKeepAliveC2S {
                        keep_alive_id: ka.keep_alive_id,
                    });
                }
            }
            x if x == ContainerSetSlotS2C::ID => {
                let slot = ContainerSetSlotS2C::decode(&frame.payload).expect("decode slot");
                if slot.window_id == i8::try_from(furnace_window_id).unwrap_or(0)
                    && slot.slot == 2
                    && slot.item_count == 0
                    && slot.item_id.is_none()
                {
                    saw_output_cleared = true;
                }
                if slot.window_id == 0
                    && slot.slot == 36
                    && slot.item_count == 1
                    && slot.item_id == Some(1)
                {
                    saw_hotbar_stone = true;
                }
            }
            _ => {}
        }
    }
    assert!(
        saw_output_cleared,
        "expected ContainerSetSlotS2C clearing furnace output slot 2"
    );
    assert!(
        saw_hotbar_stone,
        "expected ContainerSetSlotS2C with 1x stone (wire 1) in hotbar slot 36"
    );

    alice.send(&CloseContainerC2S {
        window_id: furnace_window_id,
    });
    alice.send_chat_command("inv");
    let inv_msg: SystemChatMessageS2C = alice.read_until("/inv after furnace GUI take");
    let inv_text = String::from_utf8_lossy(&inv_msg.content_nbt);
    assert!(
        inv_text.contains("minecraft:stonex1"),
        "expected taken stone in inventory, got: {inv_text}"
    );
    assert!(
        server.container_clicks() >= 1,
        "expected furnace click counter to increment"
    );
    assert!(
        server.containers_closed() >= 2,
        "expected crafting + furnace windows closed, got {}",
        server.containers_closed()
    );

    alice.disconnect();
    server.shutdown();
}

fn temp_world_dir(tag: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    std::env::temp_dir().join(format!(
        "mchyper-live-survival-{tag}-{}-{nanos}",
        std::process::id()
    ))
}

#[test]
fn live_survival_world_and_block_persistence_across_restart() {
    const OAK_PLANKS_STATE: i32 = 15;
    const OAK_PLANKS_ITEM: i32 = 36;
    let world_dir = temp_world_dir("restart");
    let target = WireBlockPos::new(2, 81, 2);

    // Boot #1: persistent world, place oak_planks at (2, 81, 2), move player.
    let server1 = VanillaSessionServer::start_with_config(VanillaSessionConfig {
        bind_addr: "127.0.0.1:0".to_owned(),
        desktop_join: false,
        multiplayer_visibility: true,
        live_tick_interval_ms: Some(15),
        survival_broadcasts: true,
        save_world: true,
        world_dir: Some(world_dir.clone()),
        ..VanillaSessionConfig::default()
    })
    .expect("start persistence server #1");
    let addr1 = server1.addr();
    let mut alice = SurvivalClient::connect(addr1);
    let (_id, _) = alice.join_play("Persister");

    alice.send_chat_command("give minecraft:oak_log 1");
    let (give_text, _, _) = alice.read_chat_with_effects("/give oak_log reply");
    assert!(give_text.contains("1xminecraft:oak_log"), "{give_text}");
    alice.send_chat_command("craft planks");
    let (crafted, _, slots) = alice.read_chat_with_effects("planks recipe");
    assert!(slots.iter().any(|s| s.slot == 36 && s.item_id == Some(OAK_PLANKS_ITEM) && s.item_count == 4));
    assert!(crafted.contains("minecraft:oak_planksx4"), "{crafted}");
    alice.send(&SetHeldItemC2S { slot: 0 });
    alice.send(&UseItemOnC2S {
        hand: 0,
        location: target,
        face: 1,
        cursor_x: 0.5,
        cursor_y: 1.0,
        cursor_z: 0.5,
        inside_block: false,
        sequence: 77,
    });
    let mut saw_ack = false;
    let mut saw_block_update = false;
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline && !(saw_ack && saw_block_update) {
        let frame = alice.read_raw();
        match frame.packet_id {
            x if x == PlayKeepAliveS2C::ID => {
                if let Ok(ka) = PlayKeepAliveS2C::decode(&frame.payload) {
                    alice.send(&PlayKeepAliveC2S {
                        keep_alive_id: ka.keep_alive_id,
                    });
                }
            }
            x if x == AcknowledgeBlockChangeS2C::ID => {
                let ack = AcknowledgeBlockChangeS2C::decode(&frame.payload).expect("decode Ack");
                if ack.sequence == 77 {
                    saw_ack = true;
                }
            }
            x if x == BlockUpdate::ID => {
                let update = BlockUpdate::decode(&frame.payload).expect("decode BlockUpdate");
                if update.pos == target && update.block_state_id == OAK_PLANKS_STATE {
                    saw_block_update = true;
                }
            }
            _ => {}
        }
    }
    assert!(saw_ack, "expected placement ack on boot #1");
    assert!(saw_block_update, "expected oak_planks block update on boot #1");
    assert_eq!(
        server1.block_state(target),
        Some(OAK_PLANKS_STATE),
        "oak_planks must be recorded in the live overlay"
    );

    // Move and persist a distinct player position, then disconnect and stop.
    alice.send(&SetPlayerPositionC2S {
        x: 5.5,
        y: 70.0,
        z: -3.25,
        on_ground: true,
    });
    alice.send_chat_command("inv");
    let _: SystemChatMessageS2C = alice.read_until("position barrier before disconnect");
    alice.disconnect();

    // Wait for disconnect handling to save playerdata before shutting down.
    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline && server1.online_players() > 0 {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(server1.online_players(), 0, "player must disconnect cleanly");
    server1.shutdown();

    // Boot #2: fresh server on the exact same world_dir.
    let server2 = VanillaSessionServer::start_with_config(VanillaSessionConfig {
        bind_addr: "127.0.0.1:0".to_owned(),
        desktop_join: false,
        multiplayer_visibility: true,
        live_tick_interval_ms: Some(15),
        survival_broadcasts: true,
        save_world: true,
        world_dir: Some(world_dir.clone()),
        ..VanillaSessionConfig::default()
    })
    .expect("start persistence server #2");
    let addr2 = server2.addr();
    let mut alice2 = SurvivalClient::connect(addr2);
    let (_id2, sync) = alice2.join_play("Persister");
    let restored: ContainerSetSlotS2C = alice2.read_until("restored hotbar stack");
    assert_eq!((restored.window_id, restored.slot), (0, 36));
    assert_eq!((restored.item_id, restored.item_count), (Some(OAK_PLANKS_ITEM), 3));
    alice2.send_chat_command("inv");
    let (inventory, _, _) = alice2.read_chat_with_effects("inventory after restart");
    assert!(inventory.contains("minecraft:oak_planksx3"), "{inventory}");
    assert!(
        (sync.x - 5.5).abs() < 1e-6
            && (sync.y - 70.0).abs() < 1e-6
            && (sync.z + 3.25).abs() < 1e-6,
        "expected persisted player position (5.5,70.0,-3.25), got ({},{},{})",
        sync.x,
        sync.y,
        sync.z
    );

    // Break the persisted oak_planks at (2, 81, 2) over live TCP and pick it up.
    alice2.send(&SetPlayerPositionC2S {
        x: f64::from(target.x) + 0.5,
        y: f64::from(target.y),
        z: f64::from(target.z) + 0.5,
        on_ground: true,
    });
    alice2.send(&PlayerActionC2S {
        status: 2,
        location: target,
        face: 1,
        sequence: 78,
    });
    let mut saw_drop_spawn = false;
    let mut saw_pickup = false;
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline && !(saw_drop_spawn && saw_pickup) {
        let frame = alice2.read_raw();
        match frame.packet_id {
            x if x == PlayKeepAliveS2C::ID => {
                if let Ok(ka) = PlayKeepAliveS2C::decode(&frame.payload) {
                    alice2.send(&PlayKeepAliveC2S {
                        keep_alive_id: ka.keep_alive_id,
                    });
                }
            }
            x if x == SpawnEntityS2C::ID => {
                let spawn = SpawnEntityS2C::decode(&frame.payload).expect("decode drop spawn");
                if spawn.entity_type == 49 {
                    saw_drop_spawn = true;
                }
            }
            x if x == ContainerSetSlotS2C::ID => {
                let slot = ContainerSetSlotS2C::decode(&frame.payload).expect("decode pickup");
                if slot.window_id == 0
                    && (36..=44).contains(&slot.slot)
                    && slot.item_count == 4
                    && slot.item_id == Some(OAK_PLANKS_ITEM)
                {
                    saw_pickup = true;
                }
            }
            _ => {}
        }
    }
    assert!(
        saw_drop_spawn,
        "expected persisted oak_planks at (2,81,2) to drop on break after restart"
    );
    assert!(
        saw_pickup,
        "expected picked-up oak_planks (wire item 36) synced to hotbar after restart"
    );

    alice2.disconnect();
    server2.shutdown();
    let _ = std::fs::remove_dir_all(&world_dir);
}

#[path = "live_survival_loop_e2e/block_state_remap.rs"]
mod block_state_remap;
