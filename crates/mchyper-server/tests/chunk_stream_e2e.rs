//! Real compressed chunk-streaming proofs over live TCP: a synthetic
//! `.mca` world and the production Vanilla 1.21.1 world are decoded by
//! `WorldStore`, sent as `ChunkDataPacket`s after threshold compression
//! is negotiated, and measured on the wire by a counting TCP reader.

use std::collections::HashSet;
use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use mchyper_core::{BlockPos, ChunkPos};
use mchyper_proto::codec::{
    DEFAULT_MAX_PACKET_BYTES, encode_compressed_frame, encode_frame, read_compressed_frame_from,
    read_frame_from,
};
use mchyper_proto::packets::{
    AcknowledgeFinishConfiguration, ChunkDataPacket, ClientInformation, FinishConfiguration,
    Handshake, KeepAliveClientbound, KeepAliveServerbound, LoginAcknowledged, LoginStart,
    LoginSuccess, Packet, PlayDisconnect, PlayLogin, ProtocolVersion, SetCenterChunk,
    SetCompression, SynchronizePlayerPosition,
};
use mchyper_server::server::{HyperServer, KEEP_ALIVE_ID, ServerConfig, StreamConfig};
use mchyper_server::world_store::WorldStore;
use mchyper_world::SECTION_VOLUME;
use mchyper_world::mca::{COMPRESSION_ZLIB, RegionChunk, RegionFile};
use mchyper_world::nbt::{NbtCompound, NbtList, NbtRoot, NbtTag};
use mchyper_world::palette::pack_section_indices;

const VANILLA_REGION_DIR: &str =
    concat!(env!("HOME"), "/.mmt/mc-hyper/worlds/vanilla-1.21.1-8ba0ab394f/world/region");
const THRESHOLD: i32 = 256;

/// TCP reader counting every byte pulled off the socket, so compressed
/// wire bytes are measured from the real connection, not recomputed.
struct CountingReader {
    inner: TcpStream,
    bytes: usize,
}

impl Read for CountingReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.bytes += n;
        Ok(n)
    }
}

struct StreamingClient {
    writer: TcpStream,
    reader: CountingReader,
    threshold: i32,
}

impl StreamingClient {
    fn connect(addr: SocketAddr) -> Self {
        let writer = TcpStream::connect(addr).expect("connect streaming client");
        writer
            .set_read_timeout(Some(Duration::from_secs(15)))
            .expect("read timeout");
        writer
            .set_write_timeout(Some(Duration::from_secs(15)))
            .expect("write timeout");
        writer.set_nodelay(true).expect("nodelay");
        let reader = CountingReader {
            inner: writer.try_clone().expect("clone socket for reader"),
            bytes: 0,
        };
        Self {
            writer,
            reader,
            threshold: -1,
        }
    }

    fn send_plain<P: Packet>(&mut self, packet: &P) {
        let frame = encode_frame(P::ID, &packet.encode());
        self.writer.write_all(&frame).expect("send plain packet");
        self.writer.flush().expect("flush plain packet");
    }

    fn send_compressed<P: Packet>(&mut self, packet: &P) {
        let frame = encode_compressed_frame(P::ID, &packet.encode(), self.threshold)
            .expect("encode compressed packet");
        self.writer
            .write_all(&frame)
            .expect("send compressed packet");
        self.writer.flush().expect("flush compressed packet");
    }

    fn read_plain(&mut self) -> (i32, Vec<u8>) {
        let frame = read_frame_from(&mut self.reader, DEFAULT_MAX_PACKET_BYTES)
            .expect("read plain frame");
        (frame.packet_id, frame.payload)
    }

    fn read_compressed(&mut self) -> (i32, Vec<u8>) {
        let frame =
            read_compressed_frame_from(&mut self.reader, self.threshold, DEFAULT_MAX_PACKET_BYTES)
                .expect("read compressed frame");
        (frame.packet_id, frame.payload)
    }
}

