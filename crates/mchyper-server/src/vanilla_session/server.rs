use super::*;

impl VanillaSessionServer {
    /// Binds `127.0.0.1:0`, generates a one-chunk real `.mca` world for
    /// the join chunk burst, and starts accepting connections.
    pub fn start() -> Result<Self, io::Error> {
        // Legacy embedded-client shape (5 registries); desktop
        // clients use `start_with_config` (desktop_join default).
        Self::start_with_config_inner(
            VanillaSessionConfig {
                desktop_join: false,
                ..VanillaSessionConfig::default()
            },
            0,
        )
    }

    /// Binds `config.bind_addr` with the full configurable session:
    /// status MOTD/player cap, login compression threshold (negative
    /// disables compression), and the configured world. With
    /// `read_only_pack`, a chunk-less pack world is streamed from a
    /// procedural temp world instead of being written into.
    pub fn start_with_config(config: VanillaSessionConfig) -> Result<Self, io::Error> {
        Self::start_with_config_inner(config, 2)
    }

    pub(crate) fn start_dropin(config: VanillaSessionConfig, distance: i32) -> Result<Self, io::Error> {
        Self::start_with_config_inner(config, distance.clamp(2, 32))
    }

    fn start_with_config_inner(
        mut config: VanillaSessionConfig,
        spawn_radius: i32,
    ) -> Result<Self, io::Error> {
        // `--serve --vanilla` boots without an explicit registry still ingest
        // real vanilla/loader base data JARs when present on disk, so vanilla
        // mode streams real JAR recipes/tags instead of hand-typed starter lists.
        if config.content_registry.is_none() {
            let base_jars =
                discover_vanilla_base_jars(config.world_dir.as_deref(), &config.platform_lib_dirs);
            if !base_jars.is_empty()
                && let Some(registry) = extract_base_only_content_registry(&base_jars)
            {
                config.content_registry = Some(Arc::new(registry));
            }
        }
        // Real level.dat spawn + spawn-centered window when present
        // (read-only); sets config.spawn_pos for the join burst.
        let level_packets = match config.world_dir.clone() {
            Some(world_dir) => level_dat_spawn_packets(&world_dir, &mut config, spawn_radius),
            None => None,
        };
        // A missing save uses the small temporary fallback, never writes generated
        // terrain into a player's installation.
        let spawn_radius = if level_packets.is_some() { spawn_radius } else { spawn_radius.min(2) };
        let (dir, own_world, packets, columns) = if let Some((packets, columns)) = level_packets {
            (
                config.world_dir.clone().unwrap_or_default(),
                false,
                packets,
                columns,
            )
        } else if config.read_only_pack {
            match config.world_dir.as_deref().filter(|dir| dir_has_mca(dir)) {
                Some(pack_world) => {
                    // Read-only open: existing .mca chunks only, no
                    // ensure/generate writes into the pack folder.
                    let store = WorldStore::open(pack_world)
                        .map_err(|e| io::Error::other(e.to_string()))?;
                    let (packets, columns) = packets_and_columns_from_store(&store);
                    if packets.is_empty() {
                        let (dir, packets, columns) = temp_world_packets(spawn_radius)?;
                        (dir, true, packets, columns)
                    } else {
                        (pack_world.to_path_buf(), false, packets, columns)
                    }
                }
                None => {
                    let (dir, packets, columns) = temp_world_packets(spawn_radius)?;
                    (dir, true, packets, columns)
                }
            }
        } else if let Some(world_dir) = config.world_dir.as_deref() {
            let mut store =
                WorldStore::open(world_dir).map_err(|e| io::Error::other(e.to_string()))?;
            store
                .ensure_spawn_chunks(0x05EE_D767, spawn_radius)
                .map_err(|e| io::Error::other(e.to_string()))?;
            let (packets, columns) = packets_and_columns_from_store(&store);
            if packets.is_empty() {
                return Err(io::Error::other("world produced no streamable chunks"));
            }
            (world_dir.to_path_buf(), false, packets, columns)
        } else {
            let (dir, packets, columns) = temp_world_packets(spawn_radius)?;
            (dir, true, packets, columns)
        };
        let bind = config.bind_addr.clone();
        Self::bind_with_chunks(&bind, config, dir, own_world, packets, columns, spawn_radius.max(2))
    }

    /// Binds `127.0.0.1:0` backed by the real world at `world_dir`:
    /// opens it with [`WorldStore`], auto-generating spawn chunks via
    /// `ensure_spawn_chunks` when the directory is empty, and streams
    /// every loaded (procedural or `.mca`) chunk to joining clients.
    /// The directory is left in place on shutdown.
    pub fn start_with_world(world_dir: &Path) -> Result<Self, io::Error> {
        // Legacy embedded-client shape, as in `start()`.
        Self::start_with_config(VanillaSessionConfig {
            bind_addr: "127.0.0.1:0".to_string(),
            world_dir: Some(world_dir.to_path_buf()),
            desktop_join: false,
            ..VanillaSessionConfig::default()
        })
    }

    /// Binds `bind` (e.g. `127.0.0.1:25565`) for the `--serve --vanilla`
    /// CLI. With `world_dir`, that directory is opened and spawn chunks
    /// ensured as in [`VanillaSessionServer::start_with_world`]; without
    /// one, a fresh procedural temp world is generated.
    pub fn start_on(bind: &str, world_dir: Option<&Path>) -> Result<Self, io::Error> {
        Self::start_with_config(VanillaSessionConfig {
            bind_addr: bind.to_string(),
            world_dir: world_dir.map(Path::to_path_buf),
            ..VanillaSessionConfig::default()
        })
    }

