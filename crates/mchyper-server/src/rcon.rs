//! Pure-Rust, zero-dependency, fail-closed Source RCON TCP admin server and client.
//!
//! Implements little-endian Source RCON packet framing
//! (`[i32 length][i32 request_id][i32 packet_type][payload][0x00][0x00]`) with
//! bounded frame lengths (`<= 64 KiB`), constant-time password verification,
//! fail-closed unauthenticated command rejection (`request_id == -1`), clean
//! thread-joined shutdown, and a built-in [`RconServer::start_attached_to_vanilla`]
//! adapter for live [`VanillaSessionServer`] telemetry and administration.

use std::collections::BTreeMap;
use std::hint::black_box;
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::vanilla_session::VanillaSessionServer;

/// Minimum valid Source RCON packet length (`request_id` + `packet_type` + two `0x00` terminators).
pub const MIN_RCON_PACKET_BYTES: usize = 10;

/// Maximum allowed Source RCON packet length (`64 KiB`), enforced fail-closed to prevent DoS/OOM.
pub const MAX_RCON_PACKET_BYTES: usize = 64 * 1024;

/// Source RCON packet type for command output (`SERVERDATA_RESPONSE_VALUE`).
pub const SERVERDATA_RESPONSE_VALUE: i32 = 0;

/// Source RCON packet type for executing a server command (`SERVERDATA_EXECCOMMAND`).
pub const SERVERDATA_EXECCOMMAND: i32 = 2;

/// Source RCON packet type for authentication reply (`SERVERDATA_AUTH_RESPONSE`).
pub const SERVERDATA_AUTH_RESPONSE: i32 = 2;

/// Source RCON packet type for authentication request (`SERVERDATA_AUTH`).
pub const SERVERDATA_AUTH: i32 = 3;

const CLIENT_PEEK_TIMEOUT: Duration = Duration::from_millis(20);
const IO_TIMEOUT: Duration = Duration::from_secs(5);
const WAKE_CONNECT_TIMEOUT: Duration = Duration::from_millis(25);

/// Decoded Source RCON packet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RconPacket {
    /// Client-chosen correlation identifier (`-1` signals auth failure or rejection).
    pub request_id: i32,
    /// Source RCON packet type (`SERVERDATA_AUTH`, `SERVERDATA_EXECCOMMAND`, etc.).
    pub packet_type: i32,
    /// UTF-8 command or response body without trailing NUL terminators.
    pub payload: String,
}

/// Configuration for [`RconServer::start`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RconConfig {
    /// TCP bind address, e.g. `"127.0.0.1:0"` or `"127.0.0.1:25575"`.
    pub bind_addr: String,
    /// Shared secret required by `SERVERDATA_AUTH`. Empty passwords are rejected.
    pub password: String,
}

/// Compares two byte slices in constant time without short-circuiting on mismatches.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let mut diff = a.len() ^ b.len();
    let max_len = a.len().max(b.len());
    for i in 0..max_len {
        let ba = a.get(i).copied().unwrap_or(0);
        let bb = b.get(i).copied().unwrap_or(0);
        diff |= usize::from(black_box(ba ^ bb));
    }
    black_box(diff) == 0
}

/// Encodes an [`RconPacket`] into strict little-endian Source RCON wire bytes.
pub fn encode_rcon_packet(packet: &RconPacket) -> io::Result<Vec<u8>> {
    if packet.payload.as_bytes().contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "RCON payload must not contain embedded NUL bytes",
        ));
    }
    let body_len = MIN_RCON_PACKET_BYTES
        .checked_add(packet.payload.len())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "RCON packet length overflow"))?;
    if body_len > MAX_RCON_PACKET_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("RCON packet length {body_len} exceeds max {MAX_RCON_PACKET_BYTES}"),
        ));
    }

    let mut out = Vec::with_capacity(4 + body_len);
    out.extend_from_slice(&(body_len as i32).to_le_bytes());
    out.extend_from_slice(&packet.request_id.to_le_bytes());
    out.extend_from_slice(&packet.packet_type.to_le_bytes());
    out.extend_from_slice(packet.payload.as_bytes());
    out.extend_from_slice(&[0u8, 0u8]);
    Ok(out)
}

