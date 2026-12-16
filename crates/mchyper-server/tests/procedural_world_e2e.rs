//! Fresh-world proof: booting on a brand-new empty directory
//! procedurally generates real 1.21.1 Overworld `.mca` chunks that pass
//! the Anvil audit with zero diffs, stream zlib-compressed over live
//! TCP to a joining player, and survive a block mutation + reboot.

use std::collections::HashSet;
use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use mchyper_core::{BlockPos, ChunkPos};
use mchyper_proto::codec::{
    BlockPos as WireBlockPos, DEFAULT_MAX_PACKET_BYTES, encode_compressed_frame, encode_frame,
    read_compressed_frame_from, read_frame_from,
};
use mchyper_proto::packets::{
    AcknowledgeFinishConfiguration, BlockUpdate, ChunkDataPacket, ClientInformation,
    FinishConfiguration, Handshake, KeepAliveClientbound, KeepAliveServerbound, LoginAcknowledged,
    LoginStart, LoginSuccess, Packet, PlayDisconnect, PlayLogin, ProtocolVersion, SetBlockAction,
    SetCenterChunk, SetCompression, SynchronizePlayerPosition,
};
use mchyper_server::layouts_1_21_1;
use mchyper_server::server::{HyperServer, KEEP_ALIVE_ID, ServerConfig, StreamConfig};
use mchyper_server::world_store::WorldStore;
use mchyper_world::audit::audit_region_bytes;

const THRESHOLD: i32 = 256;
const SEED: u64 = 0xCAFE_1211;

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

struct Client {
    writer: TcpStream,
    reader: CountingReader,
    threshold: i32,
}

impl Client {
    fn connect(addr: SocketAddr) -> Self {
        let writer = TcpStream::connect(addr).expect("connect procedural client");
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
        let frame =
            read_frame_from(&mut self.reader, DEFAULT_MAX_PACKET_BYTES).expect("read plain frame");
        (frame.packet_id, frame.payload)
    }

    fn read_compressed(&mut self) -> (i32, Vec<u8>) {
        let frame =
            read_compressed_frame_from(&mut self.reader, self.threshold, DEFAULT_MAX_PACKET_BYTES)
                .expect("read compressed frame");
        (frame.packet_id, frame.payload)
    }

    fn disconnect(&mut self) {
        self.send_compressed(&PlayDisconnect {
            reason: "procedural proof done".to_string(),
        });
        self.writer
            .shutdown(Shutdown::Both)
            .expect("shutdown procedural client socket");
    }
}

struct StreamOutcome {
    positions: Vec<ChunkPos>,
    raw_section_bytes: usize,
    chunk_wire_bytes: usize,
    wire_total_bytes: usize,
    elapsed_ms: u128,
}

fn login_and_collect_chunks(
    client: &mut Client,
    addr: SocketAddr,
    username: &str,
    uuid: [u8; 16],
) -> StreamOutcome {
    let started = Instant::now();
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

    let (id, payload) = client.read_plain();
    assert_eq!(
        id,
        SetCompression::ID,
        "first login packet must be SetCompression"
    );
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
            let sync = SynchronizePlayerPosition::decode(&payload)
                .expect("decode SynchronizePlayerPosition");
            assert_eq!((sync.x, sync.y, sync.z), (0.0, 64.0, 0.0));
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

    assert!(saw_play_login, "PlayLogin must be received");
    assert!(saw_sync, "SynchronizePlayerPosition must be received");
    assert_eq!(keep_alive_id, KEEP_ALIVE_ID);
    assert_eq!(center, Some(ChunkPos::new(0, 0)));

    let raw_section_bytes: usize = packets.iter().map(|p| p.section_data.len()).sum();
    let chunk_wire_bytes: usize = packets
        .iter()
        .map(|p| {
            encode_compressed_frame(ChunkDataPacket::ID, &p.encode(), client.threshold)
                .expect("re-encode chunk frame")
                .len()
        })
        .sum();
    StreamOutcome {
        positions: packets
            .iter()
            .map(|p| ChunkPos::new(p.chunk_x, p.chunk_z))
            .collect(),
        raw_section_bytes,
        chunk_wire_bytes,
        wire_total_bytes: client.reader.bytes,
        elapsed_ms: started.elapsed().as_millis(),
    }
}