    pub(super) fn bind_with_chunks(
        bind: &str,
        config: VanillaSessionConfig,
        world_dir: PathBuf,
        own_world: bool,
        chunk_packets: Vec<ChunkDataPacket>,
        initial_columns: Vec<ChunkColumn>,
        view_distance: i32,
    ) -> Result<Self, io::Error> {
        let boot_start = Instant::now();
        let catalog = crate::pack_data_sync::load_inline_registries()?;
        let report = std::env::current_exe()?.with_file_name("1.21.1.items.json");
        let limits = match ItemLimits::load(&report) {
            Ok(limits) => limits,
            Err(error) if error.kind() == io::ErrorKind::NotFound => ItemLimits::default(),
            Err(error) => return Err(error),
        };
        let listener = TcpListener::bind(bind)?;
        let addr = listener.local_addr()?;
        let region_dir = resolve_region_dir(&world_dir);
        let block_entities = if region_dir.is_dir() {
            match BlockEntityStore::load_from_region_dir(&region_dir, 256) {
                Ok(store) => store,
                Err(err) => {
                    eprintln!(
                        "vanilla session block entity hydration from {} failed: {err}",
                        region_dir.display()
                    );
                    BlockEntityStore::new()
                }
            }
        } else {
            BlockEntityStore::new()
        };
        let boot_us = u64::try_from(boot_start.elapsed().as_micros())
            .unwrap_or(u64::MAX)
            .max(1);
        let mut telemetry = TickTelemetry::new(100);
        telemetry.record_tick(TickSample {
            tick: 0,
            total_us: boot_us,
            world_islands_us: boot_us,
            native_mods_us: 0,
            network_us: 0,
            lighting_us: 0,
            save_flush_us: 0,
        });
        let multi_dim_world_dir = config
            .world_dir
            .as_deref()
            .filter(|dir| dir.is_dir())
            .map(Path::to_path_buf);
        let mut block_entities_by_dim = BTreeMap::new();
        block_entities_by_dim.insert(DimensionId::overworld(), block_entities);
        let loaded_chunks: HashMap<ChunkPos, ChunkColumn> = initial_columns
            .into_iter()
            .map(|col| (col.pos, col))
            .collect();
        let flush_lock = Arc::new(Mutex::new(()));
        let mut mod_be_ticker = ModBeTicker::for_game(
            mchyper_proto::version_adapter::SupportedProtocol::V1_21_1,
        );
        if !config.mod_jars.is_empty() && !config.platform_lib_dirs.is_empty() {
            let dirs: Vec<&Path> = config
                .platform_lib_dirs
                .iter()
                .map(PathBuf::as_path)
                .collect();
            let index = PlatformClassIndex::from_dirs(&dirs);
            mod_be_ticker
                .set_platform_index(Arc::new(index))
                .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        }
        if !config.mod_jars.is_empty() && let Some(path) = &config.fabric_game_dir {
            mod_be_ticker
                .bind_fabric_game_directory(path)
                .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        }
        let phase = std::time::Instant::now();
        mod_be_ticker
            .load_session_jars(&config.mod_jars, config.discovered_fabric)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        if !config.mod_jars.is_empty() {
            eprintln!(
                "session phase: loaded {} jars in {} ms",
                config.mod_jars.len(),
                phase.elapsed().as_millis()
            );
        }
        match &config.neoforge {
            Some(neoforge) => {
                mod_be_ticker
                    .prepare_neoforge(&config.mod_jars, &neoforge.game_dir)
                    .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
                mod_be_ticker.run_neoforge_mods(&neoforge.order, neoforge.receipts.as_deref());
            }
            None => {
                mod_be_ticker.run_loaded_mod_initializers();
            }
        }
        let registered_server_configs = mod_be_ticker.registered_server_configs().to_vec();
        let captured_mod_registries = mod_be_ticker.session_registry_entries();
        let captured_block_states = mod_be_ticker.registered_block_states().clone();
        let direct_placements = mod_be_ticker.direct_placements();
        let state = Arc::new(Mutex::new(VanillaState {
            blocks_by_dim: BTreeMap::new(),
            next_entity_id: 42,
            block_changes: 0,
            chat_commands: 0,
            online_players: 0,
            teleports_confirmed: 0,
            chunk_batches_acked: 0,
            keep_alives_acked: 0,
            negotiated_channels: Vec::new(),
            modded_registry_syncs_sent: 0,
            recipes_sent: 0,
            containers_opened: 0,
            container_clicks: 0,
            containers_closed: 0,
            last_container_total_items: None,
            pending_mutations_by_dim: BTreeMap::new(),
            last_flush_receipt: None,
            total_flushed_chunks: 0,
            total_flushed_blocks: 0,
            block_entities_by_dim,
            dirty_be_by_dim: BTreeMap::new(),
            total_flushed_block_entities: 0,
            item_id_to_wire: HashMap::new(),
            wire_to_item_id: HashMap::new(),
            arm_swings: 0,
            player_commands: 0,
            entity_interactions: 0,
            creative_slot_updates: 0,
            peers: HashMap::new(),
            telemetry,
            next_telemetry_tick: 1,
            live_ticks_executed: 0,
            joins_1_7_10: 0,
            legacy_1_12_2_joins: 0,
            fml_handshakes: 0,
            joins_1_20_1: 0,
            fml3_handshakes: 0,
            joins_26_x: 0,
            pings_26_x: 0,
            lighting_updates: 0,
            loaded_chunks,
            chunk_lights: HashMap::new(),
            dimension_switches: 0,
            dim_chunks_streamed: 0,
            dynamic_chunks_streamed: 0,
            multi_dim_world_dir,
            multi_dim_attempted: false,
            multi_dim: None,
            entity_sim: EntityWorldSim::new(),
            last_entity_report: None,
            total_entity_f10_skips: 0,
            total_entity_moves: 0,
            survival: SurvivalWorld::new(),
            survival_keep_alive_seq: 0,
            mod_be_ticker,
        }));
        let shutdown = Arc::new(AtomicBool::new(false));
        let ticker_wake = Arc::new((Mutex::new(false), Condvar::new()));
        let live_ticks_executed = Arc::new(AtomicU64::new(0));
        let ticker_thread = config.live_tick_interval_ms.map(|raw_ms| {
            let interval = Duration::from_millis(raw_ms.max(1));
            let ticker_shutdown = Arc::clone(&shutdown);
            let ticker_state = Arc::clone(&state);
            let ticker_wake_handle = Arc::clone(&ticker_wake);
            let ticker_counter = Arc::clone(&live_ticks_executed);
            let ticker_survival_broadcasts = config.survival_broadcasts;
            let ticker_content_registry = config.content_registry.clone();
            let spawn_chunk = ChunkPos::new(
                config.spawn_pos.0.div_euclid(16),
                config.spawn_pos.2.div_euclid(16),
            );
            std::thread::spawn(move || {
                let mut island_world = ParallelIslandWorld::new(vec![IslandRegion::new(
                    IslandId(0),
                    vec![spawn_chunk],
                    WorldSim::new(),
                    Vec::new(),
                )]);
                let hooks = register_mc_and_extended_hooks(
                    mc_thunk_hooks(),
                    opt_host_hooks(),
                    register_all_extended_hooks(),
                );
                let mut native_executor =
                    NativeModExecutor::with_host_hooks(BTreeSet::new(), hooks);
                let mut mc_runtime = McRuntime::new();

                while !ticker_shutdown.load(Ordering::SeqCst) {
                    let island_start = Instant::now();
                    let _island_report = island_world.step_sequential();
                    let world_islands_us = u64::try_from(island_start.elapsed().as_micros())
                        .unwrap_or(u64::MAX)
                        .max(1);

                    let mod_start = Instant::now();
                    let _mod_report = native_executor.step_tick(&mut mc_runtime);
                    let native_mods_us = u64::try_from(mod_start.elapsed().as_micros())
                        .unwrap_or(u64::MAX)
                        .max(1);

                    // Survival outbound packets collected under the state
                    // lock and sent only after it is released.
                    let mut survival_removes: Vec<(PeerWriter, Vec<i32>)> = Vec::new();
                    let mut survival_slots: Vec<(PeerWriter, ContainerSetSlotS2C)> = Vec::new();
                    let mut survival_healths: Vec<(PeerWriter, SetHealthS2C)> = Vec::new();
                    let mut survival_times: Vec<PeerWriter> = Vec::new();
                    let mut survival_time_packet: Option<UpdateTimeS2C> = None;
                    let mut survival_keep_alives: Vec<(PeerWriter, i64)> = Vec::new();
                    if let Ok(mut guard) = ticker_state.lock() {
                        let mut total_islands_us = world_islands_us;
                        // Live Survival tick: snapshot drops/inventories,
                        // tick with chunk-backed solidity, then diff for
                        // magnet pickups to sync hotbars + despawn drops.
                        {
                            let drops_before: Vec<i32> =
                                guard.survival.drops.iter().map(|d| d.entity_id).collect();
                            let vitals_before: BTreeMap<i32, (f32, i32)> = guard
                                .survival
                                .players
                                .iter()
                                .map(|(id, p)| (*id, (p.health, p.food)))
                                .collect();
                            let inv_before: BTreeMap<i32, Vec<Option<(String, u32)>>> = guard
                                .survival
                                .players
                                .iter()
                                .map(|(id, p)| {
                                    (
                                        *id,
                                        p.inventory
                                            .iter()
                                            .map(|s| {
                                                s.as_ref()
                                                    .filter(|st| !st.is_empty())
                                                    .map(|st| (st.item_id.clone(), st.count))
                                            })
                                            .collect(),
                                    )
                                })
                                .collect();
                            // `SurvivalWorld::tick` advances the world clock,
                            // calls `tick_hunger_and_regen` for every player,
                            // and steps drop physics/pickup. Furnaces tick
                            // locally with content-registry smelting lookup.
                            let furnaces = std::mem::take(&mut guard.survival.furnaces);
                            let mut survival = std::mem::take(&mut guard.survival);
                            let mut events =
                                survival.tick(|x, y, z| block_is_solid(&guard, x, y, z));
                            survival.furnaces = furnaces;
                            events.smelted_items += tick_furnaces_with_registry(
                                &mut survival.furnaces,
                                ticker_content_registry.as_deref(),
                            );
                            guard.survival = survival;
                            let eligible_writers: Vec<PeerWriter> = guard
                                .peers
                                .values()
                                .filter(|p| ticker_survival_broadcasts || p.is_real_client)
                                .map(|p| p.writer.clone())
                                .collect();
                            // Unsolicited SetHealthS2C only when health/food
                            // actually changed, for eligible peers.
                            for (player_id, (health_before, food_before)) in &vitals_before {
                                let Some(player) = guard.survival.players.get(player_id) else {
                                    continue;
                                };
                                if (player.health - health_before).abs() <= f32::EPSILON
                                    && player.food == *food_before
                                {
                                    continue;
                                }
                                let packet = SetHealthS2C {
                                    health: player.health,
                                    food: player.food,
                                    saturation: player.saturation,
                                };
                                let Some(writer) = guard
                                    .peers
                                    .get_mut(player_id)
                                    .filter(|p| {
                                        ticker_survival_broadcasts || p.is_real_client
                                    })
                                    .map(|p| {
                                        p.health = packet.health;
                                        p.writer.clone()
                                    })
                                else {
                                    continue;
                                };
                                survival_healths.push((writer, packet));
                            }
                            if events.picked_up_items > 0 || events.despawned_drops > 0 {
                                let after_ids: BTreeSet<i32> = guard
                                    .survival
                                    .drops
                                    .iter()
                                    .map(|d| d.entity_id)
                                    .collect();
                                let removed: Vec<i32> = drops_before
                                    .iter()
                                    .copied()
                                    .filter(|id| !after_ids.contains(id))
                                    .collect();
                                if !removed.is_empty() {
                                    for writer in &eligible_writers {
                                        survival_removes.push((writer.clone(), removed.clone()));
                                    }
                                }
                                for (player_id, before_slots) in &inv_before {
                                    let Some(player) =
                                        guard.survival.players.get(player_id).cloned()
                                    else {
                                        continue;
                                    };
                                    let Some(peer_writer) = guard
                                        .peers
                                        .get(player_id)
                                        .filter(|p| ticker_survival_broadcasts || p.is_real_client)
                                        .map(|p| p.writer.clone())
                                    else {
                                        continue;
                                    };
                                    for (idx, (now, was)) in player
                                        .inventory
                                        .iter()
                                        .zip(before_slots.iter())
                                        .enumerate()
                                    {
                                        let now_pair = now
                                            .as_ref()
                                            .filter(|s| !s.is_empty())
                                            .map(|s| (s.item_id.clone(), s.count));
                                        if now_pair.as_ref() != was.as_ref() {
                                            let wire_slot = container_slot_for_inventory(idx);
                                            let (count, item_id) = match now {
                                                Some(s) if !s.is_empty() => (
                                                    i32::try_from(s.count).unwrap_or(i32::MAX),
                                                    Some(resolve_or_register_wire_item_id(
                                                        &mut guard,
                                                        &s.item_id,
                                                    )),
                                                ),
                                                _ => (0, None),
                                            };
                                            survival_slots.push((
                                                peer_writer.clone(),
                                                ContainerSetSlotS2C {
                                                    window_id: 0,
                                                    state_id: 0,
                                                    slot: wire_slot,
                                                    item_count: count,
                                                    item_id,
                                                },
                                            ));
                                        }
                                    }
                                }
                            }
                            // Periodic clock/keep-alive for eligible peers
                            // only (real clients always, others only when
                            // survival_broadcasts is on). `tick_no` is the
                            // tick about to be counted below.
                            let tick_no = guard.live_ticks_executed.saturating_add(1);
                            if tick_no.is_multiple_of(20) && !eligible_writers.is_empty() {
                                survival_time_packet = Some(UpdateTimeS2C {
                                    world_age: i64::try_from(guard.survival.clock.world_age)
                                        .unwrap_or(i64::MAX),
                                    time_of_day: i64::try_from(guard.survival.clock.time_of_day)
                                        .unwrap_or(i64::MAX),
                                });
                                for writer in &eligible_writers {
                                    survival_times.push(writer.clone());
                                }
                            }
                            if tick_no.is_multiple_of(200) && !eligible_writers.is_empty() {
                                guard.survival_keep_alive_seq =
                                    guard.survival_keep_alive_seq.saturating_add(1);
                                let ka_id = PLAY_KEEP_ALIVE_ID
                                    .saturating_add(guard.survival_keep_alive_seq);
                                for writer in &eligible_writers {
                                    survival_keep_alives.push((writer.clone(), ka_id));
                                }
                            }
                        }
                        if !guard.entity_sim.is_empty() {
                            let entity_start = Instant::now();
                            let report = guard.entity_sim.tick_optimized();
                            let entity_us = u64::try_from(entity_start.elapsed().as_micros())
                                .unwrap_or(u64::MAX)
                                .max(report.elapsed_us);
                            guard.total_entity_f10_skips = guard.total_entity_f10_skips.saturating_add(
                                u64::try_from(report.path_skips_f10).unwrap_or(u64::MAX),
                            );
                            guard.total_entity_moves = guard
                                .total_entity_moves
                                .saturating_add(u64::try_from(report.moved).unwrap_or(u64::MAX));
                            guard.last_entity_report = Some(report);
                            total_islands_us = total_islands_us.saturating_add(entity_us);
                        }
                        if !guard.mod_be_ticker.is_empty() {
                            let tick_no = guard.live_ticks_executed.saturating_add(1);
                            let _mod_be_summary = guard.mod_be_ticker.tick_all(tick_no);
                        }
                        guard.record_internal_tick(total_islands_us, native_mods_us, 0, 0, 0);
                        guard.record_chunk_activity(
                            &DimensionId::overworld(),
                            spawn_chunk,
                            total_islands_us.saturating_add(native_mods_us),
                        );
                        guard.live_ticks_executed = guard.live_ticks_executed.saturating_add(1);
                    }
                    for (writer, ids) in &survival_removes {
                        let _ = writer.send(&RemoveEntitiesS2C { entity_ids: ids.clone() });
                    }
                    for (writer, pkt) in &survival_slots {
                        let _ = writer.send(pkt);
                    }
                    for (writer, pkt) in &survival_healths {
                        let _ = writer.send(pkt);
                    }
                    if let Some(pkt) = &survival_time_packet {
                        for writer in &survival_times {
                            let _ = writer.send(pkt);
                        }
                    }
                    for (writer, ka_id) in &survival_keep_alives {
                        let _ = writer.send(&PlayKeepAliveS2C { keep_alive_id: *ka_id });
                    }
                    ticker_counter.fetch_add(1, Ordering::SeqCst);

                    let (lock, cvar) = &*ticker_wake_handle;
                    if let Ok(stopped) = lock.lock()
                        && !*stopped
                        && !ticker_shutdown.load(Ordering::SeqCst)
                        && cvar.wait_timeout(stopped, interval).is_err()
                    {
                        break;
                    }
                }
            })
        });
        let thread_state = Arc::clone(&state);
        let thread_chunks = Arc::new(chunk_packets.clone());
        let recipe_index = config
            .content_registry
            .as_deref()
            .map(|reg| Arc::new(RecipeIndex::from_registry(reg)));
        let thread_settings = Arc::new(SessionSettings {
            mod_payloads: config.mod_payloads.clone(),
            loader_network: mchyper_mmt::network::Network::load().ok(),
            view_distance,
            limits: Arc::new(limits),
            catalog,
            motd: config.motd.clone(),
            max_players: config.max_players,
            compression_threshold: config.compression_threshold,
            desktop_join: config.desktop_join,
            spawn_pos: config.spawn_pos,
            plugin_commands: config
                .plugin_commands
                .iter()
                .map(|(name, response)| {
                    (
                        name.trim_start_matches('/').trim().to_ascii_lowercase(),
                        response.clone(),
                    )
                })
                .collect(),
            content_registry: config.content_registry.clone(),
            recipe_index,
            save_world: config.save_world,
            multiplayer_visibility: config.multiplayer_visibility,
            survival_broadcasts: config.survival_broadcasts,
            world_dir: world_dir.clone(),
            configured_world_dir: config.world_dir.clone(),
            extra_server_configs: config.extra_server_configs.clone(),
            registered_server_configs: registered_server_configs.clone(),
            captured_mod_registries: captured_mod_registries.clone(),
            direct_placements,
            captured_block_states: captured_block_states.clone(),
            own_world,
            region_dir: region_dir.clone(),
            flush_lock: Arc::clone(&flush_lock),
        });
        let thread_shutdown = Arc::clone(&shutdown);
        let accept_thread = std::thread::spawn(move || {
            while !thread_shutdown.load(Ordering::SeqCst) {
                let Ok((stream, _)) = listener.accept() else {
                    break;
                };
                if thread_shutdown.load(Ordering::SeqCst) {
                    break;
                }
                let conn_state = Arc::clone(&thread_state);
                let conn_chunks = Arc::clone(&thread_chunks);
                let conn_settings = Arc::clone(&thread_settings);
                std::thread::spawn(move || {
                    handle_connection(stream, conn_state, conn_chunks, conn_settings)
                });
            }
        });
        Ok(Self {
            addr,
            shutdown,
            accept_thread: Some(accept_thread),
            ticker_thread,
            ticker_wake,
            live_ticks_executed,
            state,
            chunk_packets,
            world_dir,
            region_dir,
            flush_lock,
            own_world,
            stopped: false,
            config,
        })
    }

