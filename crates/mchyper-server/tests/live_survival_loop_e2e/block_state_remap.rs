//! Exercise the held-item path and re-encode the saved Anvil section with
//! a different 1.21.1 state table. A stale numeric ID now means birch.
use super::{
    AcknowledgeBlockChangeS2C, BlockUpdate, ContainerSetSlotS2C, SurvivalClient, UseItemOnC2S,
    VanillaSessionConfig, VanillaSessionServer, WireBlockPos, temp_world_dir,
};
use mchyper_core::ChunkPos;
use mchyper_proto::codec::WireReader;
use mchyper_server::{WorldStore, layouts_1_21_1::DEFAULT_BLOCK_STATES};
use mchyper_world::chunk::PaletteEntry;
use mchyper_world::{pack_local, palette::unpack_section_indices};

const OAK: &str = "minecraft:oak_log";
const BIRCH: &str = "minecraft:birch_log";

#[test]
fn placed_log_keeps_axis_when_state_ids_change() {
    let path = temp_world_dir("remap");
    let pos = ChunkPos::new(0, 0);
    let target = WireBlockPos::new(3, 101, 7);
    let before = WorldStore::generate_and_save(&path, 1234, 0)
        .unwrap()
        .decode_chunk(pos)
        .unwrap();
    assert_eq!(
        before.get_block_at(3, 101, 7),
        Some(&PaletteEntry::plain("minecraft:air"))
    );

    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig {
        desktop_join: false,
        world_dir: Some(path.clone()),
        save_world: true,
        ..Default::default()
    })
    .unwrap();
    let mut client = SurvivalClient::connect(server.addr());
    client.join_play("LogKeeper");
    client.send_chat_command("give minecraft:oak_log 1");
    let (text, _, slots) = client.read_chat_with_effects("give log");
    assert!(text.contains("1xminecraft:oak_log"), "{text}");
    assert!(slots.iter().any(|s| s.slot == 36 && s.item_count == 1));
    client.send(&UseItemOnC2S {
        hand: 0,
        location: target,
        face: 1,
        cursor_x: 0.5,
        cursor_y: 1.0,
        cursor_z: 0.5,
        inside_block: false,
        sequence: 42,
    });
    let ack: AcknowledgeBlockChangeS2C = client.read_until("placement");
    assert_eq!(ack.sequence, 42);
    let update: BlockUpdate = client.read_until("log");
    assert_eq!((update.pos, update.block_state_id), (target, 131));
    assert_eq!(server.block_state(target), Some(131));
    let slot: ContainerSetSlotS2C = client.read_until("spent log");
    assert_eq!((slot.slot, slot.item_count), (36, 0));
    let receipt = server.flush_world().unwrap();
    assert_eq!((receipt.chunks_modified, receipt.blocks_mutated), (1, 1));
    client.disconnect();
    server.shutdown();

    let mut remapped = DEFAULT_BLOCK_STATES.to_vec();
    let oak = remapped.iter().position(|&(name, _)| name == OAK).unwrap();
    let birch = remapped
        .iter()
        .position(|&(name, _)| name == BIRCH)
        .unwrap();
    assert_eq!((remapped[oak].1, remapped[birch].1), (131, 137));
    remapped[oak].1 = 137;
    remapped[birch].1 = 131;
    let after = WorldStore::open(&path).unwrap().decode_chunk(pos).unwrap();
    std::fs::remove_dir_all(path).unwrap();
    let saved = after.get_block_at(3, 101, 7).unwrap();
    assert_eq!(saved.name, OAK);
    assert_eq!(saved.properties, [("axis".to_owned(), "y".to_owned())]);

    // Read the actual packed cell, not just the presence of a palette row.
    let section = after.sections.iter().find(|s| s.section_y == 6).unwrap();
    let bytes = section.encode_wire_1_21_1(|name| {
        let index = remapped.binary_search_by_key(&name, |&(n, _)| n).unwrap();
        i32::try_from(remapped[index].1).unwrap()
    });
    let mut reader = WireReader::new(&bytes);
    assert_eq!(reader.read_u16().unwrap(), 1);
    assert_eq!(reader.read_u8().unwrap(), 4);
    let palette: Vec<_> = (0..reader.read_varint().unwrap())
        .map(|_| reader.read_varint().unwrap())
        .collect();
    let data: Vec<_> = (0..reader.read_varint().unwrap())
        .map(|_| reader.read_i64().unwrap())
        .collect();
    let indices = unpack_section_indices(palette.len(), Some(&data)).unwrap();
    let id = palette[usize::from(indices[pack_local(3, 5, 7).unwrap()])];
    assert_eq!(id, 137);
    let resolve = |id: i32| {
        remapped
            .iter()
            .find(|&&(_, value)| i32::try_from(value) == Ok(id))
            .unwrap()
            .0
    };
    assert_eq!(resolve(id), saved.name);
    assert_eq!(
        resolve(update.block_state_id),
        BIRCH,
        "reusing the old ID must select the wrong block"
    );
}