fn place_block_and_expect_echo(client: &mut Client, pos: WireBlockPos, block_state_id: i32) {
    client.send_compressed(&SetBlockAction {
        pos,
        block_state_id,
    });
    loop {
        let (id, payload) = client.read_compressed();
        if id == BlockUpdate::ID {
            let echoed = BlockUpdate::decode(&payload).expect("decode BlockUpdate");
            assert_eq!(echoed.pos, pos);
            assert_eq!(echoed.block_state_id, block_state_id);
            return;
        }
        if id == KeepAliveClientbound::ID {
            let keep_alive =
                KeepAliveClientbound::decode(&payload).expect("decode KeepAliveClientbound");
            client.send_compressed(&KeepAliveServerbound { id: keep_alive.id });
            continue;
        }
        panic!("unexpected packet id {id:#04X} while awaiting BlockUpdate echo");
    }
}

fn stone_default_state() -> i32 {
    layouts_1_21_1::DEFAULT_BLOCK_STATES
        .iter()
        .find(|&&(name, _)| name == "minecraft:stone")
        .map_or_else(
            || panic!("minecraft:stone missing from DEFAULT_BLOCK_STATES"),
            |&(_, id)| i32::try_from(id).expect("stone state id fits i32"),
        )
}

fn temp_world_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!(
        "mchyper-procedural-{tag}-{}-{nanos}",
        std::process::id()
    ));
    // Brand-new EMPTY directory: no region/ subdir, no .mca files.
    std::fs::create_dir_all(&dir).expect("create empty temp world dir");
    dir
}

fn audit_world(dir: &Path, expected_chunks: usize) -> (usize, usize) {
    let region_dir = dir.join("region");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&region_dir)
        .expect("read generated region dir")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "mca"))
        .collect();
    files.sort();
    let mut chunks = 0usize;
    let mut diffs = 0usize;
    for file in &files {
        let bytes = std::fs::read(file).expect("read generated region file");
        let label = file.file_name().map_or_else(
            || file.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let report = audit_region_bytes(&bytes, &label).expect("audit generated region file");
        assert_eq!(
            report.diff_count(),
            0,
            "audit diffs for {label}: {:?}",
            report.diffs
        );
        assert!(report.is_clean(), "audit must be clean for {label}");
        chunks += report.populated_chunks;
        diffs += report.diff_count();
    }
    assert_eq!(chunks, expected_chunks, "audited chunk count");
    assert_eq!(diffs, 0);
    (files.len(), chunks)
}

fn wait_until<F>(what: &str, mut condition: F)
where
    F: FnMut() -> bool,
{
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if condition() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for {what}");
}

fn cleanup(dir: &Path) {
    wait_until("procedural world dir cleanup", || {
        std::fs::remove_dir_all(dir).is_ok()
    });
}

