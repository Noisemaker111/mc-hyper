//! Exact Vanilla Minecraft 1.21.1 (protocol 767) client session server.
//!
//! [`VanillaSessionServer`] binds `127.0.0.1:0` and speaks the real
//! 1.21.1 wire flow over TCP using `mchyper_proto::vanilla_1_21_1`
//! packets on top of the threshold-compressed framing from
//! `mchyper_proto::codec`:
//!
//! Handshaking -> LoginStart -> `SetCompression(256)` -> LoginSuccess
//! -> LoginAcknowledged -> Configuration (`SelectKnownPacks`,
//! all 5 `minimal_vanilla_1_21_1_registries()`, `UpdateTags`,
//! `FinishConfiguration`) -> Play (`VanillaPlayLoginS2C`,
//! `SetCenterChunk`, a real `.mca`-decoded compressed `ChunkDataPacket`,
//! `SynchronizePlayerPosition`), then gameplay: `PlayerActionC2S`
//! block break (state 0), `UseItemOnC2S` block place (state 1), each
//! answered with `AcknowledgeBlockChangeS2C` + `BlockUpdate`, and
//! `ChatCommandC2S` answered with a `SystemChatMessageS2C`.

use std::collections::HashMap;
use std::io::{self, Write as _};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mchyper_core::ChunkPos;
use mchyper_proto::codec::{
    BlockPos as WireBlockPos, DEFAULT_MAX_PACKET_BYTES, RawFrame, encode_compressed_frame,
    encode_frame, read_compressed_frame_from, read_frame_from,
};
use mchyper_proto::packets::{
    AcknowledgeFinishConfiguration, BlockUpdate, ChunkDataPacket, Handshake,
    LoginAcknowledged, LoginStart, LoginSuccess, Packet, SetCenterChunk, SetCompression,
    SynchronizePlayerPosition,
};
use mchyper_proto::vanilla_1_21_1::{
    AcknowledgeBlockChangeS2C, ChatCommandC2S, KnownPack,minimal_vanilla_1_21_1_registries,
    PlayerActionC2S, PROTOCOL_1_21_1, RegistryDataS2C, SelectKnownPacksC2S, SelectKnownPacksS2C,
    SystemChatMessageS2C, TagEntry, UpdateTagsS2C, UseItemOnC2S, VanillaPlayLoginS2C,
};

use crate::world_store::WorldStore;

/// Compression threshold negotiated during Login, as in vanilla.
pub const COMPRESSION_THRESHOLD: i32 = 256;
/// Block state written by a finished `PlayerAction` break (air).
pub const BREAK_BLOCK_STATE: i32 = 0;
/// Block state written by a `UseItemOn` place (stone state id 1).
pub const PLACE_BLOCK_STATE: i32 = 1;

#[derive(Debug, Default)]
struct VanillaState {
    blocks: HashMap<WireBlockPos, i32>,
    next_entity_id: i32,
    block_changes: u64,
    chat_commands: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Handshaking,
    Login,
    AwaitKnownPacks,
    AwaitFinishAck,
    Play,
}

/// Live Vanilla 1.21.1 session server on an ephemeral loopback port.
pub struct VanillaSessionServer {
    addr: SocketAddr,
    shutdown: Arc<AtomicBool>,
    accept_thread: Option<std::thread::JoinHandle<()>>,
    state: Arc<Mutex<VanillaState>>,
    chunk_packet: ChunkDataPacket,
    world_dir: PathBuf,
}