/// Reads and validates one little-endian Source RCON packet from `reader`.
pub fn read_rcon_packet<R: Read>(reader: &mut R) -> io::Result<RconPacket> {
    let mut len_buf = [0u8; 4];
    reader.read_exact(&mut len_buf)?;
    let raw_len = i32::from_le_bytes(len_buf);
    if raw_len < MIN_RCON_PACKET_BYTES as i32 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("RCON packet length {raw_len} below minimum {MIN_RCON_PACKET_BYTES}"),
        ));
    }
    let body_len = raw_len as usize;
    if body_len > MAX_RCON_PACKET_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("RCON packet length {body_len} exceeds max {MAX_RCON_PACKET_BYTES}"),
        ));
    }

    let mut body = vec![0u8; body_len];
    reader.read_exact(&mut body)?;

    if body[body_len - 2] != 0 || body[body_len - 1] != 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "RCON packet missing trailing 0x00 0x00 terminators",
        ));
    }

    let request_id = i32::from_le_bytes([body[0], body[1], body[2], body[3]]);
    let packet_type = i32::from_le_bytes([body[4], body[5], body[6], body[7]]);
    let payload_bytes = &body[8..body_len - 2];
    if payload_bytes.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "RCON payload contains unexpected embedded NUL byte",
        ));
    }
    let payload = String::from_utf8(payload_bytes.to_vec())
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;

    Ok(RconPacket {
        request_id,
        packet_type,
        payload,
    })
}

/// Pure-Rust Source RCON TCP server with fail-closed framing and authentication.
pub struct RconServer {
    addr: SocketAddr,
    shutdown: Arc<AtomicBool>,
    commands_executed: Arc<AtomicU64>,
    auth_failures: Arc<AtomicU64>,
    active_streams: Arc<Mutex<BTreeMap<u64, TcpStream>>>,
    client_threads: Arc<Mutex<Vec<JoinHandle<()>>>>,
    accept_thread: Option<JoinHandle<()>>,
    stopped: bool,
}

impl RconServer {
    /// Starts a Source RCON TCP server with a custom command callback.
    ///
    /// Rejects empty passwords fail-closed with [`io::ErrorKind::InvalidInput`].
    pub fn start(
        config: RconConfig,
        handler: Arc<dyn Fn(&str) -> String + Send + Sync>,
    ) -> io::Result<Self> {
        if config.password.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "RCON password must not be empty",
            ));
        }

        let listener = TcpListener::bind(&config.bind_addr)?;
        let addr = listener.local_addr()?;
        let shutdown = Arc::new(AtomicBool::new(false));
        let commands_executed = Arc::new(AtomicU64::new(0));
        let auth_failures = Arc::new(AtomicU64::new(0));
        let active_streams = Arc::new(Mutex::new(BTreeMap::new()));
        let client_threads = Arc::new(Mutex::new(Vec::<JoinHandle<()>>::new()));
        let password = Arc::new(config.password);

        let accept_shutdown = Arc::clone(&shutdown);
        let accept_commands = Arc::clone(&commands_executed);
        let accept_failures = Arc::clone(&auth_failures);
        let accept_streams = Arc::clone(&active_streams);
        let accept_clients = Arc::clone(&client_threads);

        let accept_thread = thread::Builder::new()
            .name("mchyper-rcon-accept".to_string())
            .spawn(move || {
                let mut next_conn_id = 1u64;
                loop {
                    if accept_shutdown.load(Ordering::SeqCst) {
                        break;
                    }
                    match listener.accept() {
                        Ok((stream, _peer)) => {
                            if accept_shutdown.load(Ordering::SeqCst) {
                                drop(stream);
                                break;
                            }
                            let conn_id = next_conn_id;
                            next_conn_id = next_conn_id.saturating_add(1);

                            if let Ok(cloned) = stream.try_clone()
                                && let Ok(mut guard) = accept_streams.lock()
                            {
                                guard.insert(conn_id, cloned);
                            }

                            let c_shutdown = Arc::clone(&accept_shutdown);
                            let c_password = Arc::clone(&password);
                            let c_handler = Arc::clone(&handler);
                            let c_commands = Arc::clone(&accept_commands);
                            let c_failures = Arc::clone(&accept_failures);
                            let c_streams = Arc::clone(&accept_streams);

                            let spawned = thread::Builder::new()
                                .name(format!("mchyper-rcon-client-{conn_id}"))
                                .spawn(move || {
                                    handle_client(
                                        conn_id,
                                        stream,
                                        &c_shutdown,
                                        &c_password,
                                        &c_handler,
                                        &c_commands,
                                        &c_failures,
                                        &c_streams,
                                    );
                                });

                            match spawned {
                                Ok(handle) => {
                                    if let Ok(mut threads) = accept_clients.lock() {
                                        threads.retain(|h| !h.is_finished());
                                        threads.push(handle);
                                    }
                                }
                                Err(err) => {
                                    if let Ok(mut guard) = accept_streams.lock() {
                                        guard.remove(&conn_id);
                                    }
                                    eprintln!("rcon client thread spawn failed: {err}");
                                }
                            }
                        }
                        Err(err) => {
                            if accept_shutdown.load(Ordering::SeqCst) {
                                break;
                            }
                            if matches!(
                                err.kind(),
                                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                            ) {
                                continue;
                            }
                            eprintln!("rcon accept error: {err}");
                            break;
                        }
                    }
                }
            })?;

        Ok(Self {
            addr,
            shutdown,
            commands_executed,
            auth_failures,
            active_streams,
            client_threads,
            accept_thread: Some(accept_thread),
            stopped: false,
        })
    }

    /// Starts an [`RconServer`] attached to a live [`VanillaSessionServer`].
    ///
    /// Routes `/tps`, `/profiler`, `/spark`, `/mc-hyper`, `/status`, `/players`,
    /// and `/list` over live TCP using real server telemetry and player counts.
    pub fn start_attached_to_vanilla(
        bind_addr: impl Into<String>,
        password: impl Into<String>,
        server: Arc<VanillaSessionServer>,
    ) -> io::Result<Self> {
        let handler: Arc<dyn Fn(&str) -> String + Send + Sync> =
            Arc::new(move |cmd| route_vanilla_command(cmd, &server));
        Self::start(
            RconConfig {
                bind_addr: bind_addr.into(),
                password: password.into(),
            },
            handler,
        )
    }

    /// Local TCP address the RCON listener is bound to.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Total number of authenticated commands executed since startup.
    pub fn commands_executed(&self) -> u64 {
        self.commands_executed.load(Ordering::SeqCst)
    }

    /// Total number of failed authentication attempts since startup.
    pub fn auth_failures(&self) -> u64 {
        self.auth_failures.load(Ordering::SeqCst)
    }

    /// Stops accepting connections, closes active client sockets, and joins threads cleanly.
    pub fn stop(&mut self) {
        if self.stopped {
            return;
        }
        self.stopped = true;
        self.shutdown.store(true, Ordering::SeqCst);

        let wake_addr = wake_socket_addr(self.addr);
        if let Ok(wake) = TcpStream::connect_timeout(&wake_addr, WAKE_CONNECT_TIMEOUT) {
            drop(wake);
        }

        shutdown_active_streams(&self.active_streams);

        if let Some(thread) = self.accept_thread.take()
            && thread.join().is_err()
        {
            eprintln!("rcon accept thread panicked during shutdown");
        }

        shutdown_active_streams(&self.active_streams);

        if let Ok(mut guard) = self.client_threads.lock() {
            for handle in guard.drain(..) {
                if handle.join().is_err() {
                    eprintln!("rcon client thread panicked during shutdown");
                }
            }
        }
    }
}

