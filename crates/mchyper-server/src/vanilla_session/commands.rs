use super::*;

fn parse_target_dimension(raw: &str) -> Option<DimensionId> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "overworld" | "minecraft:overworld" => Some(DimensionId::overworld()),
        "nether" | "the_nether" | "minecraft:the_nether" => Some(DimensionId::the_nether()),
        "end" | "the_end" | "minecraft:the_end" => Some(DimensionId::the_end()),
        _ => {
            if is_valid_namespaced(trimmed) {
                DimensionId::parse(trimmed)
            } else {
                None
            }
        }
    }
}

fn dimension_type_id_for(dim: &DimensionId) -> i32 {
    if dim.namespace == "minecraft" {
        match dim.path.as_str() {
            "overworld" => 0,
            "the_nether" => 1,
            "the_end" => 2,
            _ => 0,
        }
    } else {
        0
    }
}

pub(super) fn ensure_multi_dim(state: &mut VanillaState) -> Option<&mut MultiDimWorld> {
    if !state.multi_dim_attempted {
        state.multi_dim_attempted = true;
        if let Some(dir) = state.multi_dim_world_dir.as_deref()
            && dir.is_dir()
        {
            state.multi_dim = MultiDimWorld::open(dir).ok();
        }
    }
    state.multi_dim.as_mut()
}

fn collect_dim_window_columns(
    state: &mut VanillaState,
    target_dim: &DimensionId,
    dest_chunk: ChunkPos,
) -> Vec<ChunkColumn> {
    let mut columns = Vec::new();
    let mut hydrated_records = Vec::new();
    let window_loaded = {
        let Some(md) = ensure_multi_dim(state) else {
            return columns;
        };
        if md.dimension(target_dim).is_none() {
            return columns;
        }
        if let Err(err) = md.ensure_chunk_window(target_dim, dest_chunk, 1) {
            eprintln!("vanilla session /dim chunk window hydration for {target_dim} failed: {err}");
            return columns;
        }
        if let Some(dim_state) = md.dimension(target_dim) {
            for cz in (dest_chunk.z - 1)..=(dest_chunk.z + 1) {
                for cx in (dest_chunk.x - 1)..=(dest_chunk.x + 1) {
                    if let Some(col) = dim_state.chunks.get(&ChunkPos::new(cx, cz)) {
                        columns.push(col.clone());
                    }
                }
            }
            hydrated_records.extend(dim_state.block_entities.records.values().cloned());
        }
        true
    };
    if window_loaded && !hydrated_records.is_empty() {
        let dirty_keys = state
            .dirty_be_by_dim
            .entry(target_dim.clone())
            .or_default();
        let store = state
            .block_entities_by_dim
            .entry(target_dim.clone())
            .or_default();
        for record in hydrated_records {
            let key = pos_key(record.pos);
            if !dirty_keys.contains(&key) && !store.records.contains_key(&key) {
                store.insert(record);
            }
        }
    }
    columns
}

