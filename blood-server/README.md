# MC Hyper Pure-Blood Server (`blood-server/`)

Pure-Blood (`v0.0.19`) playable Minecraft 1.21.1 (protocol 767) multiplayer server workspace — zero JVM, zero Rust, zero `unsafe`.

## Workspace Layout

- Root `workspace.blood` + `package.lock` — unified Blood workspace uniting `blood-anvil/` (`anvil`, `anvil_bench`) and `blood-server/` (`mc-world`, `mc-tick`, `mc-proto`, `app`), with `verify` pinned as a `test_deps` dependency of `mc_world`.
- `mc-world/` (`package mc_world`, depends on `blood-anvil`) — Minecraft 1.21.1 world storage & concurrency core:
  - `palette.blood` — real MC 1.21.1 `16x16x16` `BlockPalette` (`SingleValue` 0-bit, `Indirect` 4..=8-bit, `Direct` 15-bit), non-spanning 64-bit word packing, unrolled 4-bit zero-alloc `unpack_into`, Vanilla 1.21.1 block state IDs, and exact MC 1.21.1 Chunk Data wire encoding (`BlockPalette.encode_wire_into`, `write_var_int`).
  - `block_states_1211.blood` — complete 1,060-entry Vanilla Minecraft 1.21.1 default block-state lookup table (zero-alloc bidirectional `minecraft:*` name <-> protocol 767 numeric block state ID mapping).
  - `anvil_bridge.blood` — bridges `blood-anvil` (`anvil.*`) and `mc_world.Chunk`: decodes real 1.21.1 `.mca` chunks directly via `anvil.decode_chunk_1_21_1_bytes`, encodes procedural chunks to full 1.21.1 `anvil.NbtRoot`, and patches player block edits directly into preserved chunk NBT (keeping untouched sections, block `Properties`, modded blocks, biomes, lighting, heightmaps, and block entities intact).
  - `chunk.blood` — `16x384x16` Overworld `Chunk` (24 sections covering `Y = -64..=319`), exact per-section `non_air_count`, `dirty_mesh` / `dirty_section_mask`, `revision`, `item_count`, `surface_y`, `compute_motion_blocking_heightmap`, deterministic terrain generators (`Chunk.generate_overworld`, `Chunk.generate_overworld_rich` with bedrock/deepslate/stone/iron ore/dirt/grass/sand/water/oak trees), and 24-section wire payload encoder (`Chunk.encode_wire_data`).
  - `anvil.blood` — self-contained minimal `.mca` / NBT helper for unit tests.
  - `region.blood` — canonically ordered `Shared<Mutex<Region>>` region-bucket storage (`Region`, `RegionBucket`, `WorldRegions`) locking strictly in ascending `RegionPos.canonical_key()` order (`transfer_items_ordered`, `swap_blocks_ordered`, `audit_two_regions_ordered`), plus `Region.remove_chunk` for clean unviewed chunk unloading.
  - `world_tests.blood` & `region_dpor_tests.blood` — unit tests + sibling `pkg/verify` DPOR model tests proving zero AB/BA deadlocks and exact item & non-air block conservation.
- `mc-tick/` (`package mc_tick`, benchmark entry `mc_tick.main`) — entity/mob/chunk simulation & visibility core:
  - `entities.blood` — `@derive(std.SoA)` `Entity` and `Player` tables + checked-slice `std.simd.f64x4` L1-tiled `trackXZ` visibility sweep (`sweep_track_xz_simd`, `sweep_track_xz_zero_alloc`, `is_entity_visible`).
  - `mobs.blood` — `@derive(std.SoA)` `Mob` & `MobPool` (cows, sheep, pigs, zombies, skeletons) ticking wander, gravity, Overworld terrain height, and hostile player aggro at 20 TPS under `@budget(max_heap_allocs: 0)` with mirrored `Entity.SoA` coordinates for SIMD AOI culling.
  - `mesher.blood` — zero-allocation `mc_world.Chunk` face-culling mesher (`mesh_chunk_into`).
  - `tick_loop.blood` — deterministic 20 TPS tick loop (`TickWorld`, `TickState`, `step_tick_warm`, `@budget(max_heap_allocs: 0)` `step_tick_warm_zero_alloc`, `next_tick_deadline_ns`).
