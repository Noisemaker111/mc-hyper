# MC Hyper Pure-Blood Server (`blood-server/`)

Pure-Blood (`v0.0.19`) playable Minecraft 1.21.1 (protocol 767) multiplayer server workspace — zero JVM, zero Rust, zero `unsafe`.

## Workspace Layout

- Root `workspace.blood` + `package.lock` — unified Blood workspace uniting `blood-anvil/` (`anvil`, `anvil_bench`), `blood-worldgen/` (`worldgen`, read-only dependency of `mc_world`), and `blood-server/` (`mc-world`, `mc-tick`, `mc-proto`, `app`), with `verify` pinned as a `test_deps` dependency of `mc_world`.
- `mc-world/` (`package mc_world`, depends on `blood-anvil` and `blood-worldgen`) — Minecraft 1.21.1 world storage & concurrency core:
  - `palette.blood` — real MC 1.21.1 `16x16x16` `BlockPalette` (`SingleValue` 0-bit, `Indirect` 4..=8-bit, `Direct` 15-bit), non-spanning 64-bit word packing, unrolled 4-bit zero-alloc `unpack_into`, Vanilla 1.21.1 block state IDs (incl. Nether/End blocks, `nether_portal` `axis=x|z`, `end_portal`, `end_portal_frame` `eye=true|false`), and exact MC 1.21.1 Chunk Data wire encoding (`BlockPalette.encode_wire_into`, `write_var_int`).
  - `block_states_1211.blood` — complete 1,060-entry Vanilla Minecraft 1.21.1 default block-state lookup table (zero-alloc bidirectional `minecraft:*` name <-> protocol 767 numeric block state ID mapping).
  - `anvil_bridge.blood` — bridges `blood-anvil` (`anvil.*`) and `mc_world.Chunk`: decodes real 1.21.1 `.mca` chunks (with property-aware fluid/redstone/door/furnace/portal state decoding), `level.dat` (incl. `WorldGenSettings.seed`), `entities/r.*.mca`, and `.mca` `block_entities`, plus dimension-accurate 24-section Overworld and 16-section Nether/End `.mca` NBT serialization (`chunk_to_anvil_nbt_for_dim`).
  - `worldgen_bridge.blood` — wires `blood-worldgen` (`OverworldGenEngine`, SIMD 3D density, 15 biomes mapped to exact 1.21.1 protocol IDs, caves, aquifers, ores, trees) for seamless on-demand Overworld exploration past existing `.mca` regions, plus authentic deterministic Nether (`DIM-1`, `Y = 0..=127`) and The End (`DIM1`, `Y = 0..=255`) chunk generators.
  - `chunk.blood` — `16x384x16` Overworld `Chunk` (24 sections covering `Y = -64..=319`) and 16-section dimension slicing (`encode_wire_data_range`, `compute_motion_blocking_heightmap_from`, `surface_y_in_range`), exact per-section `non_air_count`, `dirty_mesh` / `dirty_section_mask`, `revision`, and `item_count`.
  - `anvil.blood` — self-contained minimal `.mca` / NBT helper for unit tests.
  - `region.blood` — canonically ordered `Shared<Mutex<Region>>` region-bucket storage (`Region`, `RegionBucket`, `WorldRegions`) locking strictly in ascending `RegionPos.canonical_key()` order (`transfer_items_ordered`, `swap_blocks_ordered`, `audit_two_regions_ordered`), plus `Region.remove_chunk` for clean unviewed chunk unloading.
  - `world_tests.blood` & `region_dpor_tests.blood` — unit tests + sibling `pkg/verify` DPOR model tests proving zero AB/BA deadlocks and exact item & non-air block conservation.