pub(super) fn handle_dim_command(
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    conn: &mut ConnState,
    command: &str,
) -> bool {
    let target_arg = command.split_whitespace().nth(1).unwrap_or("");
    let Some(target_dim) = parse_target_dimension(target_arg) else {
        let usage = SystemChatMessageS2C::from_plain_text(
            "MC Hyper /dim: usage /dim <overworld|nether|end|namespace:path>",
            false,
        );
        return conn.writer.send(&usage);
    };

    let current_dim = conn.current_dimension.clone();
    let default_pos = [
        f64::from(settings.spawn_pos.0),
        f64::from(settings.spawn_pos.1),
        f64::from(settings.spawn_pos.2),
    ];
    let (current_pos_f64, rot) = state.lock().ok().map_or((default_pos, [0.0_f32, 0.0_f32]), |guard| {
        conn.entity_id
            .and_then(|id| guard.peers.get(&id))
            .map_or((default_pos, [0.0, 0.0]), |peer| (peer.pos, peer.rotation))
    });

    let floor_coord = |v: f64| -> i32 {
        if v.is_finite() {
            #[allow(clippy::cast_possible_truncation)]
            let coord = v.floor() as i32;
            coord
        } else {
            0
        }
    };
    let current_block_pos = BlockPos::new(
        floor_coord(current_pos_f64[0]),
        floor_coord(current_pos_f64[1]),
        floor_coord(current_pos_f64[2]),
    );
    let dest_pos =
        MultiDimWorld::portal_coord_transform(&current_dim, &target_dim, current_block_pos);
    let dest_chunk = dest_pos.chunk();
    let dest_f64 = [
        f64::from(dest_pos.x),
        f64::from(dest_pos.y),
        f64::from(dest_pos.z),
    ];

    conn.current_dimension = target_dim.clone();
    conn.active_container = None;
    conn.active_be = None;
    conn.active_furnace = None;
    conn.active_crafting_window = None;
    conn.next_teleport_id = conn.next_teleport_id.saturating_add(1);
    let teleport_id = conn.next_teleport_id;
    let target_name = target_dim.as_canonical();

    let mut window_columns = Vec::new();
    if let Ok(mut guard) = state.lock() {
        guard.dimension_switches += 1;
        if let Some(entity_id) = conn.entity_id
            && let Some(peer) = guard.peers.get_mut(&entity_id)
        {
            peer.pos = dest_f64;
            if let Some(save) = peer.player_save.as_mut() {
                save.dimension = target_name.clone();
            }
        }
        window_columns = collect_dim_window_columns(&mut guard, &target_dim, dest_chunk);
        if !window_columns.is_empty() {
            guard.dim_chunks_streamed = guard
                .dim_chunks_streamed
                .saturating_add(u64::try_from(window_columns.len()).unwrap_or(u64::MAX));
        }
    }
    let dim_chunk_packets = if window_columns.is_empty() {
        Vec::new()
    } else {
        packets_from_columns_with_table(
            &window_columns,
            dest_chunk,
            target_dim.path != "the_nether",
            conn.plains_id,
            &conn.block_state_table,
        )
    };

    conn.current_chunk = Some(dest_chunk);
    conn.sent_chunks = dim_chunk_packets
        .iter()
        .map(|pkt| ChunkPos::new(pkt.chunk_x, pkt.chunk_z))
        .collect();
    let respawn = RespawnS2C {
        dimension_type: dimension_type_id_for(&target_dim),
        dimension_name: target_name.clone(),
        hashed_seed: 0x05EE_D767,
        gamemode: 0,
        previous_gamemode: -1,
        is_debug: false,
        is_flat: false,
        death_location: None,
        portal_cooldown: 0,
        data_kept: RespawnS2C::KEEP_ATTRIBUTES | RespawnS2C::KEEP_METADATA,
    };
    let center = SetCenterChunk {
        chunk_x: dest_chunk.x,
        chunk_z: dest_chunk.z,
    };
    let sync_pos = SynchronizePlayerPosition {
        x: dest_f64[0],
        y: dest_f64[1],
        z: dest_f64[2],
        yaw: rot[0],
        pitch: rot[1],
        flags: 0,
        teleport_id,
    };
    let confirm = SystemChatMessageS2C::from_plain_text(
        &format!(
            "MC Hyper /dim: switched to {} at ({}, {}, {})",
            target_name, dest_pos.x, dest_pos.y, dest_pos.z
        ),
        false,
    );

    if !(conn.writer.send(&respawn) && conn.writer.send(&center)) {
        return false;
    }
    if !dim_chunk_packets.is_empty() {
        if !conn.writer.send(&ChunkBatchStartS2C) {
            return false;
        }
        for pkt in &dim_chunk_packets {
            if !conn.writer.send(pkt) {
                return false;
            }
        }
        if !conn.writer.send(&ChunkBatchFinishedS2C {
            batch_size: i32::try_from(dim_chunk_packets.len()).unwrap_or(i32::MAX),
        }) {
            return false;
        }
    }
    conn.writer.send(&sync_pos) && conn.writer.send(&confirm)
}

/// Outbound Survival sync packets emitted by a chat command.
#[derive(Default)]
pub(super) struct CommandEffects {
    pub(super) health: Option<SetHealthS2C>,
    pub(super) slots: Vec<ContainerSetSlotS2C>,
}

/// Normalizes an item id argument to a known vanilla 1.21.1 item/block or
/// a negotiated modded item present in `item_table` (exact `FrozenRegistryPayload`
/// protocol table for this connection).
pub(super) fn normalize_item_for_table(arg: &str, item_table: &ItemProtocolTable) -> Option<String> {
    let lower = arg.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    let name = if lower.contains(':') {
        lower
    } else {
        format!("minecraft:{lower}")
    };
    if item_table.lookup(&name).is_some()
        || (name.starts_with("minecraft:")
            && (vanilla_item_protocol_id(&name).is_some() || lookup_default_state_id(&name) > 0))
    {
        Some(name)
    } else {
        None
    }
}

