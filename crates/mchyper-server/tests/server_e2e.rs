//! End-to-end proofs for the pure-Rust 1.21.1 server: auto-generated
//! layout tables, a live TCP session with save -> shutdown -> reload
//! persistence over a real `.mca` region, and loading the production
//! Vanilla 1.21.1 world on `dev-box`.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use mchyper_core::{BlockPos, ChunkPos};
use mchyper_proto::codec::BlockPos as WireBlockPos;
use mchyper_proto::loopback::HeadlessClient;
use mchyper_proto::packets::ClientInformation;
use mchyper_server::layouts_1_21_1;
use mchyper_server::server::{HyperServer, ServerConfig};
use mchyper_server::world_store::WorldStore;
use mchyper_world::mca::{COMPRESSION_ZLIB, RegionChunk, RegionFile};
use mchyper_world::nbt::{NbtCompound, NbtRoot, NbtTag};

const VANILLA_REGION_DIR: &str =
    "/srv/t3/.mmt/mc-hyper/worlds/vanilla-1.21.1-8ba0ab394f/world/region";

fn temp_world_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!(
        "mchyper-server-e2e-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(dir.join("region")).expect("create temp region dir");
    dir
}

fn write_one_chunk_region(dir: &Path) {
    let root = NbtRoot {
        name: String::new(),
        value: NbtCompound::from_entries(vec![("DataVersion".to_string(), NbtTag::Int(3953))]),
    };
    let mut region = RegionFile::new();
    region.chunks[0] = Some(RegionChunk {
        index: 0,
        timestamp: 1,
        compression: COMPRESSION_ZLIB,
        root,
    });
    region.timestamps[0] = 1;
    let bytes = region.to_bytes().expect("encode one-chunk region");
    std::fs::write(dir.join("region").join("r.0.0.mca"), bytes).expect("write region file");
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

fn stone_default_state() -> i32 {
    layouts_1_21_1::DEFAULT_BLOCK_STATES
        .iter()
        .find(|&&(name, _)| name == "minecraft:stone")
        .map_or_else(
            || panic!("minecraft:stone missing from DEFAULT_BLOCK_STATES"),
            |&(_, id)| i32::try_from(id).expect("stone state id fits i32"),
        )
}

#[test]
fn generated_1_21_1_layouts_match_pinned_counts() {
    assert!(
        layouts_1_21_1::PROTOCOL_PACKETS.len() >= 200,
        "packets={}",
        layouts_1_21_1::PROTOCOL_PACKETS.len()
    );
    assert!(
        layouts_1_21_1::BLOCK_REGISTRY.len() >= 1000,
        "blocks={}",
        layouts_1_21_1::BLOCK_REGISTRY.len()
    );
    assert!(
        layouts_1_21_1::ITEM_REGISTRY.len() >= 1300,
        "items={}",
        layouts_1_21_1::ITEM_REGISTRY.len()
    );
    assert!(
        layouts_1_21_1::ENTITY_REGISTRY.len() >= 120,
        "entities={}",
        layouts_1_21_1::ENTITY_REGISTRY.len()
    );
    let block_state_count: usize = layouts_1_21_1::BLOCK_STATE_COUNT;
    assert!(
        block_state_count >= 25000,
        "block states={block_state_count}"
    );
    assert_eq!(
        layouts_1_21_1::packet_id("play", "clientbound", "minecraft:block_update"),
        Some(0x09)
    );
    let stone_state = stone_default_state();
    assert!(stone_state > 0, "stone default state must be non-zero");
    let stone_block = layouts_1_21_1::block_name_by_id(1);
    assert_eq!(stone_block, Some("minecraft:stone"));
    eprintln!(
        "layouts: packets={} blocks={} items={} entities={} block_states={} stone_state={stone_state}",
        layouts_1_21_1::PROTOCOL_PACKETS.len(),
        layouts_1_21_1::BLOCK_REGISTRY.len(),
        layouts_1_21_1::ITEM_REGISTRY.len(),
        layouts_1_21_1::ENTITY_REGISTRY.len(),
        layouts_1_21_1::BLOCK_STATE_COUNT,
    );
}

#[test]
fn live_tcp_e2e_save_shutdown_reload_persists_block_and_region() {
    let started = Instant::now();
    let world_dir = temp_world_dir("live");
    write_one_chunk_region(&world_dir);
    let target = BlockPos::new(-3, 64, 19);
    let stone_state = stone_default_state();

    let config = ServerConfig {
        bind_addr: "127.0.0.1:0".to_string(),
        world_dir: Some(world_dir.clone()),
        ..ServerConfig::default()
    };
    let server = HyperServer::start(config).expect("start first HyperServer");
    let addr = server.addr();
    let initial = server.state_snapshot();
    assert_eq!(initial.world.regions, 1);
    assert_eq!(initial.world.chunks, 1);

    // Status ping/pong over real TCP with protocol 767 JSON.
    let mut status_client = HeadlessClient::connect(addr).expect("connect status client");
    let status = status_client.status_ping(0x1122_3344).expect("status ping");
    assert!(
        status.json.contains("\"protocol\":767"),
        "json={}",
        status.json
    );
    assert!(
        status
            .json
            .contains(&layouts_1_21_1::BLOCK_STATE_COUNT.to_string()),
        "json={}",
        status.json
    );
    assert!(status.json.contains("MC Hyper"), "json={}", status.json);
    status_client.disconnect();

    // Play session: login, spawn, keep-alive, move, block mutation.
    let mut client = HeadlessClient::connect(addr).expect("connect play client");
    let uuid = [7u8; 16];
    let login = client
        .connect_play(
            "Alex_2026",
            uuid,
            ClientInformation {
                locale: "en_US".to_string(),
                view_distance: 10,
                chat_mode: 0,
                chat_colors: true,
                skin_parts: 0x7F,
                main_hand: 1,
            },
        )
        .expect("connect_play");
    assert_ne!(login.entity_id, 0);
    let keep_alive = client
        .expect_keep_alive_and_reply()
        .expect("keep-alive round trip");
    assert_ne!(keep_alive, 0);

    wait_until("player spawned in entity table", || {
        server.player_snapshot("Alex_2026").is_some()
    });
    let spawned = server.player_snapshot("Alex_2026").expect("spawned player");
    assert_eq!(spawned.wire_entity_id, login.entity_id);
    assert_eq!(spawned.uuid, uuid);
    assert_eq!(spawned.position, [0.0, 64.0, 0.0]);
    assert!(
        spawned.inventory_items > 0,
        "inventory must hold the starter item"
    );
    server.check_invariants().expect("invariants after spawn");

    client
        .move_to(-42.5, 71.25, 108.75, true)
        .expect("send move");
    wait_until("player position applied", || {
        server
            .player_snapshot("Alex_2026")
            .is_some_and(|p| p.position == [-42.5, 71.25, 108.75] && p.on_ground)
    });
    let moved = server.player_snapshot("Alex_2026").expect("moved player");
    assert_eq!(moved.chunk, ChunkPos::new(-3, 6));
    assert_eq!(
        moved.chunk,
        BlockPos::new(-43, 71, 108).chunk(),
        "chunk index must follow the moved entity"
    );
    server.check_invariants().expect("invariants after move");

    client
        .request_block_update(WireBlockPos::new(-3, 64, 19), stone_state)
        .expect("send block action");
    let echoed = client.expect_block_update().expect("block update echo");
    assert_eq!(echoed.pos, WireBlockPos::new(-3, 64, 19));
    assert_eq!(echoed.block_state_id, stone_state);
    wait_until("world overlay mutated", || {
        server.get_block(target) == Some(stone_state)
    });

    client.disconnect();
    wait_until("player despawned after disconnect", || {
        server.player_snapshot("Alex_2026").is_none() && server.state_snapshot().live_entities == 0
    });

    let receipt = server.save_world().expect("save world");
    assert_eq!(receipt.regions, 1);
    assert_eq!(receipt.chunks, 1);
    assert_eq!(receipt.overrides, 1);
    server.shutdown();

    // Second boot on the same world: overlay and .mca chunk both survive.
    let second = HyperServer::start(ServerConfig {
        bind_addr: "127.0.0.1:0".to_string(),
        world_dir: Some(world_dir.clone()),
        ..ServerConfig::default()
    })
    .expect("start second HyperServer");
    let reloaded = second.state_snapshot();
    assert_eq!(reloaded.world.regions, 1);
    assert_eq!(reloaded.world.chunks, 1);
    assert_eq!(reloaded.world.overrides, 1);
    assert_eq!(second.get_block(target), Some(stone_state));
    second.shutdown();

    let store = WorldStore::open(&world_dir).expect("reopen world store");
    assert_eq!(store.get_block(target), Some(stone_state));
    assert_eq!(store.stats().regions, 1);
    assert_eq!(store.stats().chunks, 1);

    let elapsed = started.elapsed();
    eprintln!("live TCP E2E (incl. save/shutdown/reload): {elapsed:?}");
    assert!(
        elapsed < Duration::from_secs(10),
        "E2E too slow: {elapsed:?}"
    );

    let removed = std::fs::remove_dir_all(&world_dir);
    assert!(removed.is_ok(), "cleanup temp world failed");
}

#[test]
fn real_vanilla_1_21_1_world_loads_fast() {
    let region_dir = Path::new(VANILLA_REGION_DIR);
    if !region_dir.is_dir() {
        eprintln!("skipping vanilla world load: {VANILLA_REGION_DIR} not present");
        return;
    }
    let started = Instant::now();
    let store = WorldStore::open(region_dir).expect("open real vanilla region");
    let elapsed = started.elapsed();
    let stats = store.stats();
    eprintln!(
        "vanilla 1.21.1 world load: regions={} chunks={} elapsed={elapsed:?}",
        stats.regions, stats.chunks
    );
    assert_eq!(stats.regions, 4);
    assert_eq!(stats.chunks, 2809);
    assert!(
        elapsed < Duration::from_millis(2000),
        "vanilla world load too slow: {elapsed:?}"
    );
}