- `mc-tick/` (`package mc_tick`, benchmark entry `mc_tick.main`) — entity/mob/chunk simulation & visibility core:
  - `entities.blood` — `@derive(std.SoA)` `Entity` and `Player` tables + checked-slice `std.simd.f64x4` L1-tiled `trackXZ` visibility sweep (`sweep_track_xz_simd`, `sweep_track_xz_zero_alloc`, `is_entity_visible`).
  - `mobs.blood` — `@derive(std.SoA)` `Mob` & `MobPool` covering 15 real Vanilla 1.21.1 Overworld entity types (`cow`, `sheep`, `pig`, `chicken`, `zombie`, `skeleton`, `creeper`, `villager`, `wolf`, `horse`, `rabbit`, `armadillo`, `turtle`, `parrot`, `cat`) with exact protocol-767 IDs, ticking wander, real block-backed gravity/wall-collision/1-block-step-up/water-buoyancy, and hostile player aggro (incl. creeper fuse) at 20 TPS under `@budget(max_heap_allocs: 0)` with mirrored `Entity.SoA` coordinates for SIMD AOI culling.
  - `mesher.blood` — zero-allocation `mc_world.Chunk` face-culling mesher (`mesh_chunk_into`).
  - `tick_loop.blood` — deterministic 20 TPS tick loop (`TickWorld`, `TickState`, `step_tick_warm`, `@budget(max_heap_allocs: 0)` `step_tick_warm_zero_alloc`, `next_tick_deadline_ns`).