/// Normalizes an item id argument to `minecraft:<item>` when it resolves to
/// a known vanilla 1.21.1 item or placeable block.
pub(super) fn normalize_minecraft_item(arg: &str) -> Option<String> {
    normalize_item_for_table(arg, &ItemProtocolTable::vanilla())
}

pub(super) fn slot_sync_for_stack(
    state: &mut VanillaState,
    inv_idx: usize,
    stack: Option<(String, u32)>,
) -> ContainerSetSlotS2C {
    slot_sync_for_stack_with_table(state, None, inv_idx, stack)
}

pub(super) fn slot_sync_for_stack_with_table(
    state: &mut VanillaState,
    item_table: Option<&ItemProtocolTable>,
    inv_idx: usize,
    stack: Option<(String, u32)>,
) -> ContainerSetSlotS2C {
    let slot = container_slot_for_inventory(inv_idx);
    match stack.filter(|(item_id, count)| *count > 0 && !item_id.is_empty()) {
        Some((item_id, count)) => {
            let wire_id = item_table
                .and_then(|table| table.lookup(&item_id))
                .unwrap_or_else(|| resolve_or_register_wire_item_id(state, &item_id));
            ContainerSetSlotS2C {
                window_id: 0,
                state_id: 0,
                slot,
                item_count: i32::try_from(count).unwrap_or(i32::MAX),
                item_id: Some(wire_id),
            }
        }
        None => ContainerSetSlotS2C {
            window_id: 0,
            state_id: 0,
            slot,
            item_count: 0,
            item_id: None,
        },
    }
}

pub(super) fn inventory_changes(
    before: &[Option<SurvivalItemStack>; 36],
    after: &[Option<SurvivalItemStack>; 36],
) -> Vec<(usize, Option<(String, u32)>)> {
    let pair = |slot: &Option<SurvivalItemStack>| {
        slot.as_ref()
            .filter(|s| !s.is_empty())
            .map(|s| (s.item_id.clone(), s.count))
    };
    before
        .iter()
        .zip(after.iter())
        .enumerate()
        .filter_map(|(idx, (b, a))| {
            let bp = pair(b);
            let ap = pair(a);
            (bp != ap).then_some((idx, ap))
        })
        .collect()
}