struct StreamingOutcome {
    center: ChunkPos,
    positions: Vec<ChunkPos>,
    chunks_received: usize,
    raw_section_bytes: usize,
    chunk_wire_bytes: usize,
    wire_total_bytes: usize,
    keep_alive_id: i64,
    elapsed_ms: u128,
}

/// Drives one full compressed login -> config -> play session and
/// collects the streamed chunks up to (and answering) the keep-alive.
fn run_streaming_client(
    server: &HyperServer,
    username: &str,
    uuid: [u8; 16],
) -> StreamingOutcome {
    let started = Instant::now();
    let addr = server.addr();
    let mut client = StreamingClient::connect(addr);

    client.send_plain(&Handshake {
        protocol_version: ProtocolVersion::V1_21_1.get(),
        server_addr: "127.0.0.1".to_owned(),
        server_port: addr.port(),
        next_state: 2,
    });
    client.send_plain(&LoginStart {
        name: username.to_owned(),
        uuid,
    });

    // SetCompression arrives plain; switch framing right after it.
    let (id, payload) = client.read_plain();
    assert_eq!(id, SetCompression::ID, "first login packet must be SetCompression");
    let compression = SetCompression::decode(&payload).expect("decode SetCompression");
    assert_eq!(compression.threshold, THRESHOLD);
    client.threshold = compression.threshold;
    client.reader.bytes = 0;

    let (id, payload) = client.read_compressed();
    assert_eq!(id, LoginSuccess::ID);
    let success = LoginSuccess::decode(&payload).expect("decode LoginSuccess");
    assert_eq!(success.username, username);
    assert_eq!(success.uuid, uuid);

    client.send_compressed(&LoginAcknowledged);
    client.send_compressed(&ClientInformation {
        locale: "en_US".to_string(),
        view_distance: 10,
        chat_mode: 0,
        chat_colors: true,
        skin_parts: 0x7F,
        main_hand: 1,
    });

    let (id, payload) = client.read_compressed();
    assert_eq!(id, FinishConfiguration::ID);
    let finish = FinishConfiguration::decode(&payload).expect("decode FinishConfiguration");
    assert_eq!(finish, FinishConfiguration);

    client.send_compressed(&AcknowledgeFinishConfiguration);

    let mut center: Option<ChunkPos> = None;
    let mut packets: Vec<ChunkDataPacket> = Vec::new();
    let mut saw_play_login = false;
    let mut saw_sync = false;
    let keep_alive_id: i64;
    loop {
        let (id, payload) = client.read_compressed();
        if id == PlayLogin::ID {
            let login = PlayLogin::decode(&payload).expect("decode PlayLogin");
            assert_ne!(login.entity_id, 0);
            saw_play_login = true;
        } else if id == SetCenterChunk::ID {
            let center_pkt = SetCenterChunk::decode(&payload).expect("decode SetCenterChunk");
            center = Some(ChunkPos::new(center_pkt.chunk_x, center_pkt.chunk_z));
        } else if id == ChunkDataPacket::ID {
            assert!(center.is_some(), "chunks must follow SetCenterChunk");
            assert!(!saw_sync, "chunks must precede SynchronizePlayerPosition");
            let packet = ChunkDataPacket::decode(&payload).expect("decode ChunkDataPacket");
            assert!(
                !packet.section_data.is_empty(),
                "chunk ({},{}) section_data must be non-empty",
                packet.chunk_x,
                packet.chunk_z
            );
            packets.push(packet);
        } else if id == SynchronizePlayerPosition::ID {
            let sync =
                SynchronizePlayerPosition::decode(&payload).expect("decode SynchronizePlayerPosition");
            assert_eq!((sync.x, sync.y, sync.z), (0.0, 64.0, 0.0));
            assert_eq!((sync.yaw, sync.pitch, sync.flags, sync.teleport_id), (0.0, 0.0, 0, 1));
            saw_sync = true;
        } else if id == KeepAliveClientbound::ID {
            let keep_alive =
                KeepAliveClientbound::decode(&payload).expect("decode KeepAliveClientbound");
            keep_alive_id = keep_alive.id;
            client.send_compressed(&KeepAliveServerbound { id: keep_alive.id });
            break;
        } else {
            panic!("unexpected packet id {id:#04X} during streaming burst");
        }
    }

    let wire_total_bytes = client.reader.bytes;
    let raw_section_bytes: usize = packets.iter().map(|p| p.section_data.len()).sum();
    let chunk_wire_bytes: usize = packets
        .iter()
        .map(|p| {
            encode_compressed_frame(ChunkDataPacket::ID, &p.encode(), client.threshold)
                .expect("re-encode chunk frame")
                .len()
        })
        .sum();
    let elapsed_ms = started.elapsed().as_millis();

    client.send_compressed(&PlayDisconnect {
        reason: "streaming proof done".to_string(),
    });
    client
        .writer
        .shutdown(Shutdown::Both)
        .expect("shutdown streaming client socket");

    assert!(saw_play_login, "PlayLogin must be received");
    assert!(saw_sync, "SynchronizePlayerPosition must be received");
    assert_ne!(keep_alive_id, 0, "keep-alive must be answered");

    // Server despawns the player after the clean disconnect.
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if server.player_snapshot(username).is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        server.player_snapshot(username).is_none(),
        "player must despawn after PlayDisconnect"
    );

    StreamingOutcome {
        center: center.expect("SetCenterChunk must be received"),
        positions: packets
            .iter()
            .map(|p| ChunkPos::new(p.chunk_x, p.chunk_z))
            .collect(),
        chunks_received: packets.len(),
        raw_section_bytes,
        chunk_wire_bytes,
        wire_total_bytes,
        keep_alive_id,
        elapsed_ms,
    }
}