- `mc-proto/` (`package mc_proto`) — live Minecraft 1.21.1 (protocol 767) networking & multiplayer host:
  - `varint.blood` & `nbt.blood` — MC 1.21.1 VarInt, big-endian primitives, sign-extended `pack_block_pos_1211` / `unpack_block_pos_1211`, angle quantization, anonymous network NBT, and pure-Blood zlib threshold framing (`std.compress.deflate`).
  - `chunk_wire.blood` — serializes real `mc_world.Chunk` 24-section paletted data + `MOTION_BLOCKING` heightmap + 26-section daylight lighting directly into Vanilla 1.21.1 `ChunkData` (`0x27`) packets.
  - `packets.blood` — stock Vanilla 1.21.1 `SelectKnownPacks` (`minecraft:core:1.21.1`) negotiation serving all 11 official bare registries (4 dims, 64 biomes, 47 damage types, 9 wolves, 50 paintings, 7 chat types, 18 trim patterns, 10 trim materials, 43 banners, 42 enchantments, 19 jukebox songs) plus full valid inline-NBT fallback, real 1.21.1 `UpdateTags` (`minecraft:block`, `minecraft:item`, `minecraft:fluid`), `VanillaPlayLogin`, `OpenScreen` (`0x33`), `ContainerSetContent` (`0x13`), `ContainerSetSlot` (`0x15`), `ClickContainer` (`0x0E`), `SetHealth` (`0x5D`), `PlayerInfoUpdate`/`Remove`, `AddEntity`, `MoveEntityPosRot`, `TeleportEntity`, `RotateHead`, `RemoveEntities`, `BlockUpdate`, `AcknowledgeBlockChange`, `SetChunkCacheCenter` (`0x54`), `ForgetLevelChunk` (`0x21`), `SetTime` (`0x64`), `GameEvent` (`0x22`), and `SystemChatMessage` (`0x6C`).
  - `gameplay.blood` — 36-slot player inventory (`0..9` hotbar + `9..36` main storage), live 2×2 & 3×3 Vanilla shaped/shapeless crafting grid matcher (`ContainerClick 0x0E` + `/craft`), Vanilla 1.21.1 block hardness, tool speed multipliers, harvest tiers, and survival dig timing validation, reach & player/mob AABB collision checks, dropped `ItemEntity` physics & automatic pickup, and `/gamemode`/`/time`/`/weather`/`/give` parsers.
  - `world_ticks.blood` — deterministic binary min-heap `BlockTickScheduler` (`@budget(max_heap_allocs: 0)` `schedule` & `pop_due_zero_alloc`), exact Vanilla 1.21.1 redstone network solver (`redstone_wire` power `0..=15`, `lever`, `redstone_torch` inverter, `repeater` delays `1..=4`, `redstone_block`, `redstone_lamp`, `oak_door`/`iron_door`), and Overworld water/lava fluid flow (`level 0..=7` + falling `8`, infinite water sources, water+lava -> obsidian/cobblestone/stone).
  - `block_entities.blood` — live `.mca`-backed `BlockEntityStore` for `minecraft:chest` (`OpenScreen type=2`, 63-slot `ContainerClick`), `minecraft:furnace` / `blast_furnace` / `smoker` (`OpenScreen type=14/10/22`, 39-slot `ContainerClick`, 20 TPS fuel/cook progress `ContainerSetData 0x14`, `lit` block sync, e.g. `iron_ore + coal -> iron_ingot`), and `minecraft:sign` (`SignUpdate 0x35` -> `BlockEntityData 0x07`), persisted losslessly back to `.mca` on `/save-all` and shutdown.
  - `combat.blood` — real survival combat (`Interact 0x16` player-vs-mob & PvP weapon damage, hurt cooldown, knockback `SetEntityMotion 0x5A`, `DamageEvent 0x1A`, `HurtAnimation 0x24`, `EntityEvent 0x1F`, death loot drops & `SetExperience 0x5C`), hostile mob-vs-player attacks (`SetHealth 0x5D` + `PlayerCombatKill 0x3C`), food eating (`UseItem 0x39`) & hunger regen, `ClientCommand(PerformRespawn 0x09)` -> `Respawn 0x47` back to Overworld `level.dat` spawn, and Vanilla light-level hostile spawning at night.
  - `dimensions.blood` — multi-dimension storage (`DimWorld` for Nether `DIM-1/region/*.mca` and The End `DIM1/region/*.mca`), Obsidian Nether Portal frame detection & `flint_and_steel` ignition, `1:8` Overworld↔Nether coordinate scaling & safe arrival portal generation, 12-frame End Portal `ender_eye` activation & iconic `5x5` obsidian arrival platform at `(100, 48, 0)`, `/dim <overworld|nether|end>`, and clean zero-disconnect Protocol 767 `Respawn (0x47)` + `GameEvent (13)` + `ChunkBatch` transitions.
  - `world_host.blood` — owns DPOR-verified `mc_world.WorldRegions` buckets, O(1) `ChunkPos` index, real `level.dat`, `entities/r.*.mca`, and `block_entities` hydration on boot and dynamic chunk loads (`ensure_chunk_loaded`), `BlockTickScheduler`, `BlockEntityStore`, clean unviewed chunk unloading (`unload_unviewed_clean_chunks`), real 3D chunk block collision probing (`probe_mob_terrain`), lazy-invalidated cached zlib-framed `ChunkData` packets, `@derive(std.SoA)` `mc_tick.MobPool` + zero-alloc SIMD AOI scratch, `ItemDropPool`, world time/weather state, and 20-tick rolling MSPT/TPS telemetry.
  - `session.blood` — per-connection 1.21.1 state machine with `KnownPacks` negotiation, `ChunkBatchStart`/`ChunkBatchFinished` + `ChunkBatchReceived` (`0x08`) pacing, `ConfirmTeleport` (`0x00`), `KeepAlive` (`0x18`), `ClientTickEnd` (`0x09`), `ContainerClick` (`0x0E`) & `ContainerClose` (`0x0F`) 2×2/3×3 crafting, right-click `crafting_table` `OpenScreen` (`0x33`), timed survival digging (`PlayerAction 0x24`), player/mob AABB placement checks, dynamic chunk streaming, chat & slash commands, smooth `SetTime` progression, and real block-colliding SoA mob AI + O(1) bitset-diffed SIMD AOI broadcasting.
  - `server.blood` — non-blocking 20 TPS TCP event loop on `std.sys.Poll` + `std.sys.Signals` with `EINTR` retry and graceful linear handle cleanup.
  - `proto_tests.blood` — pure-Blood unit & multiplayer integration tests covering streaming across regions, gameplay loop, hotbar/craft/drops, persistence, and SoA mob AOI.
