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
  - `region.blood` — canonically ordered `Shared<Mutex<Region>>` region-bucket storage (`Region`, `RegionBucket`, `WorldRegions`) locking strictly in ascending `RegionPos.canonical_key()` order (`transfer_items_ordered`, `swap_blocks_ordered`, `audit_two_regions_ordered`).
  - `world_tests.blood` & `region_dpor_tests.blood` — unit tests + sibling `pkg/verify` DPOR model tests proving zero AB/BA deadlocks and exact item & non-air block conservation.
- `mc-tick/` (`package mc_tick`, benchmark entry `mc_tick.main`) — entity/chunk simulation & visibility core:
  - `entities.blood` — `@derive(std.SoA)` `Entity` and `Player` tables + checked-slice `std.simd.f64x4` L1-tiled `trackXZ` visibility sweep (`sweep_track_xz_simd`, `sweep_track_xz_zero_alloc`, `is_entity_visible`).
  - `mesher.blood` — zero-allocation `mc_world.Chunk` face-culling mesher (`mesh_chunk_into`).
  - `tick_loop.blood` — deterministic 20 TPS tick loop (`TickWorld`, `TickState`, `step_tick_warm`, `@budget(max_heap_allocs: 0)` `step_tick_warm_zero_alloc`, `next_tick_deadline_ns`).
- `mc-proto/` (`package mc_proto`) — live Minecraft 1.21.1 (protocol 767) networking & multiplayer host:
  - `varint.blood` & `nbt.blood` — MC 1.21.1 VarInt, big-endian primitives, sign-extended `pack_block_pos_1211` / `unpack_block_pos_1211`, angle quantization, anonymous network NBT, and pure-Blood zlib threshold framing (`std.compress.deflate`).
  - `chunk_wire.blood` — serializes real `mc_world.Chunk` 24-section paletted data + `MOTION_BLOCKING` heightmap + 26-section daylight lighting directly into Vanilla 1.21.1 `ChunkData` (`0x27`) packets.
  - `packets.blood` — all 11 Vanilla 1.21.1 Configuration registries, `VanillaPlayLogin`, `PlayerInfoUpdate`/`Remove`, `AddEntity`, `MoveEntityPosRot`, `TeleportEntity`, `RotateHead`, `RemoveEntities`, `BlockUpdate`, `AcknowledgeBlockChange`, and `SystemChatMessage`.
  - `world_host.blood` — owns DPOR-verified `mc_world.WorldRegions` buckets for a multi-chunk radius (`5x5 = 25` chunks across 4 regions by default), lazy-invalidated cached zlib-framed `ChunkData` packets, `mc_tick` SIMD visibility scratch, and 20-tick rolling MSPT/TPS telemetry.
  - `session.blood` — per-connection 1.21.1 state machine, multiplayer join/leave visibility (`PlayerInfoUpdate` + `AddEntity` + `MoveEntityPosRot`/`TeleportEntity` + `RotateHead` + `RemoveEntities`/`PlayerInfoRemove` driven by `mc_tick.sweep_track_xz_simd`), `PlayerAction` break & `UseItemOn` place mutating `mc_world.WorldRegions` with `BlockUpdate` broadcasts, and live `/tps`.
  - `server.blood` — non-blocking 20 TPS TCP event loop on `std.sys.Poll` + `std.sys.Signals` with `EINTR` retry and graceful linear handle cleanup.
  - `proto_tests.blood` — pure-Blood unit & 2-player multiplayer integration tests.
- `app/` (`package mchyper_blood`, binary entry `mchyper_blood.main`) — unified `mchyper-blood` server binary (`--host`, `--port`, `--radius`, `--compress`, `--max-players`, `--seed`, `--motd`, `--world <dir>`, `--autosave-ticks <n>`). Supports real `.mca` world loading via `blood-anvil`, `/save-all`, periodic autosave, and atomic `SIGTERM` flush.
- `test_multiplayer_live.ts` — live TCP multi-client E2E & sustained 20/50-bot 20 TPS MSPT load verifier.
- `test_world_persistence_live.ts` — live TCP `--world <dir>` persistence (across `SIGTERM` restart + `/save-all`) & real Vanilla 1.21.1 `r.0.0.mca` boot verifier with full 1.21.1 `ChunkData` (`0x27`) wire section decoding.

## Verified Numbers on `dev-box`

Measured on `dev-box` (Intel Xeon E3-1270 v6 @ 3.80 GHz, 4C/8T, AVX2/x86-64-v3, Ubuntu 24.04) with Blood `0.0.19 (#5e13f0cd)`:

| Gate / Metric | Measured Result |
|---|---|
| `BLOOD_RT_SCRUB=1 blood test --release` (unified workspace) | **24/24 passed**, 0 failed, 0 skipped, 0 refused |
| `blood lint` (all `.blood` files across all 6 workspace members) | **0 lint findings** |
| Release binary size (`mchyper-blood`, with full `blood-anvil` + 1,060 Vanilla 1.21.1 states) | **1,048,008 B (1,023.4 KiB)** |
| Startup + 5×5 rich Overworld generation (25 chunks, 4 regions) | **13 ms** |
| Real Vanilla 1.21.1 `r.0.0.mca` world boot (`--world`, 9 disk + 16 gen chunks) | **22 ms** load / **36 ms** ready / **98 ms** boot-to-join (`client-probe.ts`, 236,044 non-air blocks, 45 distinct Vanilla states) |
| Atomic `.mca` save (`/save-all` & `SIGTERM` shutdown flush) | **0 ms** per dirty chunk, **exit 0**, exact block reload across restart |

### Live TCP Multi-Client & 20 TPS MSPT Verification (`BLOOD_RT_SCRUB=1`)

| Live Test (against `mchyper-blood --radius 2 --compress 256`) | Measured Result |
|---|---|
| Persistence across `SIGTERM` restart (`test_world_persistence_live.ts`, `--world`) | **OK** (`/save-all` -> `r.0.0.mca` + `SIGTERM` -> `r.-1.-1.mca`, Bob decodes Alice's exact edited blocks after restart) |
| Real Vanilla 1.21.1 `r.0.0.mca` boot (`client-probe.ts` + `test_world_persistence_live.ts`) | **OK**, **98 ms** boot-to-join, 11 registries, 25 chunks, move + `/tps` OK |
| `client-probe.ts --mode status` | **OK**, 16 ms |
| `client-probe.ts --mode play` (1 bot, 11 registries, 25 chunks, move, `/tps`) | **OK**, 28 ms |
| `client-probe.ts --mode play --clients 20` (500 chunks streamed) | **OK**, 183 ms |
| `client-probe.ts --mode play --clients 50` (1,250 chunks streamed) | **OK**, 263 ms |
| 3-client multiplayer E2E (`test_multiplayer_live.ts`: join + `MoveEntityPosRot` + `TeleportEntity` + `PlayerAction` break + `UseItemOn` place + reconnect + `/tps` + disconnect) | **OK**, 135 ms (`min_chunk_bytes=53,874 B`, `TPS: 20.0`, `MSPT: 0.007 ms`) |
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