/// Handles live Survival chat commands (`/eat`, `/give`, `/furnace`),
/// returning the chat reply and any `SetHealthS2C` / `ContainerSetSlotS2C`
/// packets the 1.21.1 connection should send.
pub(super) fn survival_command(
    command: &str,
    state: &Arc<Mutex<VanillaState>>,
    entity_id: Option<i32>,
    item_table: &ItemProtocolTable,
) -> (String, CommandEffects) {
    let mut parts = command.split_whitespace();
    let token = parts
        .next()
        .unwrap_or("")
        .trim_start_matches('/')
        .to_ascii_lowercase();
    match token.as_str() {
        "craft" => {
            let arg = parts.next().unwrap_or("").to_ascii_lowercase();
            let recipe = if arg == "table" { "crafting_table" } else { &arg };
            let mut effects = CommandEffects::default();
            if recipe.is_empty() {
                return ("[MC Hyper] /craft failed: usage /craft <planks|sticks|table|furnace|chest|torches>".to_owned(), effects);
            }
            let Ok(mut guard) = state.lock() else {
                return (format!("[MC Hyper] /craft {recipe} failed: state locked"), effects);
            };
            let Some(player) = entity_id.and_then(|id| guard.survival.players.get_mut(&id)) else {
                return (format!("[MC Hyper] /craft {recipe} failed: no survival player"), effects);
            };
            let before = player.total_item_count();
            let inventory = player.inventory.clone();
            let Some(out) = player.craft_shaped_or_shapeless(recipe) else {
                return (format!("[MC Hyper] /craft {recipe} failed: missing ingredients (inventory unchanged, items={before})"), effects);
            };
            let after = player.total_item_count();
            for (idx, stack) in inventory_changes(&inventory, &player.inventory) {
                effects.slots.push(slot_sync_for_stack_with_table(
                    &mut guard, Some(item_table), idx, stack,
                ));
            }
            (format!("[MC Hyper] /craft {recipe}: crafted {}x{} (items {before}->{after})", out.item_id, out.count), effects)
        }
        "eat" => {
            let Some(id) = entity_id else {
                return (
                    "[MC Hyper] /eat: no survival player".to_owned(),
                    CommandEffects::default(),
                );
            };
            let mut effects = CommandEffects::default();
            let reply = state.lock().map_or_else(
                |_| "[MC Hyper] /eat: state locked".to_owned(),
                |mut guard| match guard.survival.eat_food(id) {
                    Ok(result) => {
                        let Some((health, held_slot, held_stack)) =
                            guard.survival.players.get(&id).map(|player| {
                                let held = player.held_slot;
                                let stack = player
                                    .inventory
                                    .get(held)
                                    .and_then(Option::as_ref)
                                    .filter(|s| !s.is_empty())
                                    .map(|s| (s.item_id.clone(), s.count));
                                (player.health, held, stack)
                            })
                        else {
                            return "[MC Hyper] /eat: no survival player".to_owned();
                        };
                        let packet = SetHealthS2C {
                            health,
                            food: result.food,
                            saturation: result.saturation,
                        };
                        effects.health = Some(packet);
                        if let Some(peer) = guard.peers.get_mut(&id) {
                            peer.health = packet.health;
                        }
                        effects
                            .slots
                            .push(slot_sync_for_stack(&mut guard, held_slot, held_stack));
                        format!(
                            "[MC Hyper] /eat: ate {} food={}/20 sat={:.1} hp={:.1}",
                            result.item_id, result.food, result.saturation, health
                        )
                    }
                    Err(reason) => format!("[MC Hyper] /eat: {reason}"),
                },
            );
            (reply, effects)
        }
        "give" => {
            let item_arg = parts.next().unwrap_or("");
            let count_arg = parts.next();
            let Some(item_name) = normalize_item_for_table(item_arg, item_table) else {
                return (
                    format!(
                        "[MC Hyper] /give failed: invalid item '{}'",
                        item_arg.trim()
                    ),
                    CommandEffects::default(),
                );
            };
            let count = match count_arg {
                None => 1_u32,
                Some(raw) => match raw.parse::<u32>() {
                    Ok(n) if (1..=64).contains(&n) => n,
                    _ => {
                        return (
                            "[MC Hyper] /give failed: count must be 1..=64".to_owned(),
                            CommandEffects::default(),
                        );
                    }
                },
            };
            let Some(id) = entity_id else {
                return (
                    "[MC Hyper] /give failed: no survival player".to_owned(),
                    CommandEffects::default(),
                );
            };
            let mut effects = CommandEffects::default();
            let reply = state.lock().map_or_else(
                |_| "[MC Hyper] /give failed: state locked".to_owned(),
                |mut guard| {
                    let outcome = {
                        let Some(player) = guard.survival.players.get_mut(&id) else {
                            return "[MC Hyper] /give failed: no survival player".to_owned();
                        };
                        let backup = player.clone();
                        let before = player.total_item_count();
                        if player
                            .add_item(SurvivalItemStack::new(item_name.clone(), count))
                            .is_some()
                        {
                            *player = backup;
                            return "[MC Hyper] /give failed: inventory full".to_owned();
                        }
                        let after = player.total_item_count();
                        let changes = inventory_changes(&backup.inventory, &player.inventory);
                        (changes, before, after)
                    };
                    let (changes, before, after) = outcome;
                    for (idx, stack) in changes {
                        effects.slots.push(slot_sync_for_stack_with_table(
                            &mut guard,
                            Some(item_table),
                            idx,
                            stack,
                        ));
                    }
                    format!(
                        "[MC Hyper] /give: gave {count}x{item_name} (items {before}->{after})"
                    )
                },
            );
            (reply, effects)
        }
        "furnace" => {
            let sub = parts.next().unwrap_or("").to_ascii_lowercase();
            let Some(id) = entity_id else {
                return (
                    "[MC Hyper] /furnace failed: no survival player".to_owned(),
                    CommandEffects::default(),
                );
            };
            let mut effects = CommandEffects::default();
            let reply = state.lock().map_or_else(
                |_| "[MC Hyper] /furnace failed: state locked".to_owned(),
                |mut guard| {
                    let Some(pos) = guard.survival.players.get(&id).map(|p| p.pos) else {
                        return "[MC Hyper] /furnace failed: no survival player".to_owned();
                    };
                    let feet = BlockPos::new(
                        floor_i32(pos[0]),
                        floor_i32(pos[1]),
                        floor_i32(pos[2]),
                    );
                    match sub.as_str() {
                        "load" => {
                            let input_arg = parts.next().unwrap_or("");
                            let fuel_arg = parts.next().unwrap_or("");
                            let Some(input_name) = normalize_minecraft_item(input_arg) else {
                                return format!(
                                    "[MC Hyper] /furnace load failed: invalid input item '{}'",
                                    input_arg.trim()
                                );
                            };
                            let Some(fuel_name) = normalize_minecraft_item(fuel_arg) else {
                                return format!(
                                    "[MC Hyper] /furnace load failed: invalid fuel item '{}'",
                                    fuel_arg.trim()
                                );
                            };
                            let furnace = guard.survival.furnace_or_insert(feet);
                            furnace.input = Some(SurvivalItemStack::new(input_name.clone(), 1));
                            furnace.fuel = Some(SurvivalItemStack::new(fuel_name.clone(), 1));
                            format!(
                                "[MC Hyper] /furnace load: at ({},{},{}) input={} fuel={}",
                                feet.x, feet.y, feet.z, input_name, fuel_name
                            )
                        }
                        "status" => match guard.survival.furnaces.get(&feet) {
                            Some(f) => format!(
                                "[MC Hyper] /furnace status: at ({},{},{}) input={} fuel={} output={} output_count={} burn={}/{} cook={}/{}",
                                feet.x,
                                feet.y,
                                feet.z,
                                f.input
                                    .as_ref()
                                    .map_or("empty", |s| s.item_id.as_str()),
                                f.fuel.as_ref().map_or("empty", |s| s.item_id.as_str()),
                                f.output
                                    .as_ref()
                                    .map_or("empty", |s| s.item_id.as_str()),
                                f.output.as_ref().map_or(0, |s| s.count),
                                f.burn_ticks_remaining,
                                f.burn_ticks_total,
                                f.cook_ticks,
                                f.cook_ticks_total,
                            ),
                            None => format!(
                                "[MC Hyper] /furnace status: at ({},{},{}) input=empty fuel=empty output=empty output_count=0 burn=0/0 cook=0/200",
                                feet.x, feet.y, feet.z
                            ),
                        },
                        "take" => {
                            let output = guard
                                .survival
                                .furnaces
                                .get(&feet)
                                .and_then(|f| f.output.clone())
                                .filter(|s| !s.is_empty());
                            let Some(output) = output else {
                                return format!(
                                    "[MC Hyper] /furnace take failed: no smelted output at ({},{},{})",
                                    feet.x, feet.y, feet.z
                                );
                            };
                            let outcome = {
                                let Some(player) = guard.survival.players.get_mut(&id) else {
                                    return "[MC Hyper] /furnace take failed: no survival player"
                                        .to_owned();
                                };
                                let backup = player.clone();
                                let before = player.total_item_count();
                                let leftover = player.add_item(output.clone());
                                let leftover_count =
                                    leftover.as_ref().map_or(0, |s| s.count);
                                let taken = output.count.saturating_sub(leftover_count);
                                if taken == 0 {
                                    *player = backup;
                                    return "[MC Hyper] /furnace take failed: inventory full"
                                        .to_owned();
                                }
                                let after = player.total_item_count();
                                let changes =
                                    inventory_changes(&backup.inventory, &player.inventory);
                                (leftover.filter(|s| !s.is_empty()), taken, before, after, changes)
                            };
                            let (leftover, taken, before, after, changes) = outcome;
                            if let Some(furnace) = guard.survival.furnaces.get_mut(&feet) {
                                furnace.output = leftover;
                            }
                            for (idx, stack) in changes {
                                effects
                                    .slots
                                    .push(slot_sync_for_stack(&mut guard, idx, stack));
                            }
                            format!(
                                "[MC Hyper] /furnace take: took {}x{} (items {}->{})",
                                taken, output.item_id, before, after
                            )
                        }
                        other => format!(
                            "[MC Hyper] /furnace failed: usage /furnace <load <input> <fuel>|status|take> (got '{other}')"
                        ),
                    }
                },
            );
            (reply, effects)
        }
        _ => (String::new(), CommandEffects::default()),
    }
}