- `app/` (`package mchyper_blood`, binary entry `mchyper_blood.main`) — unified `mchyper-blood` server binary (`--host`, `--port`, `--radius`, `--compress`, `--max-players`, `--seed`, `--motd`, `--world <dir>`, `--autosave-ticks <n>`, `--mobs <n>`, `--mob-spread <r>`). Supports real `.mca` world loading via `blood-anvil`, dynamic exploration streaming, `/save-all`, periodic autosave, and atomic `SIGTERM` flush.
- `test_multiplayer_live.ts` — live TCP multi-client E2E & sustained 20/50-bot 20 TPS MSPT load verifier.
- `test_world_persistence_live.ts` — live TCP `--world <dir>` persistence (across `SIGTERM` restart + `/save-all`) & real Vanilla 1.21.1 `r.0.0.mca` boot verifier with full 1.21.1 `ChunkData` (`0x27`) wire section decoding.
- `test_phase3_live.ts` — live TCP Phase 3 E2E verifier (chat, `/gamemode`, `/time`, `/weather`, `/give`, survival drops, `/spawnmob`, 10-chunk walk + `/tp` across region boundary `r.0.0.mca -> r.1.0.mca` + distant `.mca` persistence across restart) and 1,000-mob + 50-bot 20 TPS live benchmark.
- `test_phase4_live.ts` — live TCP Phase 4 stock-client parity & real Vanilla 1.21.1 `.mca` save verifier (KnownPacks `minecraft:core:1.21.1` 11 bare registries + inline-NBT fallback, 3-registry `UpdateTags`, `ChunkBatchReceived` pacing across 49–289 real `.mca` chunks, real `level.dat` spawn + `entities/r.*.mca` hydration & block-colliding movement, survival digging hardness/timing, 2×2 `ContainerClick` crafting, 3×3 crafting table `OpenScreen`, and lossless `.mca` save & reload round-trip).
- `test_phase5_live.ts` — live TCP Phase 5 survival world simulation verifier against real Vanilla 1.21.1 `.mca` saves (redstone lever/wire/lamp/iron door, water flow + water+lava -> obsidian, `.mca` chest store + 200-tick live furnace smelting `iron_ore + coal -> iron_ingot` + sign `BlockEntityData` + `/save-all` & restart reload verification, and `Interact` melee combat + knockback + loot drop + XP + hostile zombie damage).
- `test_phase6_live.ts` — live TCP Phase 6 multi-dimension & on-demand `blood-worldgen` verifier against real Vanilla 1.21.1 `.mca` saves (Obsidian Nether Portal ignition + `1:8` scaling -> `DIM-1`, 12-frame `ender_eye` End Portal activation -> `DIM1` obsidian platform, far exploration into `region/r.3.3.mca` via `blood-worldgen`, atomic `/save-all` across `region/`, `DIM-1/region/`, and `DIM1/region/`, and lossless reload across `SIGTERM` restart).
- `bench_vs_mojang.ts` — paired same-machine head-to-head benchmark comparing `mchyper-blood` against stock Mojang `1.21.1/server.jar` on identical copies of real `vanilla-1.21.1-43f1ba732d/world` at `view-distance=8` with 10 moving Protocol-767 players.

## Verified Numbers on `dev-box`

Measured on `dev-box` (Intel Xeon E3-1270 v6 @ 3.80 GHz, 4C/8T, AVX2/x86-64-v3, Ubuntu 24.04) with Blood `0.0.19 (#5e13f0cd)`:

| Gate / Metric | Measured Result |
|---|---|
| `BLOOD_RT_SCRUB=1 blood test --release` (unified workspace incl. `blood-worldgen`) | **46/46 passed**, 0 failed, 0 skipped, 0 refused |
| `blood lint` (all `.blood` files across `blood-anvil` & `blood-server`) | **0 lint findings** |
| Release binary size (`mchyper-blood`, Phase 6: full multi-dimension + `blood-worldgen` + survival stack) | **1,624,944 B (1.55 MiB)** |
| **Phase 6 live multi-dim + `blood-worldgen` E2E (`test_phase6_live.ts --mode phase6-live`, real Vanilla 1.21.1 `--radius 3`)** | **OK**, 4,504 ms (`login_dims=3`, Nether `1:8` `(-4,93,0)` + `DIM-1/region/r.-1.0.mca`, End `(100,48,0)` + `DIM1/region/r.0.0.mca`, 49 `blood-worldgen` chunks + `region/r.3.3.mca`, `/save-all` 19 ms, **20.0 TPS**, **0.027 ms avg MSPT**, **14.5 MiB RSS** / **33.8 MiB `VmHWM`**) |
| **Phase 6 3-dimension `.mca` restart reload (`test_phase6_live.ts --mode verify-phase6-reload`)** | **OK**, 798 ms (reloaded `r.3.3.mca` `iron_block`, `DIM1/region/r.0.0.mca` `diamond_block`, `DIM-1/region/r.-1.0.mca` `gold_block` + bedrock, **20.0 TPS**, **0.021 ms avg MSPT**, **19.1 MiB RSS**, **exit 0**) |

### Paired Same-Machine Benchmark: `mchyper-blood` vs Stock Mojang `1.21.1/server.jar` (`dev-box`)

Sequential head-to-head run on `dev-box` (`bench_vs_mojang.ts`), loading fresh identical copies of real Vanilla 1.21.1 save `/srv/t3/.mmt/mc-hyper/worlds/vanilla-1.21.1-43f1ba732d/world` (`100 MiB` `.mca` regions, `view-distance=8` / `--radius 8` = 289 chunks, 70 real `.mca` mobs, 10 simultaneous moving Protocol-767 bots for 10s, Mojang bundler pre-unpacked before cold JVM boot):

| Metric | `mchyper-blood` (Pure Blood `0.0.19`, `BLOOD_RT_SCRUB=1`) | Stock Mojang `1.21.1/server.jar` (OpenJDK 25, `-Xms512M -Xmx2G`) | Ratio |
|---|---:|---:|---:|
| **Binary / JAR Footprint** | **1.55 MiB** native binary (0 JVM) | **49.24 MiB** JAR (+ OpenJDK 25 JRE) | **31.8× smaller** (JAR alone) |
| **Cold Boot-to-Ready** | **460 ms** (`gen_ms=456`, 289 `.mca` chunks + 70 mobs) | **24,930 ms** (`Done (3.089s)!` after JVM + bootstrap) | **54.2× faster** |
| **Idle RSS (0 players)** | **37.9 MiB** | **733.7 MiB** | **19.4× smaller** |
| **Active Steady RSS (10 bots)** | **53.1 MiB** | **881.8 MiB** | **16.6× smaller** |
| **Peak RSS (`VmHWM`)** | **62.4 MiB** | **885.6 MiB** | **14.2× smaller** |
| **Idle Tick MSPT** | **0.167 ms** | **6.9 ms** (P50 `1.3 ms`, P95 `41.0 ms`, P99 `57.1 ms`) | **41.3× lower** |
| **Active Tick MSPT (10 moving bots)** | **0.354 ms** (`mob_ai=0.055 ms`, 20.0 TPS, 3,240 chunks streamed) | **38.2 ms** (P50 `26.6 ms`, P95 `104.9 ms`, P99 `152.7 ms`, 632 chunks streamed) | **107.9× lower** |