- `mc-proto/` (`package mc_proto`) — live Minecraft 1.21.1 (protocol 767) networking & multiplayer host:
  - `varint.blood` & `nbt.blood` — MC 1.21.1 VarInt, big-endian primitives, sign-extended `pack_block_pos_1211` / `unpack_block_pos_1211`, angle quantization, anonymous network NBT, and pure-Blood zlib threshold framing (`std.compress.deflate`).
  - `chunk_wire.blood` — serializes real `mc_world.Chunk` 24-section paletted data + `MOTION_BLOCKING` heightmap + 26-section daylight lighting directly into Vanilla 1.21.1 `ChunkData` (`0x27`) packets.
  - `packets.blood` — all 11 Vanilla 1.21.1 Configuration registries, `VanillaPlayLogin`, `PlayerInfoUpdate`/`Remove`, `AddEntity`, `MoveEntityPosRot`, `TeleportEntity`, `RotateHead`, `RemoveEntities`, `BlockUpdate`, `AcknowledgeBlockChange`, `SetChunkCacheCenter` (`0x54`), `ForgetLevelChunk` (`0x21`), `ContainerSetSlot` (`0x15`), `SetTime` (`0x64`), `GameEvent` (`0x22`), and `SystemChatMessage` (`0x6C`).
  - `gameplay.blood` — 9-slot player hotbar (`ItemStack`), Vanilla 1.21.1 item-ID <-> block-state & survival drop tables, reach & player-AABB collision validation, dropped `ItemEntity` physics & automatic hotbar pickup, `/craft` recipes, and `/gamemode`/`/time`/`/weather`/`/give` parsers.
  - `world_host.blood` — owns DPOR-verified `mc_world.WorldRegions` buckets, O(1) `ChunkPos` index, dynamic on-demand `.mca`/procedural chunk loading (`ensure_chunk_loaded`) & clean unviewed chunk unloading (`unload_unviewed_clean_chunks`), lazy-invalidated cached zlib-framed `ChunkData` packets, `@derive(std.SoA)` `mc_tick.MobPool` + zero-alloc SIMD AOI scratch, `ItemDropPool`, world time/weather state, and 20-tick rolling MSPT/TPS telemetry.
  - `session.blood` — per-connection 1.21.1 state machine, dynamic chunk streaming on chunk-boundary crossings & `/tp`, multiplayer chat (`0x06` -> `0x6C`), slash commands (`/tp`, `/gamemode`, `/time`, `/weather`, `/give`, `/craft`, `/spawnmob`, `/save-all`, `/tps`), survival/creative break & hotbar-backed place with reach/collision checks, smooth `SetTime` broadcast, and zero-alloc SoA mob AI + O(1) bitset-diffed SIMD AOI entity broadcasting (`AddEntity`/`MoveEntityPosRot`/`RemoveEntities`).
  - `server.blood` — non-blocking 20 TPS TCP event loop on `std.sys.Poll` + `std.sys.Signals` with `EINTR` retry and graceful linear handle cleanup.
  - `proto_tests.blood` — pure-Blood unit & multiplayer integration tests covering streaming across regions, gameplay loop, hotbar/craft/drops, persistence, and SoA mob AOI.