impl VanillaSessionServer {
    /// Binds `127.0.0.1:0`, generates a one-chunk real `.mca` world for
    /// the join chunk burst, and starts accepting connections.
    pub fn start() -> Result<Self, io::Error> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let addr = listener.local_addr()?;
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let world_dir = std::env::temp_dir().join(format!(
            "mchyper-vanilla-session-{}-{nanos}",
            std::process::id()
        ));
        let store = WorldStore::generate_and_save(&world_dir, 0x05EE_D767, 0)
            .map_err(|e| io::Error::other(e.to_string()))?;
        let chunk_packet = store.encode_chunk_packet(ChunkPos::new(0, 0)).ok_or_else(|| {
            io::Error::other("generated chunk did not encode")
        })?;
        let state = Arc::new(Mutex::new(VanillaState {
            blocks: HashMap::new(),
            next_entity_id: 42,
            block_changes: 0,
            chat_commands: 0,
        }));
        let shutdown = Arc::new(AtomicBool::new(false));
        let thread_state = Arc::clone(&state);
        let thread_chunk = chunk_packet.clone();
        let thread_shutdown = Arc::clone(&shutdown);
        let accept_thread = std::thread::spawn(move || {
            while !thread_shutdown.load(Ordering::SeqCst) {
                let Ok((stream, _)) = listener.accept() else {
                    break;
                };
                if thread_shutdown.load(Ordering::SeqCst) {
                    break;
                }
                let conn_state = Arc::clone(&thread_state);
                let conn_chunk = thread_chunk.clone();
                std::thread::spawn(move || handle_connection(stream, conn_state, conn_chunk));
            }
        });
        Ok(Self {
            addr,
            shutdown,
            accept_thread: Some(accept_thread),
            state,
            chunk_packet,
            world_dir,
        })
    }

    /// The bound address (ephemeral port resolved).
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// The chunk packet sent to every joining client.
    pub fn chunk_packet(&self) -> &ChunkDataPacket {
        &self.chunk_packet
    }

    /// Block state recorded at `pos` by break/place gameplay, if any.
    pub fn block_state(&self, pos: WireBlockPos) -> Option<i32> {
        self.state.lock().ok()?.blocks.get(&pos).copied()
    }

    /// Number of block mutations applied so far.
    pub fn block_changes(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.block_changes)
    }

    /// Number of chat commands answered so far.
    pub fn chat_commands(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.chat_commands)
    }

    /// Stops accepting connections and joins the accept thread.
    pub fn shutdown(mut self) {
        self.stop();
    }

    fn stop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        if let Ok(wake) = TcpStream::connect(self.addr) {
            drop(wake);
        }
        if let Some(thread) = self.accept_thread.take()
            && thread.join().is_err()
        {
            eprintln!("vanilla session accept thread panicked during shutdown");
        }
        if std::fs::remove_dir_all(&self.world_dir).is_err() {
            eprintln!("vanilla session temp world cleanup failed: {}", self.world_dir.display());
        }
    }
}

impl Drop for VanillaSessionServer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn send_packet<P: Packet>(
    stream: &mut TcpStream,
    packet: &P,
    threshold: Option<i32>,
) -> bool {
    let frame = match threshold {
        Some(thr) => match encode_compressed_frame(P::ID, &packet.encode(), thr) {
            Ok(frame) => frame,
            Err(_) => return false,
        },
        None => encode_frame(P::ID, &packet.encode()),
    };
    stream.write_all(&frame).is_ok() && stream.flush().is_ok()
}

fn known_packs() -> Vec<KnownPack> {
    vec![KnownPack {
        namespace: "minecraft".to_owned(),
        id: "core".to_owned(),
        version: "1.21.1".to_owned(),
    }]
}

fn update_tags() -> UpdateTagsS2C {
    UpdateTagsS2C {
        registries: vec![
            (
                "minecraft:dimension_type".to_owned(),
                vec![TagEntry {
                    name: "minecraft:overworld".to_owned(),
                    ids: vec![0],
                }],
            ),
            (
                "minecraft:worldgen/biome".to_owned(),
                vec![TagEntry {
                    name: "plains".to_owned(),
                    ids: vec![0],
                }],
            ),
        ],
    }
}