#[test]
fn fresh_procedural_world_streams_over_tcp_and_passes_anvil_audit() {
    let started = Instant::now();
    let world_dir = temp_world_dir("fresh");
    assert!(
        !world_dir.join("region").exists(),
        "world dir must start brand-new empty"
    );

    let store = WorldStore::generate_and_save(&world_dir, SEED, 1)
        .expect("generate fresh procedural world");
    assert_eq!(store.stats().chunks, 9, "radius 1 must generate 9 chunks");
    assert_eq!(store.stats().regions, 4, "radius 1 spans 4 regions");
    let (files, audited_chunks) = audit_world(&world_dir, 9);
    println!(
        "procedural_audit: files={files} chunks={audited_chunks} diffs=0 regions={}",
        store.stats().regions
    );
    drop(store);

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
    .expect("start streaming server on fresh procedural world");
    assert_eq!(server.state_snapshot().world.chunks, 9);

    let mut client = Client::connect(server.addr());
    let outcome = login_and_collect_chunks(&mut client, server.addr(), "Procedural", [21u8; 16]);

    let received: HashSet<ChunkPos> = outcome.positions.iter().copied().collect();
    assert_eq!(received.len(), 9, "positions={:?}", outcome.positions);
    for dz in -1..=1 {
        for dx in -1..=1 {
            assert!(
                received.contains(&ChunkPos::new(dx, dz)),
                "missing procedural chunk ({dx},{dz})"
            );
        }
    }
    assert!(
        outcome.raw_section_bytes > 0,
        "raw_section_bytes must be > 0"
    );
    assert!(
        outcome.chunk_wire_bytes < outcome.raw_section_bytes,
        "wire_compressed_bytes {} must be < raw_section_bytes {}",
        outcome.chunk_wire_bytes,
        outcome.raw_section_bytes
    );
    assert!(
        outcome.wire_total_bytes < outcome.raw_section_bytes,
        "compressed wire total {} must be < raw section bytes {}",
        outcome.wire_total_bytes,
        outcome.raw_section_bytes
    );
    println!(
        "procedural_world_live_tcp_streaming: chunks_received={} raw_section_bytes={} \
         wire_compressed_bytes={} wire_total_bytes={} compression_pct={:.2} elapsed_ms={}",
        outcome.positions.len(),
        outcome.raw_section_bytes,
        outcome.chunk_wire_bytes,
        outcome.wire_total_bytes,
        outcome.chunk_wire_bytes as f64 * 100.0 / outcome.raw_section_bytes as f64,
        outcome.elapsed_ms,
    );

    // Real block mutation over the same live compressed TCP session.
    let target = BlockPos::new(5, 70, 5);
    let stone = stone_default_state();
    place_block_and_expect_echo(
        &mut client,
        WireBlockPos::new(target.x, target.y, target.z),
        stone,
    );
    wait_until("procedural world overlay mutated", || {
        server.get_block(target) == Some(stone)
    });

    client.disconnect();
    wait_until("procedural player despawned", || {
        server.player_snapshot("Procedural").is_none()
    });

    let receipt = server.save_world().expect("save procedural world");
    assert_eq!(receipt.chunks, 9);
    assert_eq!(receipt.overrides, 1);
    server.shutdown();

    // Second boot on the same directory: procedural chunks and the
    // player's stone both survive.
    let second = HyperServer::start_with_streaming(
        ServerConfig {
            bind_addr: "127.0.0.1:0".to_string(),
            world_dir: Some(world_dir.clone()),
            ..ServerConfig::default()
        },
        stream,
    )
    .expect("reboot streaming server on procedural world");
    assert_eq!(second.state_snapshot().world.chunks, 9);
    assert_eq!(second.get_block(target), Some(stone));
    second.shutdown();

    let reopened = WorldStore::open(&world_dir).expect("reopen procedural world");
    assert_eq!(reopened.stats().chunks, 9);
    assert_eq!(reopened.get_block(target), Some(stone));
    let column = reopened
        .decode_chunk(ChunkPos::new(0, 0))
        .expect("decode procedural chunk (0,0) after reboot");
    assert_eq!(
        column.sections.len(),
        24,
        "procedural chunk must have 24 sections"
    );
    assert_eq!(
        column
            .get_block_at(5, 70, 5)
            .expect("placed block after reboot")
            .name,
        "minecraft:stone",
        "player-placed stone must decode into the procedural chunk after reboot"
    );
    let (files_after, _) = audit_world(&world_dir, 9);
    assert_eq!(files_after, files);

    cleanup(&world_dir);
    assert!(
        started.elapsed() < Duration::from_secs(30),
        "procedural e2e too slow: {:?}",
        started.elapsed()
    );
}

#[test]
fn ensure_spawn_chunks_generates_only_when_empty() {
    let world_dir = temp_world_dir("ensure");
    let mut store = WorldStore::open(&world_dir).expect("open empty world");
    assert_eq!(store.stats().chunks, 0);

    let generated = store
        .ensure_spawn_chunks(SEED, 1)
        .expect("ensure spawn chunks on empty world");
    assert_eq!(generated, 9);
    assert_eq!(store.stats().chunks, 9);
    let mut expected: HashSet<ChunkPos> = HashSet::new();
    for dz in -1..=1 {
        for dx in -1..=1 {
            expected.insert(ChunkPos::new(dx, dz));
        }
    }
    let loaded: HashSet<ChunkPos> = store.loaded_chunk_positions().into_iter().collect();
    assert_eq!(loaded, expected);

    let again = store
        .ensure_spawn_chunks(SEED, 1)
        .expect("ensure spawn chunks on populated world");
    assert_eq!(again, 0, "populated world must not regenerate");

    let (_files, chunks) = audit_world(&world_dir, 9);
    assert_eq!(chunks, 9);

    let reopened = WorldStore::open(&world_dir).expect("reopen ensured world");
    assert_eq!(reopened.stats().chunks, 9);

    cleanup(&world_dir);
}
