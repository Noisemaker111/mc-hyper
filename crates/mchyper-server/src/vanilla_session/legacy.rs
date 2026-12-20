use super::*;

fn collect_non_minecraft_namespace(id: &str, out: &mut BTreeSet<String>) {
    if let Some((ns, _)) = id.split_once(':') {
        let ns = ns.trim();
        if !ns.is_empty() && ns != "minecraft" {
            out.insert(ns.to_owned());
        }
    }
}

pub(super) fn collect_mod_namespaces(content_registry: Option<&PackContentRegistry>) -> BTreeSet<String> {
    let mut namespaces = BTreeSet::new();
    if let Some(reg) = content_registry {
        for id in &reg.blocks {
            collect_non_minecraft_namespace(id, &mut namespaces);
        }
        for id in &reg.items {
            collect_non_minecraft_namespace(id, &mut namespaces);
        }
        for id in &reg.dimensions {
            collect_non_minecraft_namespace(id, &mut namespaces);
        }
        for recipe in &reg.recipes {
            collect_non_minecraft_namespace(&recipe.id, &mut namespaces);
            collect_non_minecraft_namespace(&recipe.result_item, &mut namespaces);
        }
        for key in reg.tags.keys() {
            let id = key.split_once('/').map_or(key.as_str(), |(_, id)| id);
            collect_non_minecraft_namespace(id, &mut namespaces);
        }
    }
    namespaces
}

fn forge_modinfo_entries(content_registry: Option<&PackContentRegistry>) -> Vec<ForgeModInfoEntry> {
    let namespaces = collect_mod_namespaces(content_registry);
    if namespaces.is_empty() {
        vec![ForgeModInfoEntry {
            modid: "mchyper".to_owned(),
            version: "0.1.0".to_owned(),
        }]
    } else {
        namespaces
            .into_iter()
            .map(|modid| ForgeModInfoEntry {
                modid,
                version: "1.0.0".to_owned(),
            })
            .collect()
    }
}

fn forge_763_mod_entries(content_registry: Option<&PackContentRegistry>) -> Vec<Forge763ModEntry> {
    let namespaces = collect_mod_namespaces(content_registry);
    if namespaces.is_empty() {
        vec![Forge763ModEntry {
            mod_id: "mchyper".to_owned(),
            mod_marker: "0.1.0".to_owned(),
        }]
    } else {
        namespaces
            .into_iter()
            .map(|mod_id| Forge763ModEntry {
                mod_id,
                mod_marker: "1.0.0".to_owned(),
            })
            .collect()
    }
}

pub(super) fn handle_modded_status(
    state: &Arc<Mutex<VanillaState>>,
    frame: &RawFrame,
    conn: &ConnState,
    build_json: impl FnOnce(i32) -> String,
) -> bool {
    match frame.packet_id {
        x if x == StatusRequest::ID => {
            if StatusRequest::decode(&frame.payload).is_err() {
                return false;
            }
            let online = i32::try_from(state.lock().map_or(0, |guard| guard.online_players))
                .unwrap_or(i32::MAX);
            let json = build_json(online);
            conn.writer.send(&StatusResponse { json })
        }
        x if x == PingRequest::ID => {
            let Ok(ping) = PingRequest::decode(&frame.payload) else {
                return false;
            };
            conn.writer.send(&PongResponse {
                payload: ping.payload,
            })
        }
        _ => false,
    }
}

pub(super) fn handle_1_7_10_status(
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    frame: &RawFrame,
    conn: &ConnState,
) -> bool {
    handle_modded_status(state, frame, conn, |online| {
        let mods = forge_modinfo_entries(settings.content_registry.as_deref());
        build_1_7_10_status_json(&settings.motd, settings.max_players, online, &mods)
    })
}