    /// The bound address (ephemeral port resolved).
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// The chunk packet sent to every joining client.
    pub fn chunk_packet(&self) -> &ChunkDataPacket {
        &self.chunk_packets[0]
    }

    /// Every chunk packet streamed to joining clients, center first.
    pub fn chunk_packets(&self) -> &[ChunkDataPacket] {
        &self.chunk_packets
    }

    /// The world directory backing this server.
    pub fn world_dir(&self) -> &Path {
        &self.world_dir
    }

    /// The resolved Anvil `.mca` region directory for this server.
    pub fn region_dir(&self) -> &Path {
        &self.region_dir
    }

    /// Number of block mutations currently buffered for CoW flush.
    pub fn pending_mutations_len(&self) -> usize {
        self.state.lock().map_or(0, |state| {
            state.pending_mutations_by_dim.values().map(Vec::len).sum()
        })
    }

    /// Cumulative chunks patched by CoW flushes in this session.
    pub fn total_flushed_chunks(&self) -> usize {
        self.state
            .lock()
            .map_or(0, |state| state.total_flushed_chunks)
    }

    /// Cumulative block mutations flushed via CoW in this session.
    pub fn total_flushed_blocks(&self) -> usize {
        self.state
            .lock()
            .map_or(0, |state| state.total_flushed_blocks)
    }

