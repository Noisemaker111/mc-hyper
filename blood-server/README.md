# MC Hyper Pure-Blood Server (`blood-server/`)

Pure-Blood (`v0.0.19`) core workspace for MC Hyper's zero-JVM, zero-Rust Minecraft 1.21.1 server.

## Workspace Layout

- `workspace.blood` + `package.lock` — workspace root (`mc-world`, `mc-tick`, with `verify` pinned as a `test_deps` dependency of `mc_world`).
- `mc-world/` (`package mc_world`) — Minecraft 1.21.1 world storage & concurrency core:
  - `palette.blood` — real MC 1.21.1 `16x16x16` `BlockPalette` (`SingleValue` 0-bit, `Indirect` 4..=8-bit, `Direct` 15-bit), non-spanning 64-bit word packing, unrolled 4-bit zero-alloc `unpack_into`, and exact MC 1.21.1 Chunk Data wire encoding (`BlockPalette.encode_wire_into`, `write_var_int`).
  - `chunk.blood` — `16x384x16` Overworld `Chunk` (24 sections covering `Y = -64..=319`), exact per-section `non_air_count`, `dirty_mesh` / `dirty_section_mask`, `revision`, `item_count`, deterministic terrain generator (`Chunk.generate_overworld`), and full 24-section wire payload encoder (`Chunk.encode_wire_data`).
  - `anvil.blood` — Minecraft 1.21.1 Anvil `.mca` & binary NBT section/chunk encoder and decoder (`DataVersion = 3955`, Zlib compression via `std.compress.deflate`, 4096-byte sector framing, lossless round-trip across `SingleValue`, `Indirect`, and `Direct` sections).
  - `region.blood` — canonically ordered `Shared<Mutex<Region>>` region-bucket storage (`Region`, `RegionBucket`, `WorldRegions`) locking strictly in ascending `RegionPos.canonical_key()` order (`transfer_items_ordered`, `swap_blocks_ordered`, `audit_two_regions_ordered`).
  - `world_tests.blood` & `region_dpor_tests.blood` — unit tests + sibling `pkg/verify` DPOR model tests proving zero AB/BA deadlocks and exact item & non-air block conservation (plus shrunk replay traces for 1-line buggy mutants and a live `PoolTasks` stress test).
- `mc-tick/` (`package mc_tick`, binary entry `mc_tick.main`) — entity/chunk simulation & visibility core:
  - `entities.blood` — `@derive(std.SoA)` `Entity` and `Player` tables + checked-slice `std.simd.f64x4` L1-tiled `trackXZ` visibility sweep (`sweep_track_xz_simd`, `sweep_track_xz_zero_alloc`, `is_entity_visible`).
  - `mesher.blood` — zero-allocation `mc_world.Chunk` face-culling mesher (`mesh_chunk_into`, skipping empty air sections in O(1)).
  - `tick_loop.blood` — deterministic 20 TPS tick loop (`TickWorld`, `TickState`, `step_tick_warm`, `@budget(max_heap_allocs: 0)` `step_tick_warm_zero_alloc`, `next_tick_deadline_ns`) stepping entities and dirty chunks in parallel via `std.tasks.PoolTasks`.
  - `main.blood` & `tick_tests.blood` — benchmark CLI and determinism/parity/zero-alloc test suite.

## Plugging `mc-proto` Straight In Next

Add `"mc-proto"` to `blood-server/workspace.blood` and depend on `mc_world` and `mc_tick` via `.Path`:

- **Chunk Data packets (`ClientboundLevelChunkWithLightPacket`):** call `chunk.encode_wire_data()` (or `section.encode_wire_into(mut bytes)` + `mc_world.write_var_int`).
- **Block updates (`ServerboundUseItemOnPacket` / block break):** call `world.set_chunk_block(chunk_idx, lx, y, lz, state_id)?` (marks `dirty_mesh` & increments `revision`) or `mc_world.swap_blocks_ordered` / `mc_world.transfer_items_ordered` across `RegionBucket`s.
- **Player movement (`ServerboundMovePlayerPosPacket`):** call `world.set_player_position(player_idx, x, y, z)`.
- **Entity tracking (`ClientboundAddEntityPacket` / `MoveEntityPos`):** read `state.is_visible(ne, player_idx, entity_idx)` and `world.entities.view_of()` right after `mc_tick.step_tick_warm_zero_alloc(mut world, mut state)`.
- **20 TPS loop scheduling:** use `mc_tick.next_tick_deadline_ns(origin_ns, tick, cfg.tick_budget_ns)` around `step_tick_warm_zero_alloc`.
- **World persistence:** call `mc_world.encode_region_mca` / `mc_world.decode_chunk_from_mca` (and `encode_chunk_nbt` / `decode_chunk_nbt`).

## Verified Numbers on `dev-box`

Measured on `dev-box` (Intel Xeon E3-1270 v6 @ 3.80 GHz, 4C/8T, AVX2/x86-64-v3, Ubuntu 24.04) with Blood `0.0.19 (#5e13f0cd)`:

| Gate / Metric | Measured Result |
|---|---|
| `BLOOD_RT_SCRUB=1 blood test --release` | **10/10 passed**, 0 failed, 0 skipped, 0 refused |
| `blood lint` (all 11 workspace `.blood` files) | **0 lint findings** |
| Warm `blood check` (no-op) | **9 ms** |
| Warm `blood check` (1-line code edit in `tick_loop.blood`) | **53 ms** |
| Release binary size (`mc_tick.main`) | **464,336 B (453.5 KiB)** |
| `@budget(max_heap_allocs: 0)` warm tick step | **0 heap allocs** (`total_heap_allocs = 0`, `worker_max_allocs = 0`) |

### 20 TPS Tick Latency (5,000 Entities + 100 Players `trackXZ` + 256 Real `16x384x16` Chunks)

All runs verified deterministic (`quads = 6,491,346`, `checksum = 15468471292007520602` on 256-chunk burst, `allocs = 0`):

| Threads | Steady Tick (0 dirty) | Active Tick (16 dirty, 402.5k quads) | Burst Tick (all 256 dirty, 6.49M quads) |
|---|---:|---:|---:|
| `BLOOD_THREADS=1` | 0.192 ms best / 0.212 ms mean | 5.582 ms best / 5.922 ms mean | 88.163 ms best / 92.872 ms mean |
| `BLOOD_THREADS=2` | 0.187 ms best / 0.226 ms mean | 2.950 ms best / 4.101 ms mean | 45.699 ms best / 52.094 ms mean |
| `BLOOD_THREADS=4` | **0.188 ms best** / 0.230 ms mean | **2.240 ms best** / 2.937 ms mean | **26.472 ms best** / 34.501 ms mean |
| `BLOOD_THREADS=8` | 0.194 ms best / 0.282 ms mean | **1.409 ms best** / 2.286 ms mean | **23.783 ms best** / 28.396 ms mean |
| `BLOOD_THREADS=4` + `BLOOD_RT_SCRUB=1` | **0.186 ms best** / 0.232 ms mean | **2.257 ms best** / 2.787 ms mean | **27.206 ms best** / 33.584 ms mean |

## Running Verification on `dev-box`

```sh
cd blood-server
blood check
blood lint mc-world/*.blood mc-tick/*.blood
BLOOD_RT_SCRUB=1 blood test --release
blood build mc_tick.main -o ./mc-tick-bench
BLOOD_THREADS=4 ./mc-tick-bench
```