impl Drop for RconServer {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Minimal pure-Rust Source RCON TCP client for deterministic E2E tests and admin tools.
pub struct RconClient {
    stream: TcpStream,
    next_request_id: i32,
    authenticated: bool,
}

impl RconClient {
    /// Connects to a listening Source RCON TCP server.
    pub fn connect(addr: SocketAddr) -> io::Result<Self> {
        let stream = TcpStream::connect_timeout(&addr, IO_TIMEOUT)?;
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(IO_TIMEOUT))?;
        stream.set_write_timeout(Some(IO_TIMEOUT))?;
        Ok(Self {
            stream,
            next_request_id: 1,
            authenticated: false,
        })
    }

    /// Authenticates against the server using `SERVERDATA_AUTH`.
    ///
    /// Returns `Ok(true)` when accepted, `Ok(false)` when rejected (`request_id == -1`).
    pub fn authenticate(&mut self, password: &str) -> io::Result<bool> {
        let req_id = self.alloc_request_id();
        let pkt = RconPacket {
            request_id: req_id,
            packet_type: SERVERDATA_AUTH,
            payload: password.to_owned(),
        };
        let encoded = encode_rcon_packet(&pkt)?;
        self.stream.write_all(&encoded)?;
        self.stream.flush()?;

        // Standard Source RCON may emit an empty SERVERDATA_RESPONSE_VALUE before SERVERDATA_AUTH_RESPONSE.
        for _ in 0..2 {
            let resp = read_rcon_packet(&mut self.stream)?;
            if resp.packet_type == SERVERDATA_AUTH_RESPONSE {
                let ok = resp.request_id == req_id && resp.request_id != -1;
                self.authenticated = ok;
                return Ok(ok);
            }
            if resp.packet_type == SERVERDATA_RESPONSE_VALUE && resp.request_id == req_id {
                continue;
            }
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("unexpected packet type {} during RCON auth", resp.packet_type),
            ));
        }

        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "missing SERVERDATA_AUTH_RESPONSE from RCON server",
        ))
    }

    /// Executes one command over RCON (`SERVERDATA_EXECCOMMAND`) and returns the payload.
    ///
    /// Returns [`io::ErrorKind::PermissionDenied`] if the server rejects the command
    /// with `request_id == -1` (e.g. when unauthenticated).
    pub fn command(&mut self, cmd: &str) -> io::Result<String> {
        let req_id = self.alloc_request_id();
        let pkt = RconPacket {
            request_id: req_id,
            packet_type: SERVERDATA_EXECCOMMAND,
            payload: cmd.to_owned(),
        };
        let encoded = encode_rcon_packet(&pkt)?;
        self.stream.write_all(&encoded)?;
        self.stream.flush()?;

        let resp = read_rcon_packet(&mut self.stream)?;
        if resp.request_id == -1 {
            let msg = if resp.payload.is_empty() {
                "RCON command rejected (unauthenticated or unauthorized)".to_string()
            } else {
                resp.payload
            };
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, msg));
        }
        if resp.request_id != req_id {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "RCON response request_id mismatch: expected {req_id}, got {}",
                    resp.request_id
                ),
            ));
        }
        Ok(resp.payload)
    }

    /// Whether the most recent [`RconClient::authenticate`] succeeded.
    pub fn is_authenticated(&self) -> bool {
        self.authenticated
    }

    fn alloc_request_id(&mut self) -> i32 {
        let id = self.next_request_id;
        self.next_request_id = if self.next_request_id == i32::MAX {
            1
        } else {
            self.next_request_id + 1
        };
        id
    }
}

