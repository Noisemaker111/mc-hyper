//! Walk-driven dynamic chunk streaming + baked wire lighting proof:
//! joining clients receive real `compute_chunk_light` sky-light masks
//! (bit set per non-zero 2,048-byte section array, `-4..=19`), and
//! walking across chunk boundaries streams newly entered lit chunks
//! over real TCP, while moves inside one chunk emit nothing.

use std::io::Write as _;
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use mchyper_core::ChunkPos;
use mchyper_proto::codec::{
    DEFAULT_MAX_PACKET_BYTES, RawFrame, encode_compressed_frame, encode_frame,
    read_compressed_frame_from, read_frame_from,
};
use mchyper_proto::gameplay_1_21_1::SetPlayerPositionC2S;
use mchyper_proto::packets::{
    AcknowledgeFinishConfiguration, ChunkDataPacket, FinishConfiguration, Handshake,
    LoginAcknowledged, LoginStart, LoginSuccess, Packet, ProtocolVersion, SetCenterChunk,
    SetCompression, SynchronizePlayerPosition,
};
use mchyper_proto::vanilla_1_21_1::{
    ChatCommandC2S, ChunkBatchFinishedS2C, ChunkBatchStartS2C, GameEventS2C, PlayKeepAliveS2C,
    RegistryDataS2C, SelectKnownPacksC2S, SelectKnownPacksS2C, SetDefaultSpawnPositionS2C,
    SetHeldItemS2C, SystemChatMessageS2C, UpdateTagsS2C, VanillaPlayLoginS2C,
};
use mchyper_server::pack_runner::DROPIN_SPAWN_SEED;
use mchyper_server::vanilla_session::{VanillaSessionConfig, VanillaSessionServer};
use mchyper_world::SectionIdx;
use mchyper_world::lighting::compute_chunk_light;
use mchyper_world::terrain::TerrainGenerator;

/// Clientbound `ForgetLevelChunk` packet id (1.21.1 Play `0x21`).
const FORGET_LEVEL_CHUNK_ID: i32 = 0x21;
/// Seed the temp join world is generated with (see `temp_world_packets`).
const JOIN_SEED: u64 = 0x05EE_D767;

struct WalkClient {
    stream: TcpStream,
    threshold: Option<i32>,
}

