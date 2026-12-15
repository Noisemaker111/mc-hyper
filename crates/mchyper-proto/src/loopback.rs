//! Sub-second headless loopback TCP wire client and mini state server.
//!
//! [`LoopbackServer`] binds `127.0.0.1:0`, serves connections on
//! background threads, enforces the Handshaking -> Status /
//! Handshaking -> Login -> Configuration -> Play state machine, and keeps
//! real per-player state. [`HeadlessClient`] drives it over real TCP with
//! no GPU and no JVM.

use std::collections::HashMap;
use std::io::Write as _;
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::ProtoError;
use crate::codec::{BlockPos, DEFAULT_MAX_PACKET_BYTES, RawFrame, encode_frame, read_frame_from};
use crate::packets::{
    AcknowledgeFinishConfiguration, BlockUpdate, ClientInformation, ConnectionState,
    FinishConfiguration, Handshake, KeepAliveClientbound, KeepAliveServerbound, LoginAcknowledged,
    LoginStart, LoginSuccess, Packet, PingRequest, PlayLogin, PongResponse, ProtocolVersion,
    SetBlockAction, SetPlayerPosition, StatusRequest, StatusResponse,
};

/// Keep-alive id the loopback server issues right after PlayLogin.
pub const LOOPBACK_KEEP_ALIVE_ID: i64 = 0x5A5A_1234_9ABC_DEF0u64.cast_signed();

/// First entity id handed out by a fresh loopback server.
pub const FIRST_ENTITY_ID: i32 = 42;

/// Result of a status ping: the server-list JSON and the echoed payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusPingResult {
    /// JSON document from the status response.
    pub json: String,
    /// Pong payload (must equal the ping payload sent).
    pub pong_payload: i64,
}

/// A snapshot of one player's server-side state.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerSnapshot {
    /// Player username.
    pub username: String,
    /// Player UUID.
    pub uuid: [u8; 16],
    /// Assigned entity id (0 until PlayLogin).
    pub entity_id: i32,
    /// Player position `(x, y, z)`.
    pub position: (f64, f64, f64),
    /// Whether the player last reported being on the ground.
    pub on_ground: bool,
    /// Whether the player has ever answered a keep-alive.
    pub keep_alive_acked: bool,
    /// Most recent keep-alive id answered (0 if none yet).
    pub last_keep_alive_id: i64,
    /// Block mutations applied for this player, by position.
    pub blocks: HashMap<BlockPos, i32>,
}

#[derive(Debug, Clone)]
struct PlayerRecord {
    uuid: [u8; 16],
    entity_id: i32,
    position: (f64, f64, f64),
    on_ground: bool,
    keep_alive_acked: bool,
    last_keep_alive_id: i64,
    blocks: HashMap<BlockPos, i32>,
}

#[derive(Debug)]
struct SharedState {
    players: HashMap<String, PlayerRecord>,
    last_username: String,
    next_entity_id: i32,
    rejected: usize,
}

impl SharedState {
    fn new() -> Self {
        Self {
            players: HashMap::new(),
            last_username: String::new(),
            next_entity_id: FIRST_ENTITY_ID,
            rejected: 0,
        }
    }

    fn snapshot(&self) -> Option<PlayerSnapshot> {
        let record = self.players.get(&self.last_username)?;
        Some(PlayerSnapshot {
            username: self.last_username.clone(),
            uuid: record.uuid,
            entity_id: record.entity_id,
            position: record.position,
            on_ground: record.on_ground,
            keep_alive_acked: record.keep_alive_acked,
            last_keep_alive_id: record.last_keep_alive_id,
            blocks: record.blocks.clone(),
        })
    }
}

fn status_json() -> String {
    "{\"version\":{\"name\":\"1.21.1\",\"protocol\":767},\"players\":{\"max\":20,\"online\":1},\
     \"description\":{\"text\":\"MC Hyper loopback\"}}"
    .to_owned()
}

fn send_packet<P: Packet>(
    stream: &mut TcpStream,
    packet: &P,
) -> Result<(), ProtoError> {
    let frame = encode_frame(P::ID, &packet.encode());
    stream
        .write_all(&frame)
        .map_err(|_| ProtoError::Io)?;
    stream.flush().map_err(|_| ProtoError::Io)
}

fn reject(shared: &Arc<Mutex<SharedState>>) {
    if let Ok(mut state) = shared.lock() {
        state.rejected += 1;
    }
}