fn wake_socket_addr(addr: SocketAddr) -> SocketAddr {
    match addr.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => {
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), addr.port())
        }
        IpAddr::V6(ip) if ip.is_unspecified() => {
            SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), addr.port())
        }
        _ => addr,
    }
}

fn shutdown_active_streams(active_streams: &Arc<Mutex<BTreeMap<u64, TcpStream>>>) {
    if let Ok(guard) = active_streams.lock() {
        for stream in guard.values() {
            if let Err(err) = stream.shutdown(Shutdown::Both)
                && err.kind() != io::ErrorKind::NotConnected
            {
                // Best-effort wakeup on close; client threads check `shutdown`.
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_client(
    conn_id: u64,
    mut stream: TcpStream,
    shutdown: &AtomicBool,
    expected_password: &str,
    handler: &Arc<dyn Fn(&str) -> String + Send + Sync>,
    commands_executed: &AtomicU64,
    auth_failures: &AtomicU64,
    active_streams: &Arc<Mutex<BTreeMap<u64, TcpStream>>>,
) {
    if stream.set_nodelay(true).is_err() || stream.set_write_timeout(Some(IO_TIMEOUT)).is_err() {
        remove_stream(active_streams, conn_id);
        return;
    }

    let mut authenticated = false;
    let mut peek_buf = [0u8; 1];

    while !shutdown.load(Ordering::SeqCst) {
        if stream.set_read_timeout(Some(CLIENT_PEEK_TIMEOUT)).is_err() {
            break;
        }
        match stream.peek(&mut peek_buf) {
            Ok(0) => break,
            Ok(_) => {}
            Err(err)
                if matches!(
                    err.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) =>
            {
                continue;
            }
            Err(_) => break,
        }

        if stream.set_read_timeout(Some(IO_TIMEOUT)).is_err() {
            break;
        }
        let packet = match read_rcon_packet(&mut stream) {
            Ok(pkt) => pkt,
            Err(_) => break,
        };

        match packet.packet_type {
            SERVERDATA_AUTH => {
                let password_ok = packet.request_id != -1
                    && constant_time_eq(packet.payload.as_bytes(), expected_password.as_bytes());
                let reply_id = if password_ok {
                    authenticated = true;
                    packet.request_id
                } else {
                    authenticated = false;
                    auth_failures.fetch_add(1, Ordering::SeqCst);
                    -1
                };
                if !send_rcon_packet(
                    &mut stream,
                    &RconPacket {
                        request_id: reply_id,
                        packet_type: SERVERDATA_AUTH_RESPONSE,
                        payload: String::new(),
                    },
                ) {
                    break;
                }
            }
            SERVERDATA_EXECCOMMAND => {
                if !authenticated {
                    if !send_rcon_packet(
                        &mut stream,
                        &RconPacket {
                            request_id: -1,
                            packet_type: SERVERDATA_RESPONSE_VALUE,
                            payload: "authentication required".to_string(),
                        },
                    ) {
                        break;
                    }
                    continue;
                }

                let raw_reply = handler(&packet.payload);
                commands_executed.fetch_add(1, Ordering::SeqCst);
                let safe_reply = sanitize_response_payload(&raw_reply);
                if !send_rcon_packet(
                    &mut stream,
                    &RconPacket {
                        request_id: packet.request_id,
                        packet_type: SERVERDATA_RESPONSE_VALUE,
                        payload: safe_reply,
                    },
                ) {
                    break;
                }
            }
            _ => {
                if !send_rcon_packet(
                    &mut stream,
                    &RconPacket {
                        request_id: -1,
                        packet_type: SERVERDATA_RESPONSE_VALUE,
                        payload: "unsupported RCON packet type".to_string(),
                    },
                ) {
                    break;
                }
                break;
            }
        }
    }

    remove_stream(active_streams, conn_id);
}

fn remove_stream(active_streams: &Arc<Mutex<BTreeMap<u64, TcpStream>>>, conn_id: u64) {
    if let Ok(mut guard) = active_streams.lock() {
        guard.remove(&conn_id);
    }
}

fn send_rcon_packet(stream: &mut TcpStream, packet: &RconPacket) -> bool {
    let Ok(bytes) = encode_rcon_packet(packet) else {
        return false;
    };
    stream.write_all(&bytes).is_ok() && stream.flush().is_ok()
}

fn sanitize_response_payload(raw: &str) -> String {
    let max_payload_bytes = MAX_RCON_PACKET_BYTES - MIN_RCON_PACKET_BYTES;
    let cleaned = if raw.as_bytes().contains(&0) {
        raw.replace('\0', "")
    } else {
        raw.to_owned()
    };
    if cleaned.len() <= max_payload_bytes {
        return cleaned;
    }
    let mut end = max_payload_bytes;
    while !cleaned.is_char_boundary(end) {
        end = end.saturating_sub(1);
    }
    cleaned[..end].to_string()
}

fn route_vanilla_command(cmd: &str, server: &VanillaSessionServer) -> String {
    let token = cmd
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim_start_matches('/')
        .to_ascii_lowercase();

    match token.as_str() {
        "tps" => {
            let snap = server.telemetry_snapshot(1);
            let live_ticks = server.live_ticks_executed();
            format!(
                "MC Hyper /tps: TPS={:.2} MSPT mean={:.2}ms p50={:.2}ms p95={:.2}ms max={:.2}ms | ticks={} live_ticks={}",
                snap.tps,
                snap.mean_mspt,
                snap.p50_mspt,
                snap.p95_mspt,
                snap.max_mspt,
                snap.window_ticks,
                live_ticks,
            )
        }
        "profiler" | "spark" => {
            let snap = server.telemetry_snapshot(3);
            let live_ticks = server.live_ticks_executed();
            let top_chunks = if snap.top_hotspots.is_empty() {
                "none".to_string()
            } else {
                snap.top_hotspots
                    .iter()
                    .map(|c| {
                        format!(
                            "({},{}) {}us (e={},be={})",
                            c.chunk.x, c.chunk.z, c.total_us, c.entity_count, c.block_entity_count
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            format!(
                "MC Hyper profiler: tps={:.2} p50={:.2}ms p95={:.2}ms subsystems(islands={}us mods={}us net={}us save={}us) top_chunks=[{}] ticks={} live_ticks={}",
                snap.tps,
                snap.p50_mspt,
                snap.p95_mspt,
                snap.subsystem_avg_us.world_islands_us,
                snap.subsystem_avg_us.native_mods_us,
                snap.subsystem_avg_us.network_us,
                snap.subsystem_avg_us.save_flush_us,
                top_chunks,
                snap.window_ticks,
                live_ticks,
            )
        }
        "mc-hyper" => "[MC Hyper] /mc-hyper: pure-Rust zero-JVM Minecraft 1.21.1".to_string(),
        "status" => {
            let snap = server.telemetry_snapshot(1);
            format!(
                "MC Hyper status: addr={} players={}/{} tps={:.2} ticks={} live_ticks={} block_changes={}",
                server.addr(),
                server.online_players(),
                server.config().max_players,
                snap.tps,
                snap.window_ticks,
                server.live_ticks_executed(),
                server.block_changes(),
            )
        }
        "players" | "list" => format!(
            "There are {} of a max of {} players online",
            server.online_players(),
            server.config().max_players,
        ),
        _ => format!("command received: {cmd}"),
    }
}