fn wait_until<F>(what: &str, mut condition: F)
where
    F: FnMut() -> bool,
{
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if condition() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for {what}");
}

fn palette_entry(name: &str) -> NbtTag {
    NbtTag::Compound(NbtCompound::from_entries(vec![(
        "Name".to_string(),
        NbtTag::String(name.to_string()),
    )]))
}

fn section_nbt(y: i8, names: &[&str], data: Option<Vec<i64>>) -> NbtTag {
    let mut block_states = NbtCompound::new();
    block_states.insert(
        "palette",
        NbtTag::List(NbtList::new(
            10,
            names.iter().map(|name| palette_entry(name)).collect(),
        )),
    );
    if let Some(data) = data {
        block_states.insert("data", NbtTag::LongArray(data));
    }
    let mut section = NbtCompound::new();
    section.insert("Y", NbtTag::Byte(y));
    section.insert("block_states", NbtTag::Compound(block_states));
    NbtTag::Compound(section)
}

fn patterned_indices(palette_len: u16) -> [u16; SECTION_VOLUME] {
    let len = usize::from(palette_len.max(1));
    let mut indices = [0u16; SECTION_VOLUME];
    for (position, slot) in indices.iter_mut().enumerate() {
        *slot = u16::try_from((position * 37 + 11) % len).unwrap_or_default();
    }
    indices
}

fn synthetic_chunk_root(pos: ChunkPos) -> NbtRoot {
    let mut root = NbtCompound::new();
    root.insert("DataVersion", NbtTag::Int(3953));
    root.insert("xPos", NbtTag::Int(pos.x));
    root.insert("zPos", NbtTag::Int(pos.z));
    root.insert(
        "sections",
        NbtTag::List(NbtList::new(
            10,
            vec![
                section_nbt(-4, &["minecraft:bedrock"], None),
                section_nbt(
                    0,
                    &["minecraft:air", "minecraft:stone"],
                    Some(pack_section_indices(&patterned_indices(2), 4)),
                ),
                section_nbt(
                    4,
                    &["minecraft:air", "minecraft:stone", "minecraft:diamond_block"],
                    Some(pack_section_indices(&patterned_indices(3), 4)),
                ),
            ],
        )),
    );
    NbtRoot {
        name: String::new(),
        value: root,
    }
}