impl WalkClient {
    fn connect(addr: SocketAddr) -> Self {
        let stream = TcpStream::connect(addr).expect("connect walk client");
        stream
            .set_read_timeout(Some(Duration::from_secs(20)))
            .expect("read timeout");
        stream
            .set_write_timeout(Some(Duration::from_secs(20)))
            .expect("write timeout");
        stream.set_nodelay(true).expect("set nodelay");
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
        self.stream.write_all(&frame).expect("send packet");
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

    fn read_typed<P: Packet>(&mut self) -> P {
        let frame = self.read_raw();
        assert_eq!(frame.packet_id, P::ID, "packet id mismatch");
        P::decode(&frame.payload).expect("decode packet")
    }

    fn join_play(&mut self, addr: SocketAddr, name: &str, uuid: [u8; 16], chunk_count: usize) -> Vec<ChunkDataPacket> {
        self.send(&Handshake {
            protocol_version: ProtocolVersion::V1_21_1.get(),
            server_addr: "127.0.0.1".to_owned(),
            server_port: addr.port(),
            next_state: 2,
        });
        self.send(&LoginStart {
            name: name.to_owned(),
            uuid,
        });
        let compression: SetCompression = self.read_typed();
        self.threshold = Some(compression.threshold);
        let _success: LoginSuccess = self.read_typed();
        self.send(&LoginAcknowledged);
        let packs: SelectKnownPacksS2C = self.read_typed();
        self.send(&SelectKnownPacksC2S { packs: packs.packs });
        for _ in 0..11 {
            let _: RegistryDataS2C = self.read_typed();
        }
        let _: UpdateTagsS2C = self.read_typed();
        let _: FinishConfiguration = self.read_typed();
        self.send(&AcknowledgeFinishConfiguration);
        let _: VanillaPlayLoginS2C = self.read_typed();
        let _: SetDefaultSpawnPositionS2C = self.read_typed();
        let _: SetHeldItemS2C = self.read_typed();
        let _: GameEventS2C = self.read_typed();
        let center: SetCenterChunk = self.read_typed();
        assert_eq!((center.chunk_x, center.chunk_z), (0, 0));
        let _: ChunkBatchStartS2C = self.read_typed();
        let mut chunks = Vec::new();
        for _ in 0..chunk_count {
            chunks.push(self.read_typed::<ChunkDataPacket>());
        }
        let finished: ChunkBatchFinishedS2C = self.read_typed();
        assert_eq!(
            finished.batch_size,
            i32::try_from(chunk_count).expect("chunk count fits i32")
        );
        let _: SynchronizePlayerPosition = self.read_typed();
        let _: PlayKeepAliveS2C = self.read_typed();
        chunks
    }
}

fn wait_until<F>(what: &str, mut condition: F)
where
    F: FnMut() -> bool,
{
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        if condition() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for {what}");
}

fn sky_mask_word(packet: &ChunkDataPacket) -> i64 {
    packet.sky_light_mask.first().copied().unwrap_or(0)
}

/// Whether the wire sky-light mask flags `section_y` (bit `section_y + 4`).
fn sky_section_lit(packet: &ChunkDataPacket, section_y: i32) -> bool {
    (sky_mask_word(packet) >> (section_y + 4)) & 1 == 1
}

/// Reads one walk batch: optional forget packets, center chunk, batch
/// start, chunk packets, batch finish. Returns (chunks, forgotten).
fn read_walk_batch(
    client: &mut WalkClient,
    expected_center: (i32, i32),
) -> (Vec<ChunkDataPacket>, usize) {
    let mut chunks: Vec<ChunkDataPacket> = Vec::new();
    let mut forgotten = 0usize;
    let mut saw_center = false;
    let mut saw_start = false;
    loop {
        let frame = client.read_raw();
        match frame.packet_id {
            x if x == FORGET_LEVEL_CHUNK_ID => {
                assert_eq!(frame.payload.len(), 8, "forget payload is a packed i64");
                forgotten += 1;
            }
            x if x == SetCenterChunk::ID => {
                let center = SetCenterChunk::decode(&frame.payload).expect("decode center");
                assert_eq!((center.chunk_x, center.chunk_z), expected_center);
                saw_center = true;
            }
            x if x == ChunkBatchStartS2C::ID => {
                assert!(saw_center, "center chunk must precede batch start");
                ChunkBatchStartS2C::decode(&frame.payload).expect("decode batch start");
                saw_start = true;
            }
            x if x == ChunkDataPacket::ID => {
                assert!(saw_start, "batch start must precede chunks");
                chunks.push(ChunkDataPacket::decode(&frame.payload).expect("decode chunk"));
            }
            x if x == ChunkBatchFinishedS2C::ID => {
                let finished =
                    ChunkBatchFinishedS2C::decode(&frame.payload).expect("decode batch finish");
                assert_eq!(
                    finished.batch_size,
                    i32::try_from(chunks.len()).expect("batch fits i32")
                );
                assert!(!chunks.is_empty(), "walk batch must carry chunks");
                return (chunks, forgotten);
            }
            other => panic!("unexpected packet 0x{other:02x} during walk batch"),
        }
    }
}

#[test]
fn walking_across_chunk_boundaries_streams_new_lit_chunks_over_tcp() {
    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig::default())
        .expect("start vanilla session server");
    let addr = server.addr();
    let chunk_count = server.chunk_packets().len();
    assert!(chunk_count > 0, "spawn chunks must stream");
    let mut client = WalkClient::connect(addr);
    let join_chunks = client.join_play(addr, "Walker", [31u8; 16], chunk_count);

    // Join chunks carry baked sky light: every chunk flags lit
    // sections, and chunk (0,0) flags the top section (sky 15).
    for chunk in &join_chunks {
        assert!(!chunk.section_data.is_empty(), "join chunk section data");
        assert_ne!(sky_mask_word(chunk), 0, "join chunk sky light must be baked");
        assert!(sky_section_lit(chunk, 19), "top section sky-lit at 15");
    }
    let center_join = join_chunks
        .iter()
        .find(|chunk| chunk.chunk_x == 0 && chunk.chunk_z == 0)
        .expect("join center chunk");
    assert!(sky_section_lit(center_join, 19), "join center chunk sky-lit");
    // Independent recompute: generated (0,0) on the join seed bakes a
    // 2,048-byte top-section array at sky level 15.
    let join_column = TerrainGenerator::new(JOIN_SEED).generate_chunk(ChunkPos::new(0, 0));
    let join_light = compute_chunk_light(&join_column, true);
    let top = &join_light.sky[&SectionIdx::new(19)];
    assert_eq!(top.as_bytes().len(), 2048);
    assert_eq!(join_light.get_sky(0, 319, 0), 15);

    // Walk 48 blocks east into chunk (3, 0).
    client.send(&SetPlayerPositionC2S {
        x: 48.0,
        y: 70.0,
        z: 0.5,
        on_ground: true,
    });
    let (east_chunks, _) = read_walk_batch(&mut client, (3, 0));
    assert_eq!(east_chunks.len(), 15, "east edge slice of the 5x5 window");
    let east_positions: Vec<(i32, i32)> = east_chunks
        .iter()
        .map(|chunk| (chunk.chunk_x, chunk.chunk_z))
        .collect();
    assert!(east_positions.contains(&(5, 0)), "chunk (5,0) streamed: {east_positions:?}");
    assert!(!east_positions.contains(&(0, 0)), "already-sent chunk not resent");