pub(super) fn handle_1_7_10_login(
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    frame: &RawFrame,
    conn: &mut ConnState,
) -> bool {
    if frame.packet_id != LoginStart1710C2S::ID {
        return false;
    }
    let Ok(start) = LoginStart1710C2S::decode(&frame.payload) else {
        return false;
    };
    conn.username = start.username;
    conn.player_uuid = offline_player_uuid(&conn.username);

    // Protocol 5 (1.7.10) has no Set Compression packet — framing stays plain.
    if !conn.writer.send(&LoginSuccess1710S2C {
        uuid_dashed: format_uuid_dashed(&conn.player_uuid),
        username: conn.username.clone(),
    }) {
        return false;
    }

    let entity_id = {
        let Ok(mut guard) = state.lock() else {
            return false;
        };
        let id = guard.next_entity_id;
        guard.next_entity_id += 1;
        guard.online_players += 1;
        guard.joins_1_7_10 += 1;
        id
    };
    conn.phase = Phase::Play1710;
    conn.entity_id = Some(entity_id);

    let join = JoinGame1710S2C {
        entity_id,
        gamemode: 0,
        dimension: 0,
        difficulty: 1,
        max_players: u8::try_from(settings.max_players.clamp(0, 255)).unwrap_or(20),
        level_type: "default".to_owned(),
    };
    let spawn = SpawnPosition1710S2C {
        x: settings.spawn_pos.0,
        y: settings.spawn_pos.1,
        z: settings.spawn_pos.2,
    };
    let keep_alive = KeepAlive1710 {
        id: PLAY_KEEP_ALIVE_1710_ID,
    };

    conn.writer.send(&join) && conn.writer.send(&spawn) && conn.writer.send(&keep_alive)
}

pub(super) fn handle_1_7_10_play(
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    frame: &RawFrame,
    conn: &ConnState,
) -> bool {
    match frame.packet_id {
        x if x == KeepAlive1710::ID => {
            if KeepAlive1710::decode(&frame.payload).is_err() {
                return false;
            }
            if let Ok(mut guard) = state.lock() {
                guard.keep_alives_acked += 1;
            }
            true
        }
        x if x == ChatMessage1710C2S::ID => {
            let Ok(chat) = ChatMessage1710C2S::decode(&frame.payload) else {
                return false;
            };
            let trimmed = chat.message.trim();
            let json_data = if trimmed.starts_with('/') {
                if let Ok(mut guard) = state.lock() {
                    guard.chat_commands += 1;
                }
                let reply_text = command_reply(trimmed, state, settings, conn.entity_id);
                format!("{{\"text\":\"{}\"}}", json_escape(&reply_text))
            } else {
                let text = format!("<{}> {}", conn.username, chat.message);
                format!("{{\"text\":\"{}\"}}", json_escape(&text))
            };
            conn.writer.send(&ChatMessage1710S2C { json_data })
        }
        _ => true,
    }
}

pub(super) fn handle_26_x_status(
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    frame: &RawFrame,
    conn: &mut ConnState,
) -> bool {
    match frame.packet_id {
        x if x == StatusRequest::ID => {
            if StatusRequest::decode(&frame.payload).is_err() {
                return false;
            }
            let online = if let Ok(mut guard) = state.lock() {
                if !conn.status_ping_counted {
                    guard.pings_26_x += 1;
                    conn.status_ping_counted = true;
                }
                guard.online_players
            } else {
                0
            };
            // Adapter discovery needs the host protocol, even when the ping is newer.
            conn.writer.send(&StatusResponse {
                json: status_json(online, &settings.motd, settings.max_players),
            })
        }
        x if x == PingRequest::ID => {
            let Ok(ping) = PingRequest::decode(&frame.payload) else {
                return false;
            };
            if !conn.status_ping_counted
                && let Ok(mut guard) = state.lock()
            {
                guard.pings_26_x += 1;
                conn.status_ping_counted = true;
            }
            conn.writer.send(&PongResponse {
                payload: ping.payload,
            })
        }
        _ => false,
    }
}

pub(super) fn handle_legacy_1_12_2_status(
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    frame: &RawFrame,
    conn: &ConnState,
) -> bool {
    handle_modded_status(state, frame, conn, |online| {
        let mods = forge_modinfo_entries(settings.content_registry.as_deref());
        build_1_12_2_status_json(&settings.motd, settings.max_players, online, &mods)
    })
}