    /// Receipt from the most recent non-empty CoW flush, if any.
    pub fn last_flush_receipt(&self) -> Option<FlushReceipt> {
        self.state
            .lock()
            .ok()
            .and_then(|state| state.last_flush_receipt)
    }

    /// Flushes any pending block mutations atomically via CoW into
    /// [`Self::region_dir`] and flushes connected `playerdata/<uuid>.dat`
    /// saves when `save_world` is `true`. When `save_world` is `false`,
    /// returns an empty [`FlushReceipt`] without touching disk.
    pub fn flush_world(&self) -> Result<FlushReceipt, ChunkSaveError> {
        if !self.config.save_world {
            return Ok(FlushReceipt::default());
        }
        let report = flush_pending_world_saves(
            &self.state,
            &self.world_dir,
            &self.region_dir,
            self.own_world,
            &self.flush_lock,
        )
        .map_err(ChunkSaveError::Io)?;
        Ok(FlushReceipt {
            region_files_written: report.region_files_written,
            chunks_modified: report.chunks_modified,
            chunks_preserved_untouched: 0,
            blocks_mutated: report.blocks_mutated,
            elapsed_ms: report.elapsed_ms,
        })
    }

    /// Number of background live ticks executed when
    /// `VanillaSessionConfig::live_tick_interval_ms` is enabled (`0` otherwise).
    pub fn live_ticks_executed(&self) -> u64 {
        self.live_ticks_executed.load(Ordering::SeqCst)
    }