pub(super) fn command_reply_with_effects(
    command: &str,
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    entity_id: Option<i32>,
    item_table: &ItemProtocolTable,
) -> (String, CommandEffects) {
    let token = command
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim_start_matches('/')
        .to_ascii_lowercase();
    if matches!(token.as_str(), "craft" | "eat" | "give" | "furnace") {
        survival_command(command, state, entity_id, item_table)
    } else {
        (
            command_reply(command, state, settings, entity_id),
            CommandEffects::default(),
        )
    }
}

/// Builds the `SystemChatMessageS2C` reply text for one chat
/// command: built-ins `/tps`, `/profiler`, `/spark`, `/entities`,
/// `/mc-hyper`, `/plugins`, `/recipes` first, then any loaded-plugin
/// handler, then the historical echo fallback.
pub(super) fn command_reply(
    command: &str,
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    entity_id: Option<i32>,
) -> String {
    let mut parts = command.split_whitespace();
    let token = parts
        .next()
        .unwrap_or("")
        .trim_start_matches('/')
        .to_ascii_lowercase();
    match token.as_str() {
        "tps" => {
            let (line, window_ticks, live_ticks) = state.lock().map_or_else(
                |_| (TickTelemetry::new(1).format_tps_line(), 0, 0),
                |guard| {
                    let snap = guard.telemetry.snapshot(1);
                    (
                        guard.telemetry.format_tps_line(),
                        snap.window_ticks,
                        guard.live_ticks_executed,
                    )
                },
            );
            format!("MC Hyper /tps: {line} | ticks={window_ticks} live_ticks={live_ticks}")
        }
        "profiler" | "spark" => state.lock().map_or_else(
            |_| format_profiler_reply(&TickTelemetry::new(1), 0, None),
            |guard| {
                let entity_stats = if guard.entity_sim.is_empty() {
                    None
                } else {
                    let alive = guard.entity_sim.alive.iter().filter(|&&a| a).count();
                    Some((alive, guard.total_entity_moves, guard.total_entity_f10_skips))
                };
                format_profiler_reply(&guard.telemetry, guard.live_ticks_executed, entity_stats)
            },
        ),
        "entities" => state.lock().map_or_else(
            |_| "MC Hyper /entities: alive=0 moved=0 f10_skips=0 skip_pct=0.0%".to_owned(),
            |guard| format_entities_reply(&guard),
        ),
        "mods" => state.lock().map_or_else(
            |_| {
                "[MC Hyper] /mods: jars=0 classes=0 targets=0 active=0 ticks=0 ok=0 fail=0 lazy_classes=0 entries=0 configs=0 native_compiled=0 native_hits=0"
                    .to_owned()
            },
            |guard| {
                let stats = guard.mod_be_ticker.stats();
                let lazy_classes = guard.mod_be_ticker.lazy_loaded_class_count();
                let entries = guard.mod_be_ticker.registered_mod_entries_count();
                let configs = guard.mod_be_ticker.registered_server_configs().len();
                let (native_compiled, native_hits, _native_misses) =
                    guard.mod_be_ticker.native_exec_stats();
                format!(
                    "[MC Hyper] /mods: jars={} classes={} targets={} active={} ticks={} ok={} fail={} lazy_classes={} entries={} configs={} native_compiled={} native_hits={}",
                    stats.loaded_jars,
                    stats.loaded_classes,
                    stats.discovered_tick_targets,
                    stats.active_instances,
                    stats.total_ticks_executed,
                    stats.total_succeeded,
                    stats.total_failed,
                    lazy_classes,
                    entries,
                    configs,
                    native_compiled,
                    native_hits
                )
            },
        ),
        "mc-hyper" => "[MC Hyper] /mc-hyper: pure-Rust zero-JVM Minecraft 1.21.1".to_string(),
        "plugins" => {
            if settings.plugin_commands.is_empty() {
                "[MC Hyper] /plugins: none loaded (built-in: tps, mc-hyper, plugins)".to_string()
            } else {
                let mut responses: Vec<String> =
                    settings.plugin_commands.values().cloned().collect();
                responses.sort();
                responses.dedup();
                format!(
                    "[MC Hyper] /plugins: {} plugin command(s): {}",
                    responses.len(),
                    responses.join(", ")
                )
            }
        }
        "recipes" => {
            let query = parts.next().unwrap_or("").trim();
            if query.is_empty() {
                "[MC Hyper] /recipes <item_id>: provide an item id".to_string()
            } else if let (Some(registry), Some(index)) =
                (settings.content_registry.as_deref(), settings.recipe_index.as_deref())
            {
                let result_hits = index.lookup_by_result(query);
                if !result_hits.is_empty() {
                    let first = &registry.recipes[result_hits[0]];
                    format!(
                        "[MC Hyper] /recipes {query}: {} recipe(s), first={} (type={}, result={}x{})",
                        result_hits.len(),
                        first.id,
                        first.recipe_type,
                        first.result_item,
                        first.result_count,
                    )
                } else {
                    let ing_hits = index.lookup_by_ingredient(query);
                    if !ing_hits.is_empty() {
                        let first = &registry.recipes[ing_hits[0]];
                        format!(
                            "[MC Hyper] /recipes {query}: {} ingredient recipe(s), first={} (result={})",
                            ing_hits.len(),
                            first.id,
                            first.result_item,
                        )
                    } else {
                        format!("[MC Hyper] /recipes {query}: 0 recipe(s)")
                    }
                }
            } else {
                format!("[MC Hyper] /recipes {query}: 0 recipe(s) (no pack content registry)")
            }
        }
        "inv" => {
            let Some(id) = entity_id else {
                return "[MC Hyper] /inv failed: no survival player".to_owned();
            };
            state.lock().map_or_else(
                |_| "[MC Hyper] /inv failed: state locked".to_owned(),
                |guard| match guard.survival.players.get(&id) {
                    Some(p) => {
                        let stacks: Vec<String> = p
                            .inventory
                            .iter()
                            .flatten()
                            .filter(|s| !s.is_empty())
                            .map(|s| format!("{}x{}", s.item_id, s.count))
                            .collect();
                        let non_empty = stacks.len();
                        let detail = if stacks.is_empty() {
                            "empty".to_owned()
                        } else {
                            stacks.join(", ")
                        };
                        format!(
                            "[MC Hyper] /inv: health={:.1} food={} items={} slots={} [{}]",
                            p.health,
                            p.food,
                            p.total_item_count(),
                            non_empty,
                            detail
                        )
                    }
                    None => "[MC Hyper] /inv failed: no survival player".to_owned(),
                },
            )
        }
        "smelt" => {
            let Some(id) = entity_id else {
                return "[MC Hyper] /smelt failed: no survival player".to_owned();
            };
            state.lock().map_or_else(
                |_| "[MC Hyper] /smelt failed: state locked".to_owned(),
                |mut guard| {
                    let Some(pos) = guard
                        .survival
                        .players
                        .get(&id)
                        .map(|p| p.pos)
                    else {
                        return "[MC Hyper] /smelt failed: no survival player".to_owned();
                    };
                    let feet = BlockPos::new(
                        floor_i32(pos[0]),
                        floor_i32(pos[1]),
                        floor_i32(pos[2]),
                    );
                    let has_iron = guard
                        .survival
                        .players
                        .get(&id)
                        .is_some_and(|p| p.count_of("minecraft:raw_iron") > 0);
                    if !has_iron {
                        let f: &FurnaceState = guard.survival.furnaces.get(&feet).map_or_else(
                            || {
                                static EMPTY_FURNACE: std::sync::OnceLock<FurnaceState> =
                                    std::sync::OnceLock::new();
                                EMPTY_FURNACE.get_or_init(FurnaceState::new)
                            },
                            |f| f,
                        );
                        return format!(
                            "[MC Hyper] /smelt failed: no raw_iron (furnace at ({},{},{}) input={} fuel={} output={})",
                            feet.x,
                            feet.y,
                            feet.z,
                            f.input.as_ref().map_or("empty".into(), |s| s.item_id.clone()),
                            f.fuel.as_ref().map_or("empty".into(), |s| s.item_id.clone()),
                            f.output.as_ref().map_or("empty".into(), |s| s.item_id.clone()),
                        );
                    }
                    // Load one raw_iron + first available fuel, then
                    // report the furnace at the player's feet.
                    if let Some(player) = guard.survival.players.get_mut(&id) {
                        player.remove_item("minecraft:raw_iron", 1);
                    }
                    let mut fuel_name: Option<String> = None;
                    if let Some(player) = guard.survival.players.get_mut(&id) {
                        for cand in [
                            "minecraft:coal",
                            "minecraft:charcoal",
                            "minecraft:stick",
                            "minecraft:oak_planks",
                        ] {
                            if player.count_of(cand) > 0 {
                                player.remove_item(cand, 1);
                                fuel_name = Some(cand.to_owned());
                                break;
                            }
                        }
                    }
                    let furnace = guard.survival.furnace_or_insert(feet);
                    if let Some(slot) = furnace.input.as_mut() {
                        slot.count += 1;
                    } else {
                        furnace.input =
                            Some(SurvivalItemStack::new("minecraft:raw_iron", 1));
                    }
                    if let Some(fuel) = fuel_name {
                        if let Some(slot) = furnace.fuel.as_mut() {
                            slot.count += 1;
                        } else {
                            furnace.fuel = Some(SurvivalItemStack::new(fuel, 1));
                        }
                    }
                    format!(
                        "[MC Hyper] /smelt: furnace at ({},{},{}) input={} fuel={} output={} burn={} cook={}",
                        feet.x,
                        feet.y,
                        feet.z,
                        furnace.input.as_ref().map_or("empty".into(), |s| s.item_id.clone()),
                        furnace.fuel.as_ref().map_or("empty".into(), |s| s.item_id.clone()),
                        furnace.output.as_ref().map_or("empty".into(), |s| s.item_id.clone()),
                        furnace.burn_ticks_remaining,
                        furnace.cook_ticks,
                    )
                },
            )
        }
        "time" => state.lock().map_or_else(
            |_| "[MC Hyper] /time failed: state locked".to_owned(),
            |guard| {
                let clock = &guard.survival.clock;
                format!(
                    "[MC Hyper] /time: world_age={} time_of_day={} {}",
                    clock.world_age,
                    clock.time_of_day,
                    if clock.is_night() { "night" } else { "day" }
                )
            },
        ),
        "craft" | "eat" | "give" | "furnace" => {
            survival_command(command, state, entity_id, &ItemProtocolTable::vanilla()).0
        }
        _ => match settings.plugin_commands.get(&token) {
            Some(response) => format!("{response} (/{token} via MC Hyper plugin bridge)"),
            None => format!("command received: {command}"),
        },
    }
}