pub(super) fn handle_1_20_1_status(
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    frame: &RawFrame,
    conn: &ConnState,
) -> bool {
    handle_modded_status(state, frame, conn, |online| {
        let mods = forge_763_mod_entries(settings.content_registry.as_deref());
        build_1_20_1_status_json(&settings.motd, settings.max_players, online, &mods)
    })
}

pub(super) fn handle_1_20_1_login(
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    frame: &RawFrame,
    conn: &mut ConnState,
) -> bool {
    if frame.packet_id != LoginStart763C2S::ID {
        return false;
    }
    let Ok(start) = LoginStart763C2S::decode(&frame.payload) else {
        return false;
    };
    conn.username = start.username;
    conn.player_uuid = offline_player_uuid(&conn.username);

    if settings.compression_threshold >= 0 {
        if !conn.writer.send(&SetCompression763S2C {
            threshold: settings.compression_threshold,
        }) {
            return false;
        }
        conn.threshold = Some(settings.compression_threshold);
        conn.writer.threshold = conn.threshold;
    }

    if !conn.writer.send(&LoginSuccess763S2C {
        uuid: conn.player_uuid,
        username: conn.username.clone(),
        properties_count: 0,
    }) {
        return false;
    }

    let entity_id = {
        let Ok(mut guard) = state.lock() else {
            return false;
        };
        let id = guard.next_entity_id;
        guard.next_entity_id += 1;
        guard.online_players += 1;
        guard.joins_1_20_1 += 1;
        id
    };
    conn.phase = Phase::Play763;
    conn.entity_id = Some(entity_id);

    let join = LoginPlay763S2C {
        entity_id,
        is_hardcore: false,
        gamemode: 0,
        previous_gamemode: -1,
        dimension_names: vec![
            "minecraft:overworld".to_owned(),
            "minecraft:the_nether".to_owned(),
            "minecraft:the_end".to_owned(),
        ],
        registry_codec_nbt: minimal_1_20_1_registry_codec_nbt(),
        dimension_type: "minecraft:overworld".to_owned(),
        dimension_name: "minecraft:overworld".to_owned(),
        hashed_seed: 0x05EE_D763,
        max_players: settings.max_players,
        view_distance: 10,
        simulation_distance: 10,
        reduced_debug_info: false,
        enable_respawn_screen: true,
        is_debug: false,
        is_flat: false,
        has_death_location: false,
        portal_cooldown: 0,
    };
    let spawn = SetDefaultSpawnPosition763S2C {
        location: WireBlockPos::new(
            settings.spawn_pos.0,
            settings.spawn_pos.1,
            settings.spawn_pos.2,
        ),
        angle: 0.0,
    };
    let pos_look = SynchronizePlayerPosition763S2C {
        x: f64::from(settings.spawn_pos.0) + 0.5,
        y: f64::from(settings.spawn_pos.1.saturating_add(2)),
        z: f64::from(settings.spawn_pos.2) + 0.5,
        yaw: 0.0,
        pitch: 0.0,
        flags: 0,
        teleport_id: 1,
    };
    let keep_alive = KeepAlive763S2C {
        id: PLAY_KEEP_ALIVE_ID,
    };

    conn.writer.send(&join)
        && conn.writer.send(&spawn)
        && conn.writer.send(&pos_look)
        && conn.writer.send(&keep_alive)
}

pub(super) fn handle_1_20_1_play(
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    frame: &RawFrame,
    conn: &ConnState,
) -> bool {
    match frame.packet_id {
        x if x == KeepAlive763C2S::ID => {
            if KeepAlive763C2S::decode(&frame.payload).is_err() {
                return false;
            }
            if let Ok(mut guard) = state.lock() {
                guard.keep_alives_acked += 1;
            }
            true
        }
        x if x == ChatCommand763C2S::ID => {
            let Ok(command) = ChatCommand763C2S::decode(&frame.payload) else {
                return false;
            };
            if let Ok(mut guard) = state.lock() {
                guard.chat_commands += 1;
            }
            let reply_text = command_reply(&command.command, state, settings, conn.entity_id);
            let json_content = format!("{{\"text\":\"{}\"}}", json_escape(&reply_text));
            conn.writer.send(&SystemChat763S2C {
                json_content,
                overlay: false,
            })
        }
        _ => true,
    }
}