> Scope note: `mchyper-blood` executes our implemented Vanilla 1.21.1 survival subset (multi-dimension worlds, real `.mca` chunks/entities/block entities, SoA mob AI with 3D block collision, redstone/fluids, combat/furnaces/chests/crafting/portals, on-demand `blood-worldgen`), whereas stock Mojang `1.21.1/server.jar` also runs full skylight/blocklight propagation, villager POI/brain, random block ticks, advancement/recipe/structure systems, and first-10s JIT warmup.
| Startup + 5×5 rich Overworld generation + 1,000 mixed mobs | **12 ms** |
| Real Vanilla 1.21.1 save boot (`--world`, `--radius 3`: 49 disk `.mca` chunks, 1.32M non-air blocks, `level.dat` spawn, 12 real `.mca` mobs) | **55–96 ms** ready, **0.021–0.025 ms avg MSPT** steady (**0.362 ms** active Phase 5 sim, `mob_ai=0.008–0.010 ms`), **10.3–27.2 MiB RSS** (**33.5 MiB `VmHWM`**) |
| Real Vanilla 1.21.1 save boot (`--world`, `--radius 8`: 289 disk `.mca` chunks, 8.85M non-air blocks, 70 real `.mca` mobs + 2 items) | **253 ms** ready, 12 paced batches, **20.0 TPS**, **39.9 MiB RSS** (**61.9 MiB `VmHWM`**) |
| Atomic `.mca` save (`/save-all` & `SIGTERM` shutdown flush on real Vanilla 1.21.1 save incl. `block_entities`) | **12–34 ms**, **exit 0**, lossless block, chest/furnace/sign, and entity reload across restart |

### Live TCP Multi-Client, Real Vanilla `.mca` Survival & 1,000-Mob 20 TPS Benchmark (`BLOOD_RT_SCRUB=1`)