    // Chunk (5,0) is generated on the drop-in seed and lit on the fly:
    // its wire sky mask must match the independently baked light.
    let packet_5_0 = east_chunks
        .iter()
        .find(|chunk| chunk.chunk_x == 5 && chunk.chunk_z == 0)
        .expect("chunk (5,0) packet");
    assert!(!packet_5_0.section_data.is_empty(), "non-zero terrain data");
    assert!(sky_section_lit(packet_5_0, 19), "chunk (5,0) top sky-lit");
    let column_5_0 =
        TerrainGenerator::new(DROPIN_SPAWN_SEED).generate_chunk(ChunkPos::new(5, 0));
    let light_5_0 = compute_chunk_light(&column_5_0, true);
    let top_5_0 = &light_5_0.sky[&SectionIdx::new(19)];
    assert_eq!(top_5_0.as_bytes().len(), 2048);
    assert_eq!(light_5_0.get_sky(8, 319, 8), 15);
    // 1.21.1 light mask covers 26 sections (-5..=20): bit = section_y + 5,
    // with bit 25 (section 20, above world) lit to full sky light 15.
    let mut expected_word: i64 = 1 << 25;
    for (idx, section) in &light_5_0.sky {
        let bit = idx.get() + 5;
        if (1..=24).contains(&bit) && section.as_bytes().iter().any(|byte| *byte != 0) {
            expected_word |= 1 << bit;
        }
    }
    assert_ne!(expected_word, 0);
    assert_eq!(sky_mask_word(packet_5_0), expected_word, "wire mask = baked light");
    assert_eq!(
        packet_5_0.sky_light_arrays.len(),
        expected_word.count_ones() as usize,
        "one 2,048-byte sky array per set light-mask bit"
    );
    assert!(
        packet_5_0.sky_light_arrays.iter().all(|arr| arr.len() == 2048),
        "every sky-light array must be exactly 2,048 nibble bytes"
    );

    // Walk 48 blocks south into chunk (3, 3); the x=-2 column was
    // evicted after the east walk, so forget packets precede this batch.
    client.send(&SetPlayerPositionC2S {
        x: 48.0,
        y: 70.0,
        z: 48.0,
        on_ground: true,
    });
    let (south_chunks, forgotten) = read_walk_batch(&mut client, (3, 3));
    assert_eq!(south_chunks.len(), 15, "south edge slice of the 5x5 window");
    assert!(forgotten >= 5, "evicted west column forgotten: {forgotten}");
    let south_positions: Vec<(i32, i32)> = south_chunks
        .iter()
        .map(|chunk| (chunk.chunk_x, chunk.chunk_z))
        .collect();
    assert!(
        south_positions.contains(&(5, 5)) && south_positions.contains(&(3, 5)),
        "south chunks streamed: {south_positions:?}"
    );
    for chunk in &south_chunks {
        assert!(sky_section_lit(chunk, 19), "streamed chunk sky-lit");
    }

    wait_until("dynamic chunks counted", || {
        server.dynamic_chunks_streamed() >= 15
    });
    assert_eq!(server.dynamic_chunks_streamed(), 30);
    server.shutdown();
}

#[test]
fn moving_within_same_chunk_emits_zero_redundant_chunk_batches() {
    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig::default())
        .expect("start vanilla session server");
    let addr = server.addr();
    let chunk_count = server.chunk_packets().len();
    let mut client = WalkClient::connect(addr);
    let _join_chunks = client.join_play(addr, "IdleWalker", [32u8; 16], chunk_count);

    client.send(&SetPlayerPositionC2S {
        x: 1.0,
        y: 70.0,
        z: 0.5,
        on_ground: true,
    });
    client.send(&SetPlayerPositionC2S {
        x: 5.0,
        y: 70.0,
        z: 0.5,
        on_ground: true,
    });
    // A chat reply proves the server processed both moves (TCP order).
    client.send(&ChatCommandC2S {
        command: "tps".to_owned(),
    });
    loop {
        let frame = client.read_raw();
        if frame.packet_id == SystemChatMessageS2C::ID {
            let reply = SystemChatMessageS2C::decode(&frame.payload).expect("decode reply");
            assert!(String::from_utf8_lossy(&reply.content_nbt).contains("/tps"));
            break;
        }
    }
    assert_eq!(server.dynamic_chunks_streamed(), 0);
    server.shutdown();
}