fn handle_connection(mut stream: TcpStream, shared: Arc<Mutex<SharedState>>) {
    if stream.set_read_timeout(Some(Duration::from_secs(5))).is_err()
        || stream.set_write_timeout(Some(Duration::from_secs(5))).is_err()
        || stream.set_nodelay(true).is_err()
    {
        return;
    }
    let mut state = ConnectionState::Handshaking;
    let mut username = String::new();
    let mut outstanding_keep_alive: Option<i64> = None;

    loop {
        let frame = match read_frame_from(&mut stream, DEFAULT_MAX_PACKET_BYTES) {
            Ok(frame) => frame,
            Err(_) => return, // EOF / timeout / malformed: closed without panic
        };
        let accepted = handle_frame(
            &mut stream,
            &shared,
            &frame,
            &mut state,
            &mut username,
            &mut outstanding_keep_alive,
        );
        if !accepted {
            reject(&shared);
            return;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_frame(
    stream: &mut TcpStream,
    shared: &Arc<Mutex<SharedState>>,
    frame: &RawFrame,
    state: &mut ConnectionState,
    username: &mut String,
    outstanding_keep_alive: &mut Option<i64>,
) -> bool {
    match *state {
        ConnectionState::Handshaking => {
            if frame.packet_id != Handshake::ID {
                return false;
            }
            let Ok(handshake) = Handshake::decode(&frame.payload) else {
                return false;
            };
            match handshake.next_state {
                1 => *state = ConnectionState::Status,
                2 => *state = ConnectionState::Login,
                _ => return false,
            }
            true
        }
        ConnectionState::Status => match frame.packet_id {
            x if x == StatusRequest::ID => {
                StatusRequest::decode(&frame.payload).is_ok()
                    && send_packet(
                        stream,
                        &StatusResponse {
                            json: status_json(),
                        },
                    )
                    .is_ok()
            }
            x if x == PingRequest::ID => {
                let Ok(ping) = PingRequest::decode(&frame.payload) else {
                    return false;
                };
                send_packet(
                    stream,
                    &PongResponse {
                        payload: ping.payload,
                    },
                )
                .is_ok()
            }
            _ => false,
        },
        ConnectionState::Login => match frame.packet_id {
            x if x == LoginStart::ID => {
                let Ok(start) = LoginStart::decode(&frame.payload) else {
                    return false;
                };
                *username = start.name.clone();
                if let Ok(mut shared_state) = shared.lock() {
                    shared_state.last_username = start.name.clone();
                    shared_state.players.insert(
                        start.name.clone(),
                        PlayerRecord {
                            uuid: start.uuid,
                            entity_id: 0,
                            position: (0.0, 0.0, 0.0),
                            on_ground: false,
                            keep_alive_acked: false,
                            last_keep_alive_id: 0,
                            blocks: HashMap::new(),
                        },
                    );
                }
                send_packet(
                    stream,
                    &LoginSuccess {
                        uuid: start.uuid,
                        username: start.name,
                    },
                )
                .is_ok()
            }
            x if x == LoginAcknowledged::ID => {
                if LoginAcknowledged::decode(&frame.payload).is_err() {
                    return false;
                }
                *state = ConnectionState::Configuration;
                true
            }
            _ => false,
        },
        ConnectionState::Configuration => match frame.packet_id {
            x if x == ClientInformation::ID => {
                if ClientInformation::decode(&frame.payload).is_err() {
                    return false;
                }
                send_packet(stream, &FinishConfiguration).is_ok()
            }
            x if x == AcknowledgeFinishConfiguration::ID => {
                if AcknowledgeFinishConfiguration::decode(&frame.payload).is_err() {
                    return false;
                }
                let entity_id = {
                    let Ok(mut shared_state) = shared.lock() else {
                        return false;
                    };
                    let entity_id = shared_state.next_entity_id;
                    shared_state.next_entity_id += 1;
                    if let Some(record) = shared_state.players.get_mut(username.as_str()) {
                        record.entity_id = entity_id;
                    }
                    entity_id
                };
                *state = ConnectionState::Play;
                *outstanding_keep_alive = Some(LOOPBACK_KEEP_ALIVE_ID);
                send_packet(
                    stream,
                    &PlayLogin {
                        entity_id,
                        hardcore: false,
                        dimension_name: "minecraft:overworld".to_owned(),
                        max_players: 20,
                        view_distance: 10,
                        simulation_distance: 10,
                    },
                )
                .is_ok()
                    && send_packet(
                        stream,
                        &KeepAliveClientbound {
                            id: LOOPBACK_KEEP_ALIVE_ID,
                        },
                    )
                    .is_ok()
            }
            _ => false,
        },
        ConnectionState::Play => match frame.packet_id {
            x if x == KeepAliveServerbound::ID => {
                let Ok(reply) = KeepAliveServerbound::decode(&frame.payload) else {
                    return false;
                };
                if *outstanding_keep_alive != Some(reply.id) {
                    return false;
                }
                if let Ok(mut shared_state) = shared.lock()
                    && let Some(record) = shared_state.players.get_mut(username.as_str())
                {
                    record.keep_alive_acked = true;
                    record.last_keep_alive_id = reply.id;
                }
                true
            }
            x if x == SetPlayerPosition::ID => {
                let Ok(move_packet) = SetPlayerPosition::decode(&frame.payload) else {
                    return false;
                };
                if let Ok(mut shared_state) = shared.lock()
                    && let Some(record) = shared_state.players.get_mut(username.as_str())
                {
                    record.position = (move_packet.x, move_packet.y, move_packet.z);
                    record.on_ground = move_packet.on_ground;
                }
                true
            }
            x if x == SetBlockAction::ID => {
                let Ok(action) = SetBlockAction::decode(&frame.payload) else {
                    return false;
                };
                if let Ok(mut shared_state) = shared.lock()
                    && let Some(record) = shared_state.players.get_mut(username.as_str())
                {
                    record.blocks.insert(action.pos, action.block_state_id);
                }
                send_packet(
                    stream,
                    &BlockUpdate {
                        pos: action.pos,
                        block_state_id: action.block_state_id,
                    },
                )
                .is_ok()
            }
            _ => false,
        },
    }
}

/// Mini state server for loopback wire tests. Binds `127.0.0.1:0` and
/// serves connections on background threads until dropped.
pub struct LoopbackServer {
    addr: SocketAddr,
    shutdown: Arc<AtomicBool>,
    accept_thread: Option<std::thread::JoinHandle<()>>,
    shared: Arc<Mutex<SharedState>>,
}

impl LoopbackServer {
    /// Binds an ephemeral loopback port and starts accepting connections.
    pub fn start() -> Result<Self, ProtoError> {
        let listener =
            TcpListener::bind("127.0.0.1:0").map_err(|_| ProtoError::Io)?;
        let addr = listener.local_addr().map_err(|_| ProtoError::Io)?;
        let shared = Arc::new(Mutex::new(SharedState::new()));
        let shutdown = Arc::new(AtomicBool::new(false));
        let thread_shared = Arc::clone(&shared);
        let thread_shutdown = Arc::clone(&shutdown);
        let accept_thread = std::thread::spawn(move || {
            while !thread_shutdown.load(Ordering::SeqCst) {
                let Ok((stream, _)) = listener.accept() else {
                    break;
                };
                if thread_shutdown.load(Ordering::SeqCst) {
                    break;
                }
                let conn_shared = Arc::clone(&thread_shared);
                std::thread::spawn(move || handle_connection(stream, conn_shared));
            }
        });
        Ok(Self {
            addr,
            shutdown,
            accept_thread: Some(accept_thread),
            shared,
        })
    }

    /// The address clients should connect to.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// The ephemeral port clients should connect to.
    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    /// Snapshot of the most recently logged-in player's state, if any.
    pub fn snapshot(&self) -> Option<PlayerSnapshot> {
        self.shared.lock().ok().and_then(|state| state.snapshot())
    }

    /// How many malformed or wrong-state packets have been rejected.
    pub fn rejected_count(&self) -> usize {
        self.shared
            .lock()
            .map(|state| state.rejected)
            .unwrap_or_default()
    }

    /// Stops accepting and joins the accept thread.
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
            eprintln!("loopback accept thread panicked during shutdown");
        }
    }
}

impl Drop for LoopbackServer {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Headless wire client driving a [`LoopbackServer`] over real TCP.
pub struct HeadlessClient {
    stream: TcpStream,
    closed: bool,
}

impl HeadlessClient {
    /// Connects to a loopback server address with 2s read/write timeouts.
    pub fn connect(addr: SocketAddr) -> Result<Self, ProtoError> {
        let stream = TcpStream::connect(addr).map_err(|_| ProtoError::Io)?;
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .map_err(|_| ProtoError::Io)?;
        stream
            .set_write_timeout(Some(Duration::from_secs(2)))
            .map_err(|_| ProtoError::Io)?;
        if stream.set_nodelay(true).is_err() {
            return Err(ProtoError::Io);
        }
        Ok(Self {
            stream,
            closed: false,
        })
    }

    /// Connects to `127.0.0.1:<port>`.
    pub fn connect_port(port: u16) -> Result<Self, ProtoError> {
        Self::connect(SocketAddr::from(([127, 0, 0, 1], port)))
    }

    /// Sends one framed packet by id.
    pub fn send_packet<P: Packet>(&mut self, packet: &P) -> Result<(), ProtoError> {
        send_packet(&mut self.stream, packet)
    }

    /// Reads one framed packet (raw).
    pub fn read_packet(&mut self) -> Result<RawFrame, ProtoError> {
        read_frame_from(&mut self.stream, DEFAULT_MAX_PACKET_BYTES)
    }

    /// Reads the next frame and requires it to be packet `P`.
    pub fn read_typed<P: Packet>(&mut self) -> Result<P, ProtoError> {
        let frame = self.read_packet()?;
        if frame.packet_id != P::ID {
            return Err(ProtoError::InvalidState);
        }
        P::decode(&frame.payload)
    }

    fn handshake(&mut self, next_state: i32) -> Result<(), ProtoError> {
        self.send_packet(&Handshake {
            protocol_version: ProtocolVersion::V1_21_1.get(),
            server_addr: "127.0.0.1".to_owned(),
            server_port: 25565,
            next_state,
        })
    }

    /// Full status exchange: handshake -> request -> JSON -> ping -> pong.
    pub fn status_ping(&mut self, payload: i64) -> Result<StatusPingResult, ProtoError> {
        self.handshake(1)?;
        self.send_packet(&StatusRequest)?;
        let status = self.read_typed::<StatusResponse>()?;
        self.send_packet(&PingRequest { payload })?;
        let pong = self.read_typed::<PongResponse>()?;
        if pong.payload != payload {
            return Err(ProtoError::InvalidData);
        }
        Ok(StatusPingResult {
            json: status.json,
            pong_payload: pong.payload,
        })
    }

    /// Full login session: handshake -> LoginStart -> LoginSuccess ->
    /// LoginAck -> ClientInformation -> FinishConfiguration ->
    /// AckFinishConfiguration -> PlayLogin. Returns the PlayLogin.
    pub fn connect_play(
        &mut self,
        username: &str,
        uuid: [u8; 16],
        client_info: ClientInformation,
    ) -> Result<PlayLogin, ProtoError> {
        self.handshake(2)?;
        self.send_packet(&LoginStart {
            name: username.to_owned(),
            uuid,
        })?;
        let success = self.read_typed::<LoginSuccess>()?;
        if success.uuid != uuid || success.username != username {
            return Err(ProtoError::InvalidData);
        }
        self.send_packet(&LoginAcknowledged)?;
        self.send_packet(&client_info)?;
        let _finish = self.read_typed::<FinishConfiguration>()?;
        self.send_packet(&AcknowledgeFinishConfiguration)?;
        self.read_typed::<PlayLogin>()
    }

    /// Sends a SetPlayerPosition (Play) packet.
    pub fn move_to(
        &mut self,
        x: f64,
        y: f64,
        z: f64,
        on_ground: bool,
    ) -> Result<(), ProtoError> {
        self.send_packet(&SetPlayerPosition {
            x,
            y,
            z,
            on_ground,
        })
    }

    /// Asks the server to set a block state (SetBlockAction).
    pub fn request_block_update(
        &mut self,
        pos: BlockPos,
        state_id: i32,
    ) -> Result<(), ProtoError> {
        self.send_packet(&SetBlockAction {
            pos,
            block_state_id: state_id,
        })
    }

    /// Reads the next packet, requiring a BlockUpdate.
    pub fn expect_block_update(&mut self) -> Result<BlockUpdate, ProtoError> {
        self.read_typed::<BlockUpdate>()
    }

    /// Reads the server's KeepAlive, echoes it back, returns its id.
    pub fn expect_keep_alive_and_reply(&mut self) -> Result<i64, ProtoError> {
        let keep_alive = self.read_typed::<KeepAliveClientbound>()?;
        self.send_packet(&KeepAliveServerbound {
            id: keep_alive.id,
        })?;
        Ok(keep_alive.id)
    }

    /// Cleanly closes the connection.
    pub fn disconnect(&mut self) {
        if !self.closed {
            self.closed = true;
            if self.stream.shutdown(Shutdown::Both).is_err() {
                eprintln!("loopback client shutdown failed; socket will close on drop");
            }
        }
    }
}

impl Drop for HeadlessClient {
    fn drop(&mut self) {
        self.disconnect();
    }
}