    /// Loads one mod `.jar` byte stream into the live block-entity ticker.
    pub fn register_mod_be_bytes(
        &self,
        jar_bytes: &[u8],
    ) -> Result<ModBeJarLoadReceipt, String> {
        self.state
            .lock()
            .map_err(|_| "vanilla state lock poisoned".to_owned())?
            .mod_be_ticker
            .load_mod_jar_bytes(jar_bytes)
    }

    /// Registers one active mod block-entity tick target at `pos`.
    pub fn register_mod_be_instance(
        &self,
        pos: BlockPos,
        class_name: &str,
        method_name: &str,
        descriptor: &str,
    ) -> Result<usize, String> {
        self.state
            .lock()
            .map_err(|_| "vanilla state lock poisoned".to_owned())?
            .mod_be_ticker
            .register_live_instance(pos, class_name, method_name, descriptor)
    }

    /// Cumulative live loaded-mod block-entity ticker statistics.
    pub fn mod_be_stats(&self) -> ModBeStats {
        self.state
            .lock()
            .map_or_else(|_| ModBeStats::default(), |state| state.mod_be_ticker.stats())
    }

    /// Runs `f` with a read-only view of the live mod block-entity
    /// ticker while holding the session state lock.
    pub fn with_mod_be_ticker<R>(&self, f: impl FnOnce(&ModBeTicker) -> R) -> Option<R> {
        self.state
            .lock()
            .ok()
            .map(|state| f(&state.mod_be_ticker))
    }