fn handle_connection(
    mut stream: TcpStream,
    state: Arc<Mutex<VanillaState>>,
    chunk: ChunkDataPacket,
) {
    if stream.set_read_timeout(Some(Duration::from_secs(30))).is_err()
        || stream.set_write_timeout(Some(Duration::from_secs(5))).is_err()
        || stream.set_nodelay(true).is_err()
    {
        return;
    }
    let mut phase = Phase::Handshaking;
    let mut threshold: Option<i32> = None;
    loop {
        let frame = match threshold {
            Some(thr) => read_compressed_frame_from(&mut stream, thr, DEFAULT_MAX_PACKET_BYTES),
            None => read_frame_from(&mut stream, DEFAULT_MAX_PACKET_BYTES),
        };
        let Ok(frame) = frame else { break };
        if !handle_frame(&mut stream, &state, &chunk, &frame, &mut phase, &mut threshold) {
            break;
        }
    }
    if stream.shutdown(Shutdown::Both).is_err() {
        // Socket fully closes on drop.
    }
}

fn handle_frame(
    stream: &mut TcpStream,
    state: &Arc<Mutex<VanillaState>>,
    chunk: &ChunkDataPacket,
    frame: &RawFrame,
    phase: &mut Phase,
    threshold: &mut Option<i32>,
) -> bool {
    match *phase {
        Phase::Handshaking => {
            if frame.packet_id != Handshake::ID {
                return false;
            }
            let Ok(handshake) = Handshake::decode(&frame.payload) else {
                return false;
            };
            if handshake.protocol_version != PROTOCOL_1_21_1 || handshake.next_state != 2 {
                return false;
            }
            *phase = Phase::Login;
            true
        }
        Phase::Login => handle_login_frame(stream, frame, phase, threshold),
        Phase::AwaitKnownPacks => {
            if frame.packet_id != SelectKnownPacksC2S::ID {
                return false;
            }
            if SelectKnownPacksC2S::decode(&frame.payload).is_err() {
                return false;
            }
            // All 5 minimal vanilla registries, then tags, then finish.
            for registry in minimal_vanilla_1_21_1_registries() {
                let packet: &RegistryDataS2C = &registry;
                if !send_packet(stream, packet, *threshold) {
                    return false;
                }
            }
            if !send_packet(stream, &update_tags(), *threshold) {
                return false;
            }
            *phase = Phase::AwaitFinishAck;
            send_packet(
                stream,
                &mchyper_proto::packets::FinishConfiguration,
                *threshold,
            )
        }
        Phase::AwaitFinishAck => {
            if frame.packet_id != AcknowledgeFinishConfiguration::ID {
                return false;
            }
            if AcknowledgeFinishConfiguration::decode(&frame.payload).is_err() {
                return false;
            }
            *phase = Phase::Play;
            let entity_id = {
                let Ok(mut guard) = state.lock() else {
                    return false;
                };
                let id = guard.next_entity_id;
                guard.next_entity_id += 1;
                id
            };
            let login = VanillaPlayLoginS2C {
                entity_id,
                is_hardcore: false,
                dimension_names: vec!["minecraft:overworld".to_owned()],
                max_players: 20,
                view_distance: 10,
                simulation_distance: 10,
                reduced_debug_info: false,
                enable_respawn_screen: true,
                do_limited_crafting: false,
                dimension_type_id: 0,
                dimension_name: "minecraft:overworld".to_owned(),
                hashed_seed: 0x05EE_D767,
                game_mode: 0,
                previous_game_mode: -1,
                is_debug: false,
                is_flat: false,
                has_death_location: false,
                portal_cooldown: 0,
                enforces_secure_chat: false,
            };
            send_packet(stream, &login, *threshold)
                && send_packet(
                    stream,
                    &SetCenterChunk {
                        chunk_x: chunk.chunk_x,
                        chunk_z: chunk.chunk_z,
                    },
                    *threshold,
                )
                && send_packet(stream, chunk, *threshold)
                && send_packet(
                    stream,
                    &SynchronizePlayerPosition {
                        x: 0.0,
                        y: 64.0,
                        z: 0.0,
                        yaw: 0.0,
                        pitch: 0.0,
                        flags: 0,
                        teleport_id: 1,
                    },
                    *threshold,
                )
        }
        Phase::Play => handle_play_frame(stream, state, frame, *threshold),
    }
}