fn temp_world_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!(
        "mchyper-chunk-stream-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(dir.join("region")).expect("create temp region dir");
    dir
}

fn write_synthetic_region(dir: &Path, positions: &[ChunkPos]) {
    let mut region = RegionFile::new();
    for &pos in positions {
        let local_x = pos.x.rem_euclid(32);
        let local_z = pos.z.rem_euclid(32);
        let index = usize::try_from(local_z * 32 + local_x).expect("slot index fits usize");
        region.chunks[index] = Some(RegionChunk {
            index,
            timestamp: 1,
            compression: COMPRESSION_ZLIB,
            root: synthetic_chunk_root(pos),
        });
        region.timestamps[index] = 1;
    }
    let bytes = region.to_bytes().expect("encode synthetic region");
    std::fs::write(dir.join("region").join("r.0.0.mca"), bytes).expect("write region file");
}

#[test]
fn synthetic_world_compressed_chunk_streaming_e2e() {
    let started = Instant::now();
    let world_dir = temp_world_dir("synthetic");
    let positions = [
        ChunkPos::new(0, 0),
        ChunkPos::new(1, 0),
        ChunkPos::new(0, 1),
        ChunkPos::new(1, 1),
    ];
    write_synthetic_region(&world_dir, &positions);

    // Persisted overlay mutation (registry id 181 = diamond_block)
    // must survive decode into the streamed chunk.
    {
        let mut store = WorldStore::open(&world_dir).expect("open synthetic store");
        store.set_block(BlockPos::new(3, 64, 9), 181);
        store.save().expect("save synthetic store");
        let column = store
            .decode_chunk(ChunkPos::new(0, 0))
            .expect("decode synthetic chunk (0,0)");
        assert_eq!(column.sections.len(), 3);
        assert_eq!(
            column
                .get_block_at(0, -64, 0)
                .expect("bedrock at y=-64")
                .name,
            "minecraft:bedrock"
        );
        assert_eq!(
            column
                .get_block_at(3, 64, 9)
                .expect("overridden block at (3,64,9)")
                .name,
            "minecraft:diamond_block",
            "persisted overlay must apply through decode_chunk"
        );
        let packet = store
            .encode_chunk_packet(ChunkPos::new(0, 0))
            .expect("encode synthetic chunk packet");
        assert!(!packet.section_data.is_empty());
        assert!(packet.sky_light_mask.is_empty() && packet.block_light_mask.is_empty());
        assert_eq!(packet.block_entity_count, 0);
    }

    let stream = StreamConfig {
        compression_threshold: THRESHOLD,
        chunk_radius: 1,
    };
    let server = HyperServer::start_with_streaming(
        ServerConfig {
            bind_addr: "127.0.0.1:0".to_string(),
            world_dir: Some(world_dir.clone()),
            ..ServerConfig::default()
        },
        stream,
    )
    .expect("start streaming server");
    assert_eq!(server.stream_config(), Some(stream));

    let outcome = run_streaming_client(&server, "ChunkStreamer", [9u8; 16]);

    assert_eq!(outcome.center, ChunkPos::new(0, 0));
    assert_eq!(outcome.keep_alive_id, KEEP_ALIVE_ID);
    assert!(
        outcome.chunks_received >= 4,
        "chunks_received={}",
        outcome.chunks_received
    );
    let received: HashSet<ChunkPos> = outcome.positions.iter().copied().collect();
    for expected in positions {
        assert!(received.contains(&expected), "missing chunk {expected:?}");
    }
    assert!(outcome.raw_section_bytes > 0);
    assert!(
        outcome.wire_total_bytes < outcome.raw_section_bytes,
        "compressed wire {} must be < raw section bytes {}",
        outcome.wire_total_bytes,
        outcome.raw_section_bytes
    );
    assert!(outcome.chunk_wire_bytes < outcome.raw_section_bytes);
    println!(
        "synthetic_chunk_streaming: chunks_received={} raw_section_bytes={} \
         wire_compressed_bytes={} wire_total_bytes={} compression_pct={:.2} elapsed_ms={}",
        outcome.chunks_received,
        outcome.raw_section_bytes,
        outcome.chunk_wire_bytes,
        outcome.wire_total_bytes,
        outcome.chunk_wire_bytes as f64 * 100.0 / outcome.raw_section_bytes as f64,
        outcome.elapsed_ms,
    );

    server.shutdown();
    wait_until("synthetic world dir cleanup", || {
        std::fs::remove_dir_all(&world_dir).is_ok()
    });
    assert!(
        started.elapsed() < Duration::from_secs(15),
        "synthetic streaming e2e too slow: {:?}",
        started.elapsed()
    );
}

