use super::*;

pub(super) fn handle_play_frame(
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    frame: &RawFrame,
    conn: &mut ConnState,
) -> bool {
    match frame.packet_id {
        x if x == ConfirmTeleportationC2S::ID => {
            trace_wire(format!(
                "ConfirmTeleportation user={} len={}",
                conn.username,
                frame.payload.len()
            ));
            if ConfirmTeleportationC2S::decode(&frame.payload).is_err() {
                return false;
            }
            if let Ok(mut guard) = state.lock() {
                guard.teleports_confirmed += 1;
            }
            true
        }
        x if x == ChunkBatchReceivedC2S::ID => {
            trace_wire(format!(
                "ChunkBatchReceived user={} len={}",
                conn.username,
                frame.payload.len()
            ));
            if ChunkBatchReceivedC2S::decode(&frame.payload).is_err() {
                return false;
            }
            if let Ok(mut guard) = state.lock() {
                guard.chunk_batches_acked += 1;
            }
            true
        }
        x if x == PlayKeepAliveC2S::ID => {
            trace_wire(format!(
                "KeepAlive user={} len={}",
                conn.username,
                frame.payload.len()
            ));
            if PlayKeepAliveC2S::decode(&frame.payload).is_err() {
                return false;
            }
            if let Ok(mut guard) = state.lock() {
                guard.keep_alives_acked += 1;
            }
            true
        }
        x if x == SetPlayerPositionC2S::ID => {
            let Ok(pkt) = SetPlayerPositionC2S::decode(&frame.payload) else {
                return false;
            };
            trace_player_pos(conn, pkt.x, pkt.y, pkt.z, pkt.on_ground);
            if !update_pose_and_broadcast(
                state,
                settings,
                conn,
                Some([pkt.x, pkt.y, pkt.z]),
                None,
                pkt.on_ground,
            ) {
                return false;
            }
            stream_walk_chunks(state, conn, chunk_pos_for_world(pkt.x, pkt.z), settings.view_distance)
        }
        x if x == SetPlayerPositionAndRotationC2S::ID => {
            let Ok(pkt) = SetPlayerPositionAndRotationC2S::decode(&frame.payload) else {
                return false;
            };
            trace_player_pos(conn, pkt.x, pkt.y, pkt.z, pkt.on_ground);
            if !update_pose_and_broadcast(
                state,
                settings,
                conn,
                Some([pkt.x, pkt.y, pkt.z]),
                Some([pkt.yaw, pkt.pitch]),
                pkt.on_ground,
            ) {
                return false;
            }
            stream_walk_chunks(state, conn, chunk_pos_for_world(pkt.x, pkt.z), settings.view_distance)
        }
        x if x == SetPlayerRotationC2S::ID => {
            let Ok(pkt) = SetPlayerRotationC2S::decode(&frame.payload) else {
                return false;
            };
            update_pose_and_broadcast(
                state,
                settings,
                conn,
                None,
                Some([pkt.yaw, pkt.pitch]),
                pkt.on_ground,
            )
        }
        x if x == SetHeldItemC2S::ID => {
            let Ok(pkt) = SetHeldItemC2S::decode(&frame.payload) else {
                return false;
            };
            if let Some(entity_id) = conn.entity_id
                && let Ok(mut guard) = state.lock()
            {
                if let Some(peer) = guard.peers.get_mut(&entity_id) {
                    peer.selected_item_slot = i32::from(pkt.slot);
                }
                if let Ok(slot) = usize::try_from(pkt.slot)
                    && slot < 9
                    && let Some(sp) = guard.survival.players.get_mut(&entity_id)
                {
                    sp.held_slot = slot;
                }
            }
            true
        }
        x if x == ChatMessageC2S::ID => {
            let Ok(chat) = ChatMessageC2S::decode(&frame.payload) else {
                return false;
            };
            let msg = SystemChatMessageS2C::from_plain_text(
                &format!("<{}> {}", conn.username, chat.message),
                false,
            );
            if settings.multiplayer_visibility {
                let writers: Vec<PeerWriter> = {
                    let Ok(guard) = state.lock() else {
                        return false;
                    };
                    guard.peers.values().map(|p| p.writer.clone()).collect()
                };
                for writer in &writers {
                    if !writer.send(&msg) {
                        eprintln!("multiplayer chat broadcast to peer failed");
                    }
                }
                true
            } else {
                conn.writer.send(&msg)
            }
        }
        x if x == PlayerActionC2S::ID => {
            let op_start = Instant::now();
            let Ok(action) = PlayerActionC2S::decode(&frame.payload) else {
                return false;
            };
            let block_pos = BlockPos::new(action.location.x, action.location.y, action.location.z);
            let chunk = block_pos.chunk();
            // Previous block name BEFORE replacing with air, for the
            // live Survival drop (stone -> cobblestone, etc.).
            let old_block_name = if action.status == 2 {
                state
                    .lock()
                    .ok()
                    .and_then(|g| block_name_at(&g, &conn.current_dimension, block_pos))
            } else {
                None
            };
            let mut survival_spawn: Option<SpawnEntityS2C> = None;
            let mut survival_spawn_writers: Vec<PeerWriter> = Vec::new();
            let mut tool_slot_sync: Option<ContainerSetSlotS2C> = None;
            if action.status == 2 {
                apply_block_change(
                    state,
                    &conn.current_dimension,
                    action.location,
                    BREAK_BLOCK_STATE,
                );
                if settings.save_world {
                    record_block_mutation(
                        state,
                        &conn.current_dimension,
                        BlockMutation::plain(block_pos, "minecraft:air"),
                    );
                }
            }
            if let Ok(mut guard) = state.lock() {
                if action.status == 2 && conn.current_dimension == DimensionId::overworld() {
                    guard.entity_sim.set_obstacle(
                        action.location.x,
                        action.location.y,
                        action.location.z,
                        false,
                    );
                }
                let lighting_us = if action.status == 2 {
                    apply_incremental_lighting_edit(
                        &mut guard,
                        &conn.current_dimension,
                        block_pos,
                        "minecraft:air",
                    )
                } else {
                    0
                };
                let cost_us = u64::try_from(op_start.elapsed().as_micros())
                    .unwrap_or(u64::MAX)
                    .max(1);
                let world_islands_us = cost_us.saturating_sub(lighting_us);
                guard.record_chunk_activity(&conn.current_dimension, chunk, cost_us);
                guard.record_internal_tick(world_islands_us, 0, 0, lighting_us, 0);
                if action.status == 2
                    && conn.current_dimension == DimensionId::overworld()
                    && let Some(old_name) = old_block_name.as_deref()
                {
                    let held_tool = conn.entity_id.and_then(|eid| {
                        guard.survival.players.get(&eid).and_then(|player| {
                            player
                                .held_stack()
                                .filter(|stack| stack.max_durability().is_some())
                                .map(|stack| stack.item_id.clone())
                        })
                    });
                    // Bare-hand breaks keep their existing survival drop
                    // behavior; a real held tool must meet the harvest tier.
                    let harvest_allowed = held_tool
                        .as_deref()
                        .is_none_or(|tool| can_harvest(Some(tool), old_name));
                    let jar_drop = settings
                        .content_registry
                        .as_deref()
                        .and_then(|reg| reg.block_drops.get(old_name))
                        .and_then(|rules| rules.first())
                        .map(|rule| {
                            mchyper_world::survival::ItemStack::new(
                                rule.item_id.clone(),
                                rule.min_count.max(1),
                            )
                        });
                    let drop_id_opt = if harvest_allowed {
                        if let Some(stack) = jar_drop {
                            Some(guard.survival.break_block_with_drop(block_pos, stack))
                        } else {
                            guard.survival.break_block(block_pos, old_name)
                        }
                    } else {
                        None
                    };
                    if let Some(drop_id) = drop_id_opt
                        && let Some(drop) =
                            guard.survival.drops.iter().find(|d| d.entity_id == drop_id)
                    {
                        let mut uuid = [0u8; 16];
                        uuid[12..].copy_from_slice(&drop_id.to_be_bytes());
                        survival_spawn = Some(SpawnEntityS2C {
                            entity_id: drop_id,
                            entity_uuid: uuid,
                            // 1.21.1 entity_type registry: item = 58, goat = 49.
                            entity_type: 58,
                            x: drop.pos[0],
                            y: drop.pos[1],
                            z: drop.pos[2],
                            pitch: 0,
                            yaw: 0,
                            head_yaw: 0,
                            data: 0,
                            vel_x: 0,
                            vel_y: 0,
                            vel_z: 0,
                        });
                        if settings.survival_broadcasts || conn.saw_real_client_config {
                            survival_spawn_writers =
                                guard.peers.values().map(|p| p.writer.clone()).collect();
                        }
                    }
                }
                if action.status == 2 {
                    guard.mod_be_ticker.remove_live_instance(BlockPos::new(
                        action.location.x,
                        action.location.y,
                        action.location.z,
                    ));
                }
                if action.status == 2
                    && let Some(entity_id) = conn.entity_id
                    && let Some(held_slot) = guard.survival.players.get(&entity_id).and_then(
                        |player| {
                            player
                                .held_stack()
                                .filter(|stack| stack.max_durability().is_some())
                                .map(|_| player.held_slot)
                        },
                    )
                    && guard.survival.damage_held_tool(entity_id).is_some()
                {
                    let remaining = guard.survival.players.get(&entity_id).and_then(|player| {
                        player
                            .inventory
                            .get(held_slot)
                            .and_then(Option::as_ref)
                            .filter(|stack| !stack.is_empty())
                            .map(|stack| (stack.item_id.clone(), stack.count))
                    });
                    tool_slot_sync =
                        Some(slot_sync_for_stack(&mut guard, held_slot, remaining));
                }
            }
            // Status 2 = finish destroy (block break -> air, state 0).
            // Other statuses are acknowledged without a block change.
            let ack_ok = if action.status == 2 {
                conn.writer.send_pair(
                    &AcknowledgeBlockChangeS2C {
                        sequence: action.sequence,
                    },
                    &BlockUpdate {
                        pos: action.location,
                        block_state_id: BREAK_BLOCK_STATE,
                    },
                )
            } else {
                conn.writer.send(&AcknowledgeBlockChangeS2C {
                    sequence: action.sequence,
                })
            };
            if ack_ok
                && let Some(spawn) = survival_spawn.as_ref()
            {
                for writer in &survival_spawn_writers {
                    if !writer.send(spawn) {
                        eprintln!("survival drop spawn broadcast to peer failed");
                    }
                }
            }
            if ack_ok
                && let Some(slot_packet) = tool_slot_sync.as_ref()
            {
                return conn.writer.send(slot_packet);
            }
            ack_ok
        }
        x if x == UseItemOnC2S::ID => {
            let op_start = Instant::now();
            let Ok(place) = UseItemOnC2S::decode(&frame.payload) else {
                return false;
            };
            let be_pos = BlockPos::new(place.location.x, place.location.y, place.location.z);
            let chunk = be_pos.chunk();
            let (existing, hydrated_be) = state
                .lock()
                .ok()
                .map(|guard| {
                    (
                        guard
                            .blocks_by_dim
                            .get(&conn.current_dimension)
                            .and_then(|blocks| blocks.get(&place.location).copied()),
                        guard
                            .block_entities_by_dim
                            .get(&conn.current_dimension)
                            .and_then(|store| store.get(be_pos).cloned()),
                    )
                })
                .unwrap_or((None, None));
            let crafting_table_block_state = lookup_default_state_id("minecraft:crafting_table");
            let furnace_block_state = lookup_default_state_id("minecraft:furnace");
            if let Some(record) = hydrated_be {
                let ok = open_hydrated_block_entity_window(state, conn, place.sequence, &record);
                let cost_us = u64::try_from(op_start.elapsed().as_micros())
                    .unwrap_or(u64::MAX)
                    .max(1);
                if let Ok(mut guard) = state.lock() {
                    guard.record_chunk_activity(&conn.current_dimension, chunk, cost_us);
                    guard.record_internal_tick(cost_us, 0, 0, 0, 0);
                }
                ok
            } else if existing == Some(CHEST_BLOCK_STATE) {
                let ok = conn.writer.send(&AcknowledgeBlockChangeS2C {
                    sequence: place.sequence,
                }) && open_chest_window(state, conn);
                let cost_us = u64::try_from(op_start.elapsed().as_micros())
                    .unwrap_or(u64::MAX)
                    .max(1);
                if let Ok(mut guard) = state.lock() {
                    guard.record_chunk_activity(&conn.current_dimension, chunk, cost_us);
                    guard.record_internal_tick(cost_us, 0, 0, 0, 0);
                }
                ok
            } else if crafting_table_block_state > 0 && existing == Some(crafting_table_block_state)
            {
                let ok = open_crafting_window(state, conn, place.sequence);
                let cost_us = u64::try_from(op_start.elapsed().as_micros())
                    .unwrap_or(u64::MAX)
                    .max(1);
                if let Ok(mut guard) = state.lock() {
                    guard.record_chunk_activity(&conn.current_dimension, chunk, cost_us);
                    guard.record_internal_tick(cost_us, 0, 0, 0, 0);
                }
                ok
            } else if furnace_block_state > 0 && existing == Some(furnace_block_state) {
                let ok = open_furnace_window(state, conn, place.sequence, be_pos);
                let cost_us = u64::try_from(op_start.elapsed().as_micros())
                    .unwrap_or(u64::MAX)
                    .max(1);
                if let Ok(mut guard) = state.lock() {
                    guard.record_chunk_activity(&conn.current_dimension, chunk, cost_us);
                    guard.record_internal_tick(cost_us, 0, 0, 0, 0);
                }
                ok
            } else {
                // Place the player's held placeable block item (when present),
                // otherwise fall back to stone (state 1) for headless probes.
                let target_wire_pos = if conn.saw_real_client_config {
                    let (dx, dy, dz) = match place.face {
                        0 => (0, -1, 0),
                        1 => (0, 1, 0),
                        2 => (0, 0, -1),
                        3 => (0, 0, 1),
                        4 => (-1, 0, 0),
                        5 => (1, 0, 0),
                        _ => (0, 0, 0),
                    };
                    WireBlockPos {
                        x: place.location.x + dx,
                        y: place.location.y + dy,
                        z: place.location.z + dz,
                    }
                } else {
                    place.location
                };
                let target_be_pos = BlockPos::new(
                    target_wire_pos.x,
                    target_wire_pos.y,
                    target_wire_pos.z,
                );
                let target_chunk = target_be_pos.chunk();
                let mut placed_block_name = "minecraft:stone".to_owned();
                let mut placed_state_id = PLACE_BLOCK_STATE;
                let mut hotbar_slot_sync: Option<ContainerSetSlotS2C> = None;
                let mut peer_writers: Vec<PeerWriter> = Vec::new();
                if let Ok(mut guard) = state.lock() {
                    let mut new_entity = None;
                    if let Some(eid) = conn.entity_id
                        && let Some(player) = guard.survival.players.get(&eid)
                    {
                        let held_idx = player.held_slot.min(8);
                        let candidate = player.inventory[held_idx].as_ref().and_then(|stack| {
                            if let Some(target) = settings.direct_placements.get(&stack.item_id) {
                                let block = target.as_ref()?;
                                conn.item_protocol_table.lookup(&stack.item_id)?;
                                let state = conn.block_state_table.lookup_modded_default(block)?;
                                return Some((block.clone(), state, stack.count));
                            }
                            let vanilla_state = lookup_default_state_id(&stack.item_id);
                            if vanilla_state > 0 {
                                Some((stack.item_id.clone(), vanilla_state, stack.count))
                            } else if !stack.item_id.starts_with("minecraft:")
                                && conn.item_protocol_table.lookup(&stack.item_id).is_some()
                            {
                                conn.block_state_table
                                    .lookup_modded_default(&stack.item_id)
                                    .map(|id| (stack.item_id.clone(), id, stack.count))
                            } else {
                                None
                            }
                        });
                        if candidate.is_none() && (conn.saw_real_client_config
                            || player.inventory[held_idx].as_ref()
                                .is_some_and(|stack| settings.direct_placements.contains_key(&stack.item_id)))
                        {
                            drop(guard);
                            return conn.writer.send(&AcknowledgeBlockChangeS2C {
                                sequence: place.sequence,
                            });
                        }
                        if let Some((block_name, state_id, count)) = candidate {
                            let yaw = guard.peers.get(&eid).map_or(0.0, |peer| peer.rotation[0]);
                            let placement = (|| -> Result<_, String> {
                                if conn.block_state_table.lookup_modded_range(&block_name).is_none() {
                                    return Ok((state_id, None));
                                }
                                let selected = guard.mod_be_ticker.placement_state(&block_name, yaw)?;
                                let placed = match &selected {
                                    None => state_id,
                                    Some(state) => conn.block_state_table.mod_state_id(&block_name, &state.properties)
                                        .ok_or_else(|| "placement state is outside the registered domain".to_owned())?,
                                };
                                let entity = guard.mod_be_ticker.new_block_entity_record(
                                    &block_name, selected.map(|state| state.object), target_be_pos,
                                )?;
                                Ok((placed, entity))
                            })();
                            let (placed, entity) = match placement {
                                Ok(placement) => placement,
                                Err(error) => {
                                    eprintln!("placement of {block_name} at {target_be_pos:?} failed: {error}");
                                    drop(guard);
                                    return conn.writer.send(&AcknowledgeBlockChangeS2C {
                                        sequence: place.sequence,
                                    });
                                }
                            };
                            placed_block_name = block_name;
                            placed_state_id = placed;
                            new_entity = entity;
                            let player = guard.survival.players.get_mut(&eid).expect("held candidate has a player");
                            let remaining = count.saturating_sub(1);
                            let wire_slot = i16::try_from(36 + held_idx).unwrap_or(36);
                            if remaining == 0 {
                                player.inventory[held_idx] = None;
                                hotbar_slot_sync = Some(ContainerSetSlotS2C {
                                    window_id: 0,
                                    state_id: 0,
                                    slot: wire_slot,
                                    item_count: 0,
                                    item_id: None,
                                });
                            } else {
                                let stack = player.inventory[held_idx].as_mut().expect("held candidate");
                                stack.count = remaining;
                                let item_id = conn
                                    .item_protocol_table
                                    .lookup(&stack.item_id)
                                    .or_else(|| vanilla_item_protocol_id(&stack.item_id));
                                hotbar_slot_sync = Some(ContainerSetSlotS2C {
                                    window_id: 0,
                                    state_id: 0,
                                    slot: wire_slot,
                                    item_count: i32::try_from(remaining).unwrap_or(1),
                                    item_id,
                                });
                            }
                        }
                    }
                    if settings.multiplayer_visibility || conn.saw_real_client_config {
                        peer_writers = guard
                            .peers
                            .values()
                            .filter(|p| Some(p.entity_id) != conn.entity_id)
                            .map(|p| p.writer.clone())
                            .collect();
                    }
                    let dim = &conn.current_dimension;
                    guard.blocks_by_dim.entry(dim.clone()).or_default().insert(target_wire_pos, placed_state_id);
                    guard.block_changes += 1;
                    if settings.save_world {
                        queue_block_mutation(&mut guard, dim,
                            block_mutation(&conn.block_state_table, target_be_pos, &placed_block_name, placed_state_id),
                        );
                    }
                    if let Some(record) = new_entity {
                        guard.block_entities_by_dim.entry(dim.clone()).or_default().insert(record);
                        if settings.save_world {
                            guard.dirty_be_by_dim.entry(dim.clone()).or_default().insert(pos_key(target_be_pos));
                        }
                    } else if !placed_block_name.starts_with("minecraft:") {
                        let _ = guard
                            .mod_be_ticker
                            .attach_matching_target_for_block(target_be_pos, &placed_block_name);
                    }
                    if conn.current_dimension == DimensionId::overworld() {
                        guard.entity_sim.set_obstacle(
                            target_wire_pos.x,
                            target_wire_pos.y,
                            target_wire_pos.z,
                            true,
                        );
                    }
                    let lighting_us = apply_incremental_lighting_edit(
                        &mut guard,
                        &conn.current_dimension,
                        target_be_pos,
                        &placed_block_name,
                    );
                    let cost_us = u64::try_from(op_start.elapsed().as_micros())
                        .unwrap_or(u64::MAX)
                        .max(1);
                    let world_islands_us = cost_us.saturating_sub(lighting_us);
                    guard.record_chunk_activity(&conn.current_dimension, target_chunk, cost_us);
                    guard.record_internal_tick(world_islands_us, 0, 0, lighting_us, 0);
                }
                let block_update = BlockUpdate {
                    pos: target_wire_pos,
                    block_state_id: placed_state_id,
                };
                for peer in &peer_writers {
                    let _ = peer.send(&block_update);
                }
                let mut ok = conn.writer.send_pair(
                    &AcknowledgeBlockChangeS2C {
                        sequence: place.sequence,
                    },
                    &block_update,
                );
                if ok && let Some(slot_pkt) = hotbar_slot_sync {
                    ok = conn.writer.send(&slot_pkt);
                }
                ok
            }
        }
        x if x == ChatCommandC2S::ID => {
            let Ok(command) = ChatCommandC2S::decode(&frame.payload) else {
                return false;
            };
            if let Ok(mut guard) = state.lock() {
                guard.chat_commands += 1;
            }
            let token = command
                .command
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_start_matches('/')
                .to_ascii_lowercase();
            if token == "chest" {
                return open_chest_window(state, conn);
            }
            if token == "dim" {
                return handle_dim_command(state, settings, conn, &command.command);
            }
            if token == "save-all" {
                let text = if settings.save_world {
                    match flush_pending_world_saves(
                        state,
                        &settings.world_dir,
                        &settings.region_dir,
                        settings.own_world,
                        &settings.flush_lock,
                    ) {
                        Ok(report) => format!(
                            "[MC Hyper] /save-all: saved chunks={} blocks={} (regions={}, preserved={}, block_entities={}, players={}, elapsed_ms={})",
                            report.chunks_modified,
                            report.blocks_mutated,
                            report.region_files_written,
                            0,
                            report.block_entities_updated,
                            report.players_saved,
                            report.elapsed_ms,
                        ),
                        Err(err) => format!("[MC Hyper] /save-all failed: {err}"),
                    }
                } else {
                    "[MC Hyper] /save-all: read-only mode (pass --save-world to persist mutations)"
                        .to_owned()
                };
                let reply = SystemChatMessageS2C::from_plain_text(&text, false);
                return conn.writer.send(&reply);
            }
            if command
                .command
                .split_whitespace()
                .next()
                .is_some_and(|tok| tok.trim_start_matches('/').eq_ignore_ascii_case("setblock"))
            {
                let mut parts = command.command.split_whitespace();
                let _ = parts.next();
                let (x_arg, y_arg, z_arg, block_arg) = (
                    parts.next().unwrap_or(""),
                    parts.next().unwrap_or(""),
                    parts.next().unwrap_or(""),
                    parts.next().unwrap_or(""),
                );
                let reply_text = match (
                    x_arg.parse::<i32>(),
                    y_arg.parse::<i32>(),
                    z_arg.parse::<i32>(),
                ) {
                    (Ok(bx), Ok(by), Ok(bz)) if !block_arg.is_empty() => {
                        let normalized = if block_arg.contains(':') {
                            block_arg.to_ascii_lowercase()
                        } else {
                            format!("minecraft:{}", block_arg.to_ascii_lowercase())
                        };
                        let resolved = if normalized == "minecraft:air" {
                            Some(0)
                        } else {
                            let vanilla_id = lookup_default_state_id(&normalized);
                            if vanilla_id > 0 {
                                Some(vanilla_id)
                            } else {
                                conn.block_state_table.lookup_modded_default(&normalized)
                            }
                        };
                        if let Some(state_id) = resolved {
                            let wire_pos = WireBlockPos::new(bx, by, bz);
                            let be_pos = BlockPos::new(bx, by, bz);
                            apply_block_change(state, &conn.current_dimension, wire_pos, state_id);
                            if settings.save_world {
                                record_block_mutation(
                                    state,
                                    &conn.current_dimension,
                                    block_mutation(&conn.block_state_table, be_pos, &normalized, state_id),
                                );
                            }
                            let mut peer_writers: Vec<PeerWriter> = Vec::new();
                            if let Ok(mut guard) = state.lock() {
                                if !normalized.starts_with("minecraft:") {
                                    let _ = guard
                                        .mod_be_ticker
                                        .attach_matching_target_for_block(be_pos, &normalized);
                                }
                                if settings.multiplayer_visibility || conn.saw_real_client_config {
                                    peer_writers = guard
                                        .peers
                                        .values()
                                        .filter(|p| Some(p.entity_id) != conn.entity_id)
                                        .map(|p| p.writer.clone())
                                        .collect();
                                }
                            }
                            let update = BlockUpdate {
                                pos: wire_pos,
                                block_state_id: state_id,
                            };
                            if !conn.writer.send(&update) {
                                return false;
                            }
                            for peer in &peer_writers {
                                let _ = peer.send(&update);
                            }
                            format!(
                                "[MC Hyper] /setblock: placed {normalized} (state={state_id}) at {bx},{by},{bz}"
                            )
                        } else {
                            format!("[MC Hyper] /setblock failed: unknown block '{normalized}'")
                        }
                    }
                    _ => "[MC Hyper] /setblock usage: /setblock <x> <y> <z> <block_id>".to_owned(),
                };
                let reply = SystemChatMessageS2C::from_plain_text(&reply_text, false);
                return conn.writer.send(&reply);
            }
            let (reply_text, effects) = command_reply_with_effects(
                &command.command,
                state,
                settings,
                conn.entity_id,
                &conn.item_protocol_table,
            );
            if let Some(packet) = effects.health
                && !conn.writer.send(&packet)
            {
                return false;
            }
            for packet in &effects.slots {
                if !conn.writer.send(packet) {
                    return false;
                }
            }
            let reply = SystemChatMessageS2C::from_plain_text(&reply_text, false);
            conn.writer.send(&reply)
        }
        x if x == ClickContainerC2S::ID => {
            let op_start = Instant::now();
            let Ok(click) = ClickContainerC2S::decode(&frame.payload) else {
                return false;
            };
            if conn.active_container.is_none() && conn.active_furnace.is_none()
                && click.window_id == conn.active_crafting_window.unwrap_or(0)
            {
                let Some(id) = conn.entity_id else { return false };
                let (content, updates) = {
                    let Ok(mut guard) = state.lock() else { return false };
                    let guard = &mut *guard;
                    let Some(peer) = guard.peers.get_mut(&id) else { return false };
                    let Some(player) = guard.survival.players.get_mut(&id) else { return false };
                    let stale = peer.menu.stale(&click);
                    let changes = peer.menu.click(player, settings.content_registry.as_deref(), &settings.limits, &click);
                    let content = if stale {
                        peer.menu.content(player, settings.content_registry.as_deref(), &conn.item_protocol_table, click.window_id)
                    } else { None };
                    let pos = player.pos;
                    for stack in std::mem::take(&mut peer.menu.drops) {
                        guard.survival.spawn_drop(pos, stack);
                    }
                    guard.container_clicks += 1;
                    let updates = changes.into_iter().map(|(slot, stack, state_id)| {
                        let mut packet = slot_sync_for_stack_with_table(
                            guard, Some(&conn.item_protocol_table), 0, stack.map(|s| (s.item_id, s.count)),
                        );
                        packet.slot = slot;
                        packet.window_id = if slot == -1 { -1 } else { click.window_id.cast_signed() };
                        packet.state_id = state_id;
                        packet
                    }).collect::<Vec<_>>();
                    (content, updates)
                };
                if let Some(packet) = content { return conn.writer.send(&packet); }
                return updates.iter().all(|packet| conn.writer.send(packet));
            }
            if conn
                .active_furnace
                .as_ref()
                .is_some_and(|f| f.window_id == click.window_id)
            {
                let updates = {
                    let Some(furnace) = conn.active_furnace.as_mut() else {
                        return true;
                    };
                    handle_furnace_click(
                        state,
                        conn.entity_id,
                        settings.content_registry.as_deref(),
                        furnace,
                        &click,
                    )
                };
                let ok = updates.iter().all(|pkt| conn.writer.send(pkt));
                let cost_us = u64::try_from(op_start.elapsed().as_micros())
                    .unwrap_or(u64::MAX)
                    .max(1);
                if let Ok(mut guard) = state.lock() {
                    guard.container_clicks += 1;
                    if let Some(pos) = conn.active_furnace.as_ref().map(|f| f.pos) {
                        guard.record_chunk_activity(&conn.current_dimension, pos.chunk(), cost_us);
                    }
                    guard.record_internal_tick(cost_us, 0, 0, 0, 0);
                }
                return ok;
            }
            let Some(window) = conn.active_container.as_mut() else {
                return true;
            };
            let Ok(updates) = window.handle_click(&click) else {
                return true;
            };
            let total = window.total_items();
            let ok = updates.iter().all(|pkt| conn.writer.send(pkt));
            let cost_us = u64::try_from(op_start.elapsed().as_micros())
                .unwrap_or(u64::MAX)
                .max(1);
            if let Ok(mut guard) = state.lock() {
                guard.container_clicks += 1;
                guard.last_container_total_items = Some(total);
                if let Some(ctx) = conn.active_be.as_ref() {
                    sync_window_to_block_entity(&mut guard, window, ctx);
                    guard.record_chunk_activity(&ctx.dim, ctx.pos.chunk(), cost_us);
                }
                guard.record_internal_tick(cost_us, 0, 0, 0, 0);
            }
            ok
        }
        x if x == CloseContainerC2S::ID => {
            let op_start = Instant::now();
            let Ok(close) = CloseContainerC2S::decode(&frame.payload) else {
                return false;
            };
            if conn
                .active_furnace
                .as_ref()
                .is_some_and(|f| f.window_id == close.window_id)
            {
                let closed_pos = conn.active_furnace.take().map(|f| f.pos);
                let cost_us = u64::try_from(op_start.elapsed().as_micros())
                    .unwrap_or(u64::MAX)
                    .max(1);
                if let Ok(mut guard) = state.lock() {
                    guard.containers_closed += 1;
                    if let Some(pos) = closed_pos {
                        guard.record_chunk_activity(&conn.current_dimension, pos.chunk(), cost_us);
                    }
                    guard.record_internal_tick(cost_us, 0, 0, 0, 0);
                }
                return true;
            }
            if conn.active_container.is_none() && conn.active_furnace.is_none()
                && close.window_id == conn.active_crafting_window.unwrap_or(0)
            {
                conn.active_crafting_window = None;
                let Some(id) = conn.entity_id else { return false };
                let packets = {
                    let Ok(mut guard) = state.lock() else { return false };
                    let Some(peer) = guard.peers.get_mut(&id) else { return false };
                    let menu = std::mem::take(&mut peer.menu);
                    let Some(player) = guard.survival.players.get_mut(&id) else { return false };
                    let (returned, overflow) = menu.returned(player);
                    let changes = inventory_changes(&player.inventory, &returned.inventory);
                    let pos = player.pos;
                    *player = returned;
                    for stack in overflow {
                        guard.survival.spawn_drop(pos, stack);
                    }
                    guard.containers_closed += 1;
                    changes.into_iter().map(|(idx, stack)| slot_sync_for_stack_with_table(
                        &mut guard, Some(&conn.item_protocol_table), idx, stack,
                    )).collect::<Vec<_>>()
                };
                return packets.iter().all(|packet| conn.writer.send(packet));
            }
            if conn
                .active_container
                .as_ref()
                .is_some_and(|w| w.window_id == close.window_id)
            {
                let mut closed_be_chunk = None;
                if let (Some(mut window), Some(ctx)) =
                    (conn.active_container.take(), conn.active_be.take())
                {
                    closed_be_chunk = Some(ctx.pos.chunk());
                    if let Some(carried) = window.carried.take()
                        && let Some(empty_slot) = window.slots.iter_mut().find(|slot| slot.is_none())
                    {
                        *empty_slot = Some(carried);
                        if let Ok(mut guard) = state.lock() {
                            sync_window_to_block_entity(&mut guard, &window, &ctx);
                        }
                    }
                }
                let cost_us = u64::try_from(op_start.elapsed().as_micros())
                    .unwrap_or(u64::MAX)
                    .max(1);
                if let Ok(mut guard) = state.lock() {
                    guard.containers_closed += 1;
                    if let Some(chunk) = closed_be_chunk {
                        guard.record_chunk_activity(&conn.current_dimension, chunk, cost_us);
                    }
                    guard.record_internal_tick(cost_us, 0, 0, 0, 0);
                }
            }
            true
        }
        x if x == SwingArmC2S::ID => {
            if SwingArmC2S::decode(&frame.payload).is_ok()
                && let Ok(mut guard) = state.lock()
            {
                guard.arm_swings += 1;
            }
            true
        }
        x if x == PlayerCommandC2S::ID => {
            if let Ok(cmd) = PlayerCommandC2S::decode(&frame.payload)
                && let Ok(mut guard) = state.lock()
            {
                guard.player_commands += 1;
                if let Some(entity_id) = conn.entity_id
                    && let Some(peer) = guard.peers.get_mut(&entity_id)
                {
                    match cmd.action_id {
                        0 => peer.sneaking = true,
                        1 => peer.sneaking = false,
                        3 => peer.sprinting = true,
                        4 => peer.sprinting = false,
                        _ => {}
                    }
                }
            }
            true
        }
        x if x == InteractEntityC2S::ID => {
            if let Ok(pkt) = InteractEntityC2S::decode(&frame.payload) {
                let mut health_update: Option<(PeerWriter, SetHealthS2C)> = None;
                if let Ok(mut guard) = state.lock() {
                    guard.entity_interactions += 1;
                    // Attack (action kind 1) on a live peer: real
                    // survival damage + SetHealthS2C for the victim.
                    if matches!(pkt.action, InteractAction::Attack)
                        && conn.entity_id.is_some_and(|self_id| self_id != pkt.entity_id)
                    {
                        let packet = guard.survival.players.get_mut(&pkt.entity_id).and_then(
                            |target| {
                                let outcome = target.apply_damage(4.0);
                                (outcome.applied > 0.0).then_some(SetHealthS2C {
                                    health: target.health,
                                    food: target.food,
                                    saturation: target.saturation,
                                })
                            },
                        );
                        if let Some(packet) = packet
                            && let Some(peer) = guard.peers.get_mut(&pkt.entity_id)
                        {
                            peer.health = packet.health;
                            health_update = Some((peer.writer.clone(), packet));
                        }
                    }
                }
                if let Some((writer, packet)) = health_update {
                    let _ = writer.send(&packet);
                }
            }
            true
        }
        x if x == SetCreativeModeSlotC2S::ID => {
            if let Ok(pkt) = SetCreativeModeSlotC2S::decode(&frame.payload)
                && let Ok(mut guard) = state.lock()
            {
                guard.creative_slot_updates += 1;
                if let Some(entity_id) = conn.entity_id
                    && let Some(peer) = guard.peers.get_mut(&entity_id)
                    && pkt.slot >= 0
                {
                    if pkt.item.count > 0 {
                        peer.creative_slots.insert(pkt.slot, pkt.item);
                    } else {
                        peer.creative_slots.remove(&pkt.slot);
                    }
                }
                // Mirror creative giving into the live survival
                // inventory: container slots 36..45 are hotbar 0..9,
                // slots 0..36 map directly.
                if let Some(entity_id) = conn.entity_id {
                    let inv_idx: Option<usize> = if (36..45).contains(&pkt.slot) {
                        usize::try_from(pkt.slot - 36).ok()
                    } else if (0..36).contains(&pkt.slot) {
                        usize::try_from(pkt.slot).ok()
                    } else {
                        None
                    };
                    let creative_name = if pkt.item.count > 0 {
                        pkt.item.item_id.map(|id| wire_item_id_to_name(&guard, id))
                    } else {
                        None
                    };
                    if let (Some(idx), Some(player)) =
                        (inv_idx, guard.survival.players.get_mut(&entity_id))
                        && let Some(slot) = player.inventory.get_mut(idx)
                    {
                        if pkt.item.count > 0
                            && let Some(name) = creative_name
                        {
                            let count = u32::try_from(pkt.item.count).unwrap_or(0);
                            *slot = if count == 0 {
                                None
                            } else {
                                Some(SurvivalItemStack::new(name, count))
                            };
                        } else if pkt.item.count == 0 {
                            *slot = None;
                        }
                    }
                }
            }
            true
        }
        // Benign real-client Play packets on join/idle: ClientTickEnd
        // (0x09), ClientInformation (0x0A), CustomPayload (0x12),
        // PlayerMove-with-vehicle (0x1D), PlayerAbilities (0x22).
        // ConfirmTeleportation (0x00), ChunkBatchReceived (0x08),
        // KeepAlive (0x18), PlayerMove 0x1A/0x1B/0x1C, PlayerCommand
        // (0x25), SetCarriedItem (0x2F) and SwingArm (0x36) are
        // handled by their typed arms above.
        0x09 | 0x0A | 0x12 | 0x1D | 0x22 => true,
        _ => true,
    }
}