    /// Spawns a simulated entity into the live `EntityWorldSim` and returns its slot index.
    pub fn spawn_sim_entity(
        &self,
        kind: EntityKind,
        x: i32,
        y: i32,
        z: i32,
        goal_x: i32,
        goal_z: i32,
    ) -> usize {
        self.state
            .lock()
            .map_or(0, |mut state| state.entity_sim.spawn(kind, x, y, z, goal_x, goal_z))
    }

    /// Places or clears a solid obstacle block in the live `EntityWorldSim`.
    pub fn set_sim_obstacle(&self, x: i32, y: i32, z: i32, solid: bool) {
        if let Ok(mut state) = self.state.lock() {
            state.entity_sim.set_obstacle(x, y, z, solid);
        }
    }

    /// Returns `(alive, total_moves, total_f10_skips)` for the live `EntityWorldSim`.
    pub fn entity_sim_stats(&self) -> (usize, u64, u64) {
        self.state.lock().map_or((0, 0, 0), |state| {
            let alive = state.entity_sim.alive.iter().filter(|&&a| a).count();
            (alive, state.total_entity_moves, state.total_entity_f10_skips)
        })
    }

    /// Total items conserved across survival inventories, drops, and furnaces.
    pub fn survival_conserved_items(&self) -> u64 {
        self.state
            .lock()
            .map_or(0, |state| state.survival.total_conserved_items())
    }

    /// Live survival world age in ticks.
    pub fn survival_world_age(&self) -> i64 {
        self.state.lock().map_or(0, |state| {
            i64::try_from(state.survival.clock.world_age).unwrap_or(i64::MAX)
        })
    }

    /// Live survival time of day in ticks (`0..24_000`, 0 = dawn).
    pub fn survival_time_of_day(&self) -> i64 {
        self.state.lock().map_or(0, |state| {
            i64::try_from(state.survival.clock.time_of_day).unwrap_or(i64::MAX)
        })
    }

    /// Number of live dropped-item entities.
    pub fn survival_drop_count(&self) -> usize {
        self.state
            .lock()
            .map_or(0, |state| state.survival.drops.len())
    }

    /// One-line live survival summary (clock, drops, conserved items).
    pub fn survival_summary(&self) -> String {
        self.state.lock().map_or_else(
            |_| "survival unavailable".to_owned(),
            |state| {
                format!(
                    "world_age={} time_of_day={} drops={} conserved={} players={}",
                    state.survival.clock.world_age,
                    state.survival.clock.time_of_day,
                    state.survival.drops.len(),
                    state.survival.total_conserved_items(),
                    state.survival.players.len(),
                )
            },
        )
    }