#[test]
fn real_vanilla_1_21_1_chunk_streaming_e2e() {
    let region_dir = Path::new(VANILLA_REGION_DIR);
    if !region_dir.is_dir() {
        eprintln!("skipping vanilla chunk streaming: {VANILLA_REGION_DIR} not present");
        return;
    }
    let world_dir = region_dir.parent().expect("world dir above region").to_path_buf();
    let stream = StreamConfig {
        compression_threshold: THRESHOLD,
        chunk_radius: 2,
    };
    let server = HyperServer::start_with_streaming(
        ServerConfig {
            bind_addr: "127.0.0.1:0".to_string(),
            world_dir: Some(world_dir),
            ..ServerConfig::default()
        },
        stream,
    )
    .expect("start streaming server on vanilla world");
    assert_eq!(server.stream_config(), Some(stream));
    assert_eq!(server.state_snapshot().world.chunks, 2809);

    let outcome = run_streaming_client(&server, "VanillaStreamer", [11u8; 16]);

    assert_eq!(outcome.center, ChunkPos::new(0, 0));
    assert_eq!(outcome.keep_alive_id, KEEP_ALIVE_ID);
    assert_eq!(
        outcome.chunks_received, 25,
        "5x5 neighborhood around (0,0) must stream 25 chunks, positions={:?}",
        outcome.positions
    );
    let received: HashSet<ChunkPos> = outcome.positions.iter().copied().collect();
    assert_eq!(received.len(), 25, "streamed chunk positions must be unique");
    for dz in -2..=2 {
        for dx in -2..=2 {
            assert!(
                received.contains(&ChunkPos::new(dx, dz)),
                "missing vanilla chunk ({dx},{dz})"
            );
        }
    }
    assert!(outcome.raw_section_bytes > 0);
    assert!(
        outcome.wire_total_bytes < outcome.raw_section_bytes,
        "compressed wire {} must be < raw section bytes {}",
        outcome.wire_total_bytes,
        outcome.raw_section_bytes
    );
    assert!(outcome.chunk_wire_bytes < outcome.raw_section_bytes);

    let compression_pct = outcome.chunk_wire_bytes as f64 * 100.0 / outcome.raw_section_bytes as f64;
    println!(
        "vanilla_1_21_1_live_tcp_chunk_streaming: chunks_received={} \
         raw_section_bytes={} wire_compressed_bytes={} wire_total_bytes={} \
         compression_pct={compression_pct:.2} elapsed_ms={}",
        outcome.chunks_received,
        outcome.raw_section_bytes,
        outcome.chunk_wire_bytes,
        outcome.wire_total_bytes,
        outcome.elapsed_ms,
    );

    // Never saved: the production world on disk is untouched.
    server.shutdown();
}