pub(super) fn handle_legacy_1_12_2_login(
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    frame: &RawFrame,
    conn: &mut ConnState,
) -> bool {
    if frame.packet_id != LoginStart112C2S::ID {
        return false;
    }
    let Ok(start) = LoginStart112C2S::decode(&frame.payload) else {
        return false;
    };
    conn.username = start.username;
    conn.player_uuid = offline_player_uuid(&conn.username);

    if settings.compression_threshold >= 0 {
        if !conn.writer.send(&SetCompression112S2C {
            threshold: settings.compression_threshold,
        }) {
            return false;
        }
        conn.threshold = Some(settings.compression_threshold);
        conn.writer.threshold = conn.threshold;
    }

    if !conn.writer.send(&LoginSuccess112S2C {
        uuid_dashed: format_uuid_dashed(&conn.player_uuid),
        username: conn.username.clone(),
    }) {
        return false;
    }

    let entity_id = {
        let Ok(mut guard) = state.lock() else {
            return false;
        };
        let id = guard.next_entity_id;
        guard.next_entity_id += 1;
        guard.online_players += 1;
        guard.legacy_1_12_2_joins += 1;
        id
    };
    conn.phase = Phase::Play112;
    conn.entity_id = Some(entity_id);

    let join = JoinGame112S2C {
        entity_id,
        gamemode: 0,
        dimension: 0,
        difficulty: 1,
        max_players: u8::try_from(settings.max_players.clamp(0, 255)).unwrap_or(20),
        level_type: "default".to_owned(),
        reduced_debug_info: false,
    };
    let spawn = SpawnPosition112S2C {
        location: WireBlockPos::new(
            settings.spawn_pos.0,
            settings.spawn_pos.1,
            settings.spawn_pos.2,
        ),
    };
    let pos_look = PlayerPosLook112S2C {
        x: f64::from(settings.spawn_pos.0) + 0.5,
        y: f64::from(settings.spawn_pos.1.saturating_add(2)),
        z: f64::from(settings.spawn_pos.2) + 0.5,
        yaw: 0.0,
        pitch: 0.0,
        flags: 0,
        teleport_id: 1,
    };
    let keep_alive = KeepAlive112S2C {
        id: PLAY_KEEP_ALIVE_ID,
    };

    conn.writer.send(&join)
        && conn.writer.send(&spawn)
        && conn.writer.send(&pos_look)
        && conn.writer.send(&keep_alive)
}

pub(super) fn handle_legacy_1_12_2_play(
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    frame: &RawFrame,
    conn: &ConnState,
) -> bool {
    match frame.packet_id {
        x if x == KeepAlive112C2S::ID => {
            if KeepAlive112C2S::decode(&frame.payload).is_err() {
                return false;
            }
            if let Ok(mut guard) = state.lock() {
                guard.keep_alives_acked += 1;
            }
            true
        }
        x if x == ChatMessage112C2S::ID => {
            let Ok(chat) = ChatMessage112C2S::decode(&frame.payload) else {
                return false;
            };
            let trimmed = chat.message.trim();
            if trimmed.starts_with('/') {
                if let Ok(mut guard) = state.lock() {
                    guard.chat_commands += 1;
                }
                let reply_text = command_reply(trimmed, state, settings, conn.entity_id);
                let json_data = format!("{{\"text\":\"{}\"}}", json_escape(&reply_text));
                conn.writer.send(&ChatMessage112S2C {
                    json_data,
                    position: 1,
                })
            } else {
                let text = format!("<{}> {}", conn.username, chat.message);
                let json_data = format!("{{\"text\":\"{}\"}}", json_escape(&text));
                conn.writer.send(&ChatMessage112S2C {
                    json_data,
                    position: 0,
                })
            }
        }
        _ => true,
    }
}