    /// Number of legacy Minecraft 1.7.10 (protocol 5) clients that completed login into Play.
    pub fn joins_1_7_10(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.joins_1_7_10)
    }

    /// Number of legacy Minecraft 1.12.2 (protocol 340) clients that completed login into Play.
    pub fn legacy_1_12_2_joins(&self) -> u64 {
        self.state
            .lock()
            .map_or(0, |state| state.legacy_1_12_2_joins)
    }

    /// Number of 1.7.10 / 1.12.2 Forge FML handshakes (`\0FML\0`) observed.
    pub fn fml_handshakes(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.fml_handshakes)
    }

    /// Number of Minecraft 1.20.1 (protocol 763) clients that completed login into Play.
    pub fn joins_1_20_1(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.joins_1_20_1)
    }

    /// Number of 1.20.1 Forge FML3 handshakes (`\0FML3\0`) observed.
    pub fn fml3_handshakes(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.fml3_handshakes)
    }

    /// Number of Minecraft 26.x modern (`protocol >= 770`) clients that completed login into Play.
    pub fn joins_26_x(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.joins_26_x)
    }

    /// Number of Minecraft 26.x modern (`protocol >= 770`) status/ping requests handled.
    pub fn pings_26_x(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.pings_26_x)
    }

    /// Number of incremental chunk lighting updates performed on live block edits.
    pub fn lighting_updates(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.lighting_updates)
    }

    /// Number of live `/dim` portal dimension switches completed.
    pub fn dimension_switches(&self) -> u64 {
        self.state
            .lock()
            .map_or(0, |state| state.dimension_switches)
    }

    /// Number of real `.mca` chunks streamed across live `/dim` switches.
    pub fn dim_chunks_streamed(&self) -> u64 {
        self.state
            .lock()
            .map_or(0, |state| state.dim_chunks_streamed)
    }

    /// Number of chunks streamed by walk-driven movement since boot.
    pub fn dynamic_chunks_streamed(&self) -> u64 {
        self.state
            .lock()
            .map_or(0, |state| state.dynamic_chunks_streamed)
    }

    /// The configuration this server was started with.
    pub fn config(&self) -> &VanillaSessionConfig {
        &self.config
    }

    /// Spawn block position used in the Play join burst (real
    /// `level.dat` spawn when the world provided one).
    pub fn spawn_pos(&self) -> (i32, i32, i32) {
        self.config.spawn_pos
    }

    /// Players currently in Play (reported by status ping `online`).
    pub fn online_players(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.online_players)
    }

    /// Block state recorded at `pos` by break/place gameplay, if any.
    pub fn block_state(&self, pos: WireBlockPos) -> Option<i32> {
        self.block_state_in(&DimensionId::overworld(), pos)
    }

    /// Block state recorded at `pos` in `dim` by break/place gameplay, if any.
    pub fn block_state_in(&self, dim: &DimensionId, pos: WireBlockPos) -> Option<i32> {
        self.state
            .lock()
            .ok()?
            .blocks_by_dim
            .get(dim)?
            .get(&pos)
            .copied()
    }

    /// Sets the block state recorded at `pos` (e.g. seeding a chest block
    /// before client interaction).
    pub fn set_block_state(&self, pos: WireBlockPos, block_state_id: i32) {
        if let Ok(mut guard) = self.state.lock() {
            guard
                .blocks_by_dim
                .entry(DimensionId::overworld())
                .or_default()
                .insert(pos, block_state_id);
        }
    }

    /// Optional extracted modpack content registry attached to this session.
    pub fn content_registry(&self) -> Option<&PackContentRegistry> {
        self.config.content_registry.as_deref()
    }

    /// Number of Configuration `ModdedRegistrySyncPayload` packets sent.
    pub fn modded_registry_syncs_sent(&self) -> u64 {
        self.state
            .lock()
            .map_or(0, |state| state.modded_registry_syncs_sent)
    }

    /// Number of Play join `UpdateRecipesS2C` packets sent.
    pub fn recipes_sent(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.recipes_sent)
    }

    /// Number of interactive container windows opened so far.
    pub fn containers_opened(&self) -> u64 {
        self.state
            .lock()
            .map_or(0, |state| state.containers_opened)
    }

    /// Number of validated container clicks processed so far.
    pub fn container_clicks(&self) -> u64 {
        self.state
            .lock()
            .map_or(0, |state| state.container_clicks)
    }

    /// Number of container windows closed via `CloseContainerC2S`.
    pub fn containers_closed(&self) -> u64 {
        self.state
            .lock()
            .map_or(0, |state| state.containers_closed)
    }

    /// Total items in the most recently opened/clicked container window.
    pub fn last_container_total_items(&self) -> Option<i64> {
        self.state
            .lock()
            .ok()
            .and_then(|state| state.last_container_total_items)
    }

    /// Number of block mutations applied so far.
    pub fn block_changes(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.block_changes)
    }

    /// Number of chat commands answered so far.
    pub fn chat_commands(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.chat_commands)
    }

    /// `ConfirmTeleportationC2S` packets acknowledged by clients.
    pub fn teleports_confirmed(&self) -> u64 {
        self.state
            .lock()
            .map_or(0, |state| state.teleports_confirmed)
    }

    /// `ChunkBatchReceivedC2S` packets acknowledged by clients.
    pub fn chunk_batches_acked(&self) -> u64 {
        self.state
            .lock()
            .map_or(0, |state| state.chunk_batches_acked)
    }

    /// `PlayKeepAliveC2S` replies acknowledged by clients.
    pub fn keep_alives_acked(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.keep_alives_acked)
    }

    /// Number of real `.mca` block entities hydrated across dimensions.
    pub fn hydrated_block_entities(&self) -> usize {
        self.state.lock().map_or(0, |state| {
            state
                .block_entities_by_dim
                .values()
                .map(BlockEntityStore::len)
                .sum()
        })
    }

    /// Cumulative block entities persisted via CoW in this session.
    pub fn total_flushed_block_entities(&self) -> usize {
        self.state
            .lock()
            .map_or(0, |state| state.total_flushed_block_entities)
    }

    /// `SwingArmC2S` packets handled in Play.
    pub fn arm_swings(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.arm_swings)
    }

    /// `PlayerCommandC2S` packets handled in Play.
    pub fn player_commands(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.player_commands)
    }

    /// `InteractEntityC2S` packets handled in Play.
    pub fn entity_interactions(&self) -> u64 {
        self.state
            .lock()
            .map_or(0, |state| state.entity_interactions)
    }

    /// `SetCreativeModeSlotC2S` packets handled in Play.
    pub fn creative_slot_updates(&self) -> u64 {
        self.state
            .lock()
            .map_or(0, |state| state.creative_slot_updates)
    }

    /// Whether any connected player currently has `sneaking` active.
    pub fn any_player_sneaking(&self) -> bool {
        self.state
            .lock()
            .is_ok_and(|state| state.peers.values().any(|peer| peer.sneaking))
    }

    /// Whether any connected player currently has `sprinting` active.
    pub fn any_player_sprinting(&self) -> bool {
        self.state
            .lock()
            .is_ok_and(|state| state.peers.values().any(|peer| peer.sprinting))
    }

    /// Most recent creative slot stack recorded for any connected player at `slot`.
    pub fn creative_slot(&self, slot: i16) -> Option<WireSlot> {
        self.state.lock().ok().and_then(|state| {
            state
                .peers
                .values()
                .find_map(|peer| peer.creative_slots.get(&slot).copied())
        })
    }

    /// Custom channels advertised by connecting clients during
    /// Configuration (`minecraft:register` / `neoforge:register`
    /// registration lists and direct channel payloads such as
    /// `fabric:registry/sync`), deduplicated in first-advertised
    /// order. Empty for vanilla clients that send no custom payloads.
    pub fn negotiated_channels(&self) -> Vec<String> {
        self.state
            .lock()
            .map_or_else(|_| Vec::new(), |state| state.negotiated_channels.clone())
    }

    /// Number of `RegistryDataS2C` packets sent in Configuration
    /// (11 on the desktop path, 5 on the legacy path).
    pub fn registry_count(&self) -> usize {
        if self.config.desktop_join {
            full_vanilla_1_21_1_registries().len()
        } else {
            minimal_vanilla_1_21_1_registries().len()
        }
    }

    /// Records one server tick sample into the live [`TickTelemetry`] ring buffer.
    pub fn record_tick_sample(&self, sample: TickSample) {
        if let Ok(mut guard) = self.state.lock() {
            guard.next_telemetry_tick = guard
                .next_telemetry_tick
                .max(sample.tick.saturating_add(1));
            guard.telemetry.record_tick(sample);
        }
    }

    /// Records execution cost and object counts for a chunk column in [`TickTelemetry`].
    pub fn record_chunk_hotspot(
        &self,
        chunk: ChunkPos,
        cost_us: u64,
        entities: u32,
        block_entities: u32,
    ) {
        if let Ok(mut guard) = self.state.lock() {
            guard
                .telemetry
                .record_chunk_cost(chunk, cost_us, entities, block_entities);
        }
    }

    /// Returns a point-in-time [`TelemetrySnapshot`] with up to `top_n` hottest chunks.
    pub fn telemetry_snapshot(&self, top_n: usize) -> TelemetrySnapshot {
        self.state.lock().map_or_else(
            |_| TickTelemetry::new(1).snapshot(top_n),
            |guard| guard.telemetry.snapshot(top_n),
        )
    }

    /// Stops accepting connections and joins the accept thread.
    pub fn shutdown(mut self) {
        self.stop();
    }

    fn stop(&mut self) {
        if self.stopped {
            return;
        }
        self.stopped = true;
        self.shutdown.store(true, Ordering::SeqCst);
        {
            let (lock, cvar) = &*self.ticker_wake;
            if let Ok(mut stopped) = lock.lock() {
                *stopped = true;
            }
            cvar.notify_all();
        }
        if let Some(thread) = self.ticker_thread.take()
            && thread.join().is_err()
        {
            eprintln!("vanilla session ticker thread panicked during shutdown");
        }
        if let Ok(wake) = TcpStream::connect(self.addr) {
            drop(wake);
        }
        if let Some(thread) = self.accept_thread.take()
            && thread.join().is_err()
        {
            eprintln!("vanilla session accept thread panicked during shutdown");
        }
        if self.config.save_world
            && !self.own_world
            && let Err(err) = flush_pending_world_saves(
                &self.state,
                &self.world_dir,
                &self.region_dir,
                self.own_world,
                &self.flush_lock,
            )
        {
            eprintln!("vanilla session coordinated save on shutdown failed: {err}");
        }
        if self.own_world && std::fs::remove_dir_all(&self.world_dir).is_err() {
            eprintln!(
                "vanilla session temp world cleanup failed: {}",
                self.world_dir.display()
            );
        }
    }
}

impl Drop for VanillaSessionServer {
    fn drop(&mut self) {
        self.stop();
    }
}
