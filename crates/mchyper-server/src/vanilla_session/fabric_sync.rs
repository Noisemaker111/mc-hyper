//! Fabric API 0.116.18's DirectRegistryPacketHandler for the server's
//! minecraft:item and minecraft:block protocol tables.
use super::*;
use mchyper_proto::codec::WireWriter;
pub(super) use mchyper_proto::modded_sync::CHANNEL_FABRIC_REGISTRY_SYNC_V1 as DIRECT;

pub(super) const COMPLETE: &str = "fabric:registry/sync/complete";
const MAX_PAYLOAD: usize = 1 << 20;

pub(super) fn encode(registries: &[FrozenRegistryPayload]) -> Option<Vec<u8>> {
    let mut buf = WireWriter::new();
    // Both server tables belong to the minecraft namespace, encoded as "".
    buf.write_varint(1);
    buf.write_string("");
    buf.write_varint(registries.len().try_into().ok()?);
    for registry in registries {
        buf.write_string(registry.registry_name.strip_prefix("minecraft:")?);
        // Fabric preserves first-seen namespace order. The server tables
        // already have strictly increasing raw ids.
        let mut indices = HashMap::new();
        let mut groups: Vec<(&str, Vec<(i32, &str)>)> = Vec::new();
        for (id, name) in &registry.ids {
            let (ns, path) = name.split_once(':')?;
            let index = *indices.entry(ns).or_insert_with(|| {
                groups.push((ns, Vec::new()));
                groups.len() - 1
            });
            groups[index].1.push((*id, path));
        }
        buf.write_varint(groups.len().try_into().ok()?);
        let mut previous = 0;
        for (ns, entries) in groups {
            buf.write_string(if ns == "minecraft" { "" } else { ns });
            let runs = || entries.chunk_by(|a, b| a.0.checked_add(1) == Some(b.0));
            buf.write_varint(runs().count().try_into().ok()?);
            for run in runs() {
                // The delta crosses namespace boundaries and can be negative.
                buf.write_varint(run[0].0 - previous);
                buf.write_varint(run.len().try_into().ok()?);
                for &(id, path) in run {
                    buf.write_string(path);
                    previous = id;
                }
            }
        }
    }
    let mut bytes = buf.into_bytes();
    // The pinned handler returns the Netty heap buffer's backing array.
    // Keep its zero tail for single-packet transfers (initial capacity 256).
    if bytes.len() <= MAX_PAYLOAD {
        bytes.resize(bytes.len().next_power_of_two().max(256), 0);
    }
    Some(bytes)
}

// ServerConfigurationNetworkAddon.startConfiguration uses a ping as a
// barrier for clients that never reply with a channel list.
pub(super) const PING: [u8; 4] = 16430876_i32.to_be_bytes();

fn send(conn: &ConnState, channel: &str, data: Vec<u8>) -> bool {
    let packet = CustomPayloadPacket::new(channel, data);
    conn.writer
        .send_raw(CONFIG_CUSTOM_PAYLOAD_S2C_ID, &packet.encode())
}

fn register(conn: &ConnState) -> bool {
    send(
        conn,
        CHANNEL_MINECRAFT_REGISTER,
        encode_register_channels(&[COMPLETE]),
    )
}

pub(super) fn advertise(conn: &mut ConnState) -> bool {
    if conn.phase != Phase::AwaitKnownPacks || conn.registry_sync != RegistrySync::Idle {
        return true;
    }
    // A stock Fabric client sends its initial channels only after ours.
    if !register(conn) || !conn.writer.send_raw(0x05, &PING) {
        return false;
    }
    conn.registry_sync = RegistrySync::AwaitFabricRegistration;
    true
}

pub(super) fn without_direct(settings: &SessionSettings, conn: &mut ConnState) -> bool {
    if conn.registry_sync != RegistrySync::AwaitFabricRegistration {
        return true;
    }
    conn.registry_sync = RegistrySync::Done;
    !conn.select_known_packs_received || send_configuration_registries_and_finish(settings, conn)
}

pub(super) fn namespaces(settings: &SessionSettings) -> BTreeSet<String> {
    // Fabric negotiates one shared channel. An item provider need not
    // register a network channel in its own namespace.
    settings
        .captured_mod_registries
        .values()
        .flatten()
        .filter_map(|name| name.split_once(':').map(|(ns, _)| ns.to_owned()))
        .collect()
}

pub(super) fn start(
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    conn: &mut ConnState,
) -> bool {
    if conn.phase != Phase::AwaitKnownPacks {
        return true;
    }
    match conn.registry_sync {
        RegistrySync::Idle => {
            // Clients may also offer their channels before sending a brand.
            if !register(conn) {
                return false;
            }
            conn.registry_sync = RegistrySync::AwaitFabricRegistration;
        }
        RegistrySync::AwaitFabricRegistration => {}
        _ => return true,
    }
    let tables = build_frozen_registry_payloads_with_layouts(
        &settings.captured_mod_registries,
        &namespaces(settings),
        &settings.captured_block_states,
    );
    if tables.is_empty() {
        return without_direct(settings, conn);
    }
    let Some(data) = encode(&tables) else {
        return false;
    };
    for chunk in data.chunks(MAX_PAYLOAD) {
        if !send(conn, DIRECT, chunk.to_vec()) {
            return false;
        }
    }
    if !send(conn, DIRECT, Vec::new()) {
        return false;
    }
    conn.registry_sync = RegistrySync::AwaitFabricComplete;
    if let Ok(mut guard) = state.lock() {
        guard.modded_registry_syncs_sent += 1;
    }
    true
}

pub(super) fn complete(settings: &SessionSettings, conn: &mut ConnState, data: &[u8]) -> bool {
    if !data.is_empty() {
        return false;
    }
    if conn.registry_sync != RegistrySync::AwaitFabricComplete {
        return true;
    }
    conn.registry_sync = RegistrySync::FabricComplete;
    !conn.select_known_packs_received || send_configuration_registries_and_finish(settings, conn)
}