pub(super) fn format_entities_reply(state: &VanillaState) -> String {
    let alive = state.entity_sim.alive.iter().filter(|&&a| a).count();
    let moved = state.total_entity_moves;
    let skips = state.total_entity_f10_skips;
    let skip_pct = state.last_entity_report.map_or(0.0, |report| {
        let total_checks = report.path_skips_f10.saturating_add(report.path_evals);
        if total_checks == 0 {
            0.0
        } else {
            (report.path_skips_f10 as f64 / total_checks as f64) * 100.0
        }
    });
    format!(
        "MC Hyper /entities: alive={alive} moved={moved} f10_skips={skips} skip_pct={skip_pct:.1}%"
    )
}

pub(super) fn format_profiler_reply(
    telemetry: &TickTelemetry,
    live_ticks: u64,
    entity_stats: Option<(usize, u64, u64)>,
) -> String {
    let snap = telemetry.snapshot(3);
    let top_chunks = if snap.top_hotspots.is_empty() {
        "none".to_owned()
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
    let entity_suffix = entity_stats.map_or_else(String::new, |(alive, moved, f10_skips)| {
        format!(" entities(alive={alive} moved={moved} f10_skips={f10_skips})")
    });
    format!(
        "MC Hyper profiler: tps={:.2} p50={:.2}ms p95={:.2}ms subsystems(islands={}us mods={}us net={}us save={}us) lighting_us={} top_chunks=[{}] ticks={} live_ticks={}{}",
        snap.tps,
        snap.p50_mspt,
        snap.p95_mspt,
        snap.subsystem_avg_us.world_islands_us,
        snap.subsystem_avg_us.native_mods_us,
        snap.subsystem_avg_us.network_us,
        snap.subsystem_avg_us.save_flush_us,
        snap.subsystem_avg_us.lighting_us,
        top_chunks,
        snap.window_ticks,
        live_ticks,
        entity_suffix,
    )
}