fn handle_login_frame(
    stream: &mut TcpStream,
    frame: &RawFrame,
    phase: &mut Phase,
    threshold: &mut Option<i32>,
) -> bool {
    if frame.packet_id == LoginStart::ID {
        let Ok(start) = LoginStart::decode(&frame.payload) else {
            return false;
        };
        if !send_packet(
            stream,
            &SetCompression {
                threshold: COMPRESSION_THRESHOLD,
            },
            None,
        ) {
            return false;
        }
        *threshold = Some(COMPRESSION_THRESHOLD);
        send_packet(
            stream,
            &LoginSuccess {
                uuid: start.uuid,
                username: start.name,
            },
            *threshold,
        )
    } else if frame.packet_id == LoginAcknowledged::ID {
        if LoginAcknowledged::decode(&frame.payload).is_err() {
            return false;
        }
        *phase = Phase::AwaitKnownPacks;
        send_packet(
            stream,
            &SelectKnownPacksS2C {
                packs: known_packs(),
            },
            *threshold,
        )
    } else {
        false
    }
}

fn handle_play_frame(
    stream: &mut TcpStream,
    state: &Arc<Mutex<VanillaState>>,
    frame: &RawFrame,
    threshold: Option<i32>,
) -> bool {
    match frame.packet_id {
        x if x == PlayerActionC2S::ID => {
            let Ok(action) = PlayerActionC2S::decode(&frame.payload) else {
                return false;
            };
            // Status 2 = finish destroy (block break -> air, state 0).
            // Other statuses are acknowledged without a block change.
            if action.status == 2 {
                apply_block_change(state, action.location, BREAK_BLOCK_STATE);
                if !send_packet(
                    stream,
                    &AcknowledgeBlockChangeS2C {
                        sequence: action.sequence,
                    },
                    threshold,
                ) {
                    return false;
                }
                send_packet(
                    stream,
                    &BlockUpdate {
                        pos: action.location,
                        block_state_id: BREAK_BLOCK_STATE,
                    },
                    threshold,
                )
            } else {
                send_packet(
                    stream,
                    &AcknowledgeBlockChangeS2C {
                        sequence: action.sequence,
                    },
                    threshold,
                )
            }
        }
        x if x == UseItemOnC2S::ID => {
            let Ok(place) = UseItemOnC2S::decode(&frame.payload) else {
                return false;
            };
            // Block place at the clicked location (stone, state 1).
            apply_block_change(state, place.location, PLACE_BLOCK_STATE);
            send_packet(
                stream,
                &AcknowledgeBlockChangeS2C {
                    sequence: place.sequence,
                },
                threshold,
            ) && send_packet(
                stream,
                &BlockUpdate {
                    pos: place.location,
                    block_state_id: PLACE_BLOCK_STATE,
                },
                threshold,
            )
        }
        x if x == ChatCommandC2S::ID => {
            let Ok(command) = ChatCommandC2S::decode(&frame.payload) else {
                return false;
            };
            if let Ok(mut guard) = state.lock() {
                guard.chat_commands += 1;
            }
            let reply = SystemChatMessageS2C::from_plain_text(
                &format!("command received: {}", command.command),
                false,
            );
            send_packet(stream, &reply, threshold)
        }
        _ => true,
    }
}

fn apply_block_change(state: &Arc<Mutex<VanillaState>>, pos: WireBlockPos, block_state: i32) {
    if let Ok(mut guard) = state.lock() {
        guard.blocks.insert(pos, block_state);
        guard.block_changes += 1;
    }
}