| Live Test (against `mchyper-blood`) | Measured Result |
|---|---|
| **Phase 5 live survival simulation (`test_phase5_live.ts --mode phase5-live`, `--world <vanilla-1.21.1>`, `--radius 3`)** | **OK**, 12,991 ms (redstone lever->wire `power=15`->lamp `7417->7418` + iron door, water flow `level=1` + lava->obsidian `2354`, chest `diamond x5`, live 200-tick furnace smelt `iron_ore + coal -> iron_ingot`, sign `BlockEntityData`, melee `diamond_sword` cow kill + knockback + loot drop + XP, zombie player hit, `/save-all` 31 ms, **20.0 TPS**, **0.362 ms avg MSPT**, **27.2 MiB RSS**) |
| **Phase 5 `.mca` restart reload (`test_phase5_live.ts --mode verify-phase5-reload`)** | **OK**, 279 ms (re-opened persisted chest `diamond x5`, persisted furnace `iron_ingot x1`, persisted obsidian `2354`, 49 real Vanilla chunks + 12 `.mca` mobs, **0.021 ms avg MSPT**, **10.3 MiB RSS**) |
| **Phase 4 stock 1.21.1 join + real Vanilla `.mca` survival (`test_phase4_live.ts --radius 3`, `--world <vanilla-1.21.1>`)** | **OK**, 1,382 ms (`KnownPacks` 11 bare + inline 11 NBT registries, 3 `UpdateTags`, `[25,24]` paced batches, 12 real `.mca` mobs + 82 `MoveEntityPosRot`, timed survival dig + drop, 2×2 `ContainerClick` planks, 3×3 `OpenScreen type=11`, `/save-all` 12 ms, **0.025 ms avg MSPT**) |
| **Phase 4 real Vanilla `.mca` restart reload (`test_phase4_live.ts --mode verify-vanilla-reload`)** | **OK**, 580 ms (lossless reload of `crafting_table` `4277`, `diamond_block` `4276`, untouched Vanilla terrain, and 12 real `.mca` mobs) |
| Phase 3 dynamic exploration + gameplay (`test_phase3_live.ts --mode gameplay-and-explore`: chat, `/time`, `/weather`, `/gamemode`, `/give`, drops, `/spawnmob`, 10-chunk walk + `/tp` into `r.1.0.mca`) | **OK**, 628 ms (`center_updates=11`, `dyn_chunks=70`, `forgot_chunks=75`, `unloaded=74`, `TPS: 20.0`, `MSPT: 0.012 ms`) |
| Distant region persistence across `SIGTERM` restart (`test_phase3_live.ts --mode verify-distant-persist`) | **OK**, 115 ms (Bob `/tp`'s to chunk `(33,0)` in `r.1.0.mca` and decodes Alice's persisted `diamond_block` `4276` and broken air `0`) |
| **1,000 real block-colliding SoA mobs + 50 moving bots at 20 TPS** (`test_phase3_live.ts --mode bench-mobs --bots 50`, `--mobs 1000`, 64 ticks, 974,836 packets decoded) | **OK**, **20.0 TPS**, **1.876 ms avg MSPT** (**0.390 ms `mob_ai`** incl. 3D block collision + `@budget(max_heap_allocs: 0)` SoA tick), `mob_vis=17,728`, **11.6 MiB RSS (`VmHWM`)** |
| Persistence across `SIGTERM` restart (`test_world_persistence_live.ts`, `--world`) | **OK** (`/save-all` -> `r.0.0.mca` + `SIGTERM` -> `r.-1.-1.mca`, Bob decodes Alice's exact edited blocks after restart) |
| Real Vanilla 1.21.1 `r.0.0.mca` boot (`client-probe.ts` + `test_world_persistence_live.ts`) | **OK**, **98 ms** boot-to-join, 11 registries, 25 chunks, move + `/tps` OK |
| 3-client multiplayer E2E (`test_multiplayer_live.ts`: join + `MoveEntityPosRot` + `TeleportEntity` + `PlayerAction` break + `UseItemOn` place + reconnect + `/tps` + disconnect) | **OK**, 196 ms (`min_chunk_bytes=53,874 B`, `TPS: 20.0`, `MSPT: 0.009 ms`) |
| Sustained 20 moving bots (30 ticks, 23,940 peer packets decoded) | **OK**, **20.0 TPS**, **0.229 ms avg MSPT** (`vis_pairs=400`) |
| Sustained 50 moving bots (28 ticks, 144,550 peer packets decoded) | **OK**, **20.0 TPS**, **1.148 ms avg MSPT** (`vis_pairs=2500`) |
| Graceful `SIGTERM` shutdown | **Exit 0**, **0 stray processes** |

### Offline `mc-tick` Microbenchmark (5,000 Entities + 100 Players + 256 Chunks)

| Threads | Steady Tick (0 dirty) | Active Tick (16 dirty, 402.5k quads) | Burst Tick (all 256 dirty, 6.49M quads) |
|---|---:|---:|---:|
| `BLOOD_THREADS=4` | **0.188 ms best** / 0.230 ms mean | **2.240 ms best** / 2.937 ms mean | **26.472 ms best** / 34.501 ms mean |
| `BLOOD_THREADS=8` | 0.194 ms best / 0.282 ms mean | **1.409 ms best** / 2.286 ms mean | **23.783 ms best** / 28.396 ms mean |

## Building & Running on `dev-box`

```sh
# From repo root (or blood-server/)
blood check
blood lint blood-anvil/*.blood blood-anvil/bench/*.blood blood-server/mc-world/*.blood blood-server/mc-tick/*.blood blood-server/mc-proto/*.blood blood-server/app/*.blood
BLOOD_RT_SCRUB=1 blood test --release
blood build mchyper_blood.main -o ./mchyper-blood

# Start live 1.21.1 multiplayer server with real .mca world loading & atomic persistence
./mchyper-blood --host 0.0.0.0 --port 25565 --radius 2 --compress 256 --world /path/to/world
```