- `app/` (`package mchyper_blood`, binary entry `mchyper_blood.main`) — unified `mchyper-blood` server binary (`--host`, `--port`, `--radius`, `--compress`, `--max-players`, `--seed`, `--motd`, `--world <dir>`, `--autosave-ticks <n>`, `--mobs <n>`, `--mob-spread <r>`). Supports real `.mca` world loading via `blood-anvil`, dynamic exploration streaming, `/save-all`, periodic autosave, and atomic `SIGTERM` flush.
- `test_multiplayer_live.ts` — live TCP multi-client E2E & sustained 20/50-bot 20 TPS MSPT load verifier.
- `test_world_persistence_live.ts` — live TCP `--world <dir>` persistence (across `SIGTERM` restart + `/save-all`) & real Vanilla 1.21.1 `r.0.0.mca` boot verifier with full 1.21.1 `ChunkData` (`0x27`) wire section decoding.
- `test_phase3_live.ts` — live TCP Phase 3 E2E verifier (chat, `/gamemode`, `/time`, `/weather`, `/give`, survival drops, `/spawnmob`, 10-chunk walk + `/tp` across region boundary `r.0.0.mca -> r.1.0.mca` + distant `.mca` persistence across restart) and 1,000-mob + 50-bot 20 TPS live benchmark.

## Verified Numbers on `dev-box`

Measured on `dev-box` (Intel Xeon E3-1270 v6 @ 3.80 GHz, 4C/8T, AVX2/x86-64-v3, Ubuntu 24.04) with Blood `0.0.19 (#5e13f0cd)`:

| Gate / Metric | Measured Result |
|---|---|
| `BLOOD_RT_SCRUB=1 blood test --release` (unified workspace) | **26/26 passed**, 0 failed, 0 skipped, 0 refused |
| `blood lint` (all `.blood` files across all 6 workspace members) | **0 lint findings** |
| Release binary size (`mchyper-blood`, Phase 3: streaming + gameplay + 1,000-mob SoA AI + `blood-anvil`) | **1,216,352 B (1.16 MiB)** |
| Startup + 5×5 rich Overworld generation + 1,000 mixed mobs | **16 ms** |
| Real Vanilla 1.21.1 `r.0.0.mca` world boot (`--world`, 9 disk + 16 gen chunks) | **22 ms** load / **36 ms** ready / **98 ms** boot-to-join (`client-probe.ts`, 236,044 non-air blocks, 45 distinct Vanilla states) |
| Atomic `.mca` save (`/save-all` & `SIGTERM` shutdown flush, incl. `r.1.0.mca`) | **0–1 ms** per dirty region, **exit 0**, exact block reload across restart |

### Live TCP Multi-Client, Exploration Streaming & 1,000-Mob 20 TPS Benchmark (`BLOOD_RT_SCRUB=1`)

| Live Test (against `mchyper-blood --radius 2 --compress 256`) | Measured Result |
|---|---|
| Phase 3 dynamic exploration + gameplay (`test_phase3_live.ts --mode gameplay-and-explore`: chat, `/time`, `/weather`, `/gamemode`, `/give`, drops, `/spawnmob`, 10-chunk walk + `/tp` into `r.1.0.mca`) | **OK**, 721 ms (`center_updates=11`, `dyn_chunks=75`, `forgot_chunks=75`, `unloaded=74`, `loaded=26`, `r.1.0.mca` saved in 1 ms) |
| Distant region persistence across `SIGTERM` restart (`test_phase3_live.ts --mode verify-distant-persist`) | **OK**, 139 ms (Bob `/tp`'s to chunk `(33,0)` in `r.1.0.mca` and decodes Alice's persisted `diamond_block` `4276` and broken air `0`) |
| **1,000 active SoA mobs + 50 moving bots at 20 TPS** (`test_phase3_live.ts --mode bench-mobs --bots 50`, `--mobs 1000`, 66 ticks, 901,736 packets decoded) | **OK**, **20.0 TPS**, **2.472 ms avg MSPT** (**1.340 ms last**, **0.188 ms `mob_ai`** `@budget(max_heap_allocs: 0)`), `mob_vis=17,726`, **11.2 MiB peak RSS (`VmHWM`)** |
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
