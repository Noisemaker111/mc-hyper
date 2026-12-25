# `blood-anvil` — Pure-Blood Minecraft Anvil (`.mca`), Full NBT Codec & `mchyper-anvil` World CLI

Zero-C-FFI, zero-external-dependency Minecraft binary NBT + Anvil (`.mca`) + 1.21.1 chunk decoder/encoder + parallel world audit, repair, trim, defrag, and zero-copy search CLI (`mchyper-anvil`) written in pure Blood (`v0.0.19`), wired into `blood-server/`.

Uses Blood's standard library `std.compress.deflate` and `std.compress.gzip` directly (with reusable `InflateScratch` / `CompressScratch` buffers), `std.tasks.PoolTasks` work-stealing parallelism, and `std.sys.Fs.write_atomic` for crash-safe region updates.

## Layout

- `package.blood` — standalone `anvil` library package.
- `nbt.blood` — full Java Edition binary NBT DOM codec (`NbtRoot`, `NbtCompound`, `NbtList`, `NbtTag`): all 13 tag types (`End..LongArray`), big-endian, Java Modified UTF-8 (`0xC0 0x80` NUL + 6-byte CESU-8 supplementary surrogate pairs with SIMD UTF-8 fast path), bit-exact IEEE-754 float/double NaN & `-0.0` preservation, named-root disk NBT (`decode_nbt` / `encode_nbt*`), 1.20.2+/1.21.1 anonymous network NBT (`decode_network_nbt*`), and zero-allocation `skip_nbt_payload`.
- `arena.blood` — flat-arena owned NBT decoder (`NbtArena`, `decode_nbt_arena_into`, `decode_nbt_arena`, `encode_arena_into`, `to_nbt_root`): single compact 16-byte POD `ArenaNode` pool + single owned byte slab + reusable iterative stack (zero heap allocations on reuse across chunks in `PoolTasks`), zero-loop SWAR/SIMD (`u8x32`/`u8x16`) ASCII/MUTF-8 validation, O(1) primitive list & subtree skipping via `end_idx`, and AVX2 `u8x32.swizzle` big-endian array decoders (`bswap32_be_to_le_simd`, `bswap64_be_to_le_simd`).
- `tape.blood` — zero-copy borrowed SIMD NBT tape (`NbtTape`, `decode_nbt_tape_into`, `decode_nbt_tape`, `validate_strings_simd`, `to_nbt_root`): 16-byte `TapeEntry` descriptors pointing directly into borrowed pre-inflated chunk bytes with zero string/array copies, O(1) fast-skip for `ByteArray`/`IntArray`/`LongArray` and primitive lists, O(1) container skipping via `end_idx`, and AVX2/SSE SIMD string validation & array byte-swapping.
- `mca.blood` — full Anvil `.mca` region reader & writer: 8 KiB location + timestamp header parsing (`parse_region_header`), zero-byte empty region handling, GZip (1) / Zlib (2) / Uncompressed (3) decompression & compression via `std.compress.{deflate,gzip}`, compacted region writer (`encode_region`), first-fit free-sector single-chunk patcher (`patch_region_chunk_raw`), and atomic file replacement (`write_region_file_atomic`, `patch_region_file_atomic`).
- `chunk.blood` — Minecraft 1.21.1 chunk decoder (`decode_chunk_1_21_1` from DOM and `decode_chunk_1_21_1_bytes` direct streaming from raw NBT bytes): `sections`, `block_states` palette + non-spanning packed `long[]` (with 4-bit fast path), `biomes` palette + non-spanning packed `long[]` (1-bit min), `Heightmaps` (+ 256-column unpacker), `block_entities`, and `BlockLight`/`SkyLight`.
- `world_tools.blood` — Phase 3 parallel multi-region world engine (`discover_world_regions`, `scan_world`, `defrag_region_bytes`, `defrag_world`, `trim_region_bytes`, `trim_world`, `find_block_in_world`, `find_entity_in_world`, `find_nbt_key_in_world`):
  - **Multi-dimension discovery:** Overworld (`region/`, `entities/`, `poi/`), Nether (`DIM-1/`), End (`DIM1/`), and modded `dimensions/<namespace>/<name>/`, plus graceful handling of zero-byte `.mca` files and bounded-RAM (`128 MiB`) parallel batching.
  - **Parallel World Scanner & Census (`scan_world`):** chunk counts, `InhabitedTime` distribution histogram, lenient per-slot corruption & sector-overlap/truncation audit, reclaimable fragmentation bytes, exact block-state census via in-place packed-long histogramming, entity + recursive `Passengers` census, vanilla & modded block-entity counts, and POI record counts.
  - **Crash-Safe Defrag & Trim (`defrag_world`, `trim_world`):** zero-recompression raw-payload sector compaction preserving bit-exact compressed chunks, `InhabitedTime` + optional `--keep-spawn-radius` pruning, synchronized sibling `entities/` & `poi/` slot pruning, `--dry-run` preview, and atomic replacement via `std.sys.Fs.write_atomic`. Neither drops a chunk it cannot read (LZ4, external `.mcc`) or a record in a last sector the server never padded, and trim keeps any chunk without `InhabitedTime` (so pre-1.18 worlds are not trimmed).
  - **Zero-Copy World Search (`find_block_in_world`, `find_entity_in_world`, `find_nbt_key_in_world`):** palette-level O(1) fast-reject block search, entity + `Passengers` search, and flat L1 `TapeEntry` NBT key search outputting exact deterministic `(dim, x, y, z)` coordinates.
- `cli.blood` — `mchyper-anvil` CLI (`run_anvil_cli`, `run_anvil_cli_args`) supporting `scan`, `defrag`, `trim`, `find-block`, `find-entity`, and `find-nbt-key`.
- `anvil_tests.blood`, `arena_tape_tests.blood`, `world_tools_tests.blood` — unit, SIMD, `@budget(max_heap_allocs: 0)` reuse, round-trip, atomic disk, multi-dimension synthetic world, and real Vanilla 1.21.1 & Modded ATM10 `.mca` world tests.
- `bench/` — standalone binary (`anvil_bench.main`) serving both `mchyper-anvil` CLI subcommands (`scan`, `defrag`, `trim`, `find-block`, `find-entity`, `find-nbt-key`) and the paired region benchmark (`bench-anvil`).

## Verified Results on the Linux build host (`v0.0.19 #5e13f0cd`, Intel Xeon E3-1270 v6 4C/8T)

- **Quality gates:**
  - `blood check --all-errors`: `ok: check`
  - `blood lint blood-anvil/*.blood blood-anvil/bench/main.blood`: `ok: 0 lint findings`
  - `BLOOD_RT_SCRUB=1 blood test --release` (whole workspace including `blood-server/`, `blood-worldgen/`, `blood-mixin/`, `blood-mod-aot/`, `blood-jvm/`): **83/83 passed** (`16/16` in `blood-anvil`, 0 leaks / scrub clean)
  - Standalone `mchyper-anvil` release binary (`blood build anvil_bench.main --release -o mchyper-anvil`): **1,003 KB** (`1.0 MiB`, zero C-FFI)

### Phase 3: Full-World `mchyper-anvil` Benchmarks (`BLOOD_THREADS=8`, Real Worlds)

| Real World | Command | Time (8T) | Result / Throughput |
|---|---|---:|---|
| **Vanilla 1.21.1** (`100.07 MiB`, 43 `.mca`, 16,385 chunks, `378.54 MiB` uncomp) | `scan` (1.56B blocks) | **279.39 ms** | `58,646 ch/s` · `1,354.89 MiB/s` uncomp · `0` corruptions · `modded=0` |
| **Vanilla 1.21.1** (`100.07 MiB`) | `scan --no-blocks` | **245.04 ms** | `66,868 ch/s` · `1,544.83 MiB/s` uncomp |
| **Vanilla 1.21.1** (`100.07 MiB`) | `defrag` | **88.61 ms** | Rewrote 5 `.mca` atomically · reclaimed `20.00 KiB` -> `0 B` wasted |
| **Vanilla 1.21.1** (`100.05 MiB`) | `trim --min-inhabited 1 --keep-spawn-radius 8` | **251.48 ms** | Pruned `15,587` region + `466` sibling chunks · `100.05 -> 2.54 MiB` (**-97.5%**) |
| **Vanilla 1.21.1** (`100.07 MiB`) | `find-block minecraft:spawner` | **156.46 ms** | Exact `221` matches (`211/15,876` chunks) — 100% parity with `scan` & `SpawnData` |
| **Vanilla 1.21.1** (`100.07 MiB`) | `find-entity minecraft:villager` | **2.92 ms** | `17` matches across `10/426` entity chunks |
| **Vanilla 1.21.1** (`100.07 MiB`) | `find-nbt-key SpawnData` | **158.00 ms** | Exact `221` matches (`211/16,385` chunks) with exact block-entity `(x,y,z)` |
| **ATM10 8.7** (`140.38 MiB`, 55 `.mca` incl. 7 zero-byte, 17,359 chunks, `522.13 MiB` uncomp) | `scan` (1.56B blocks) | **392.07 ms** | `44,275 ch/s` · `1,331.74 MiB/s` uncomp · `13,200` block entities (`3,423` modded) |
| **ATM10 8.7** (`140.38 MiB`) | `scan --no-blocks` | **255.64 ms** | `67,904 ch/s` · **`2,042.45 MiB/s`** uncomp |
| **ATM10 8.7** (`140.38 MiB`) | `defrag --remove-empty` | **169.64 ms** | Rewrote 15 `.mca` + removed 7 empty `.mca` · reclaimed `336.00 KiB` -> `0 B` wasted |
| **ATM10 8.7** (`140.05 MiB`) | `trim --min-inhabited 1 --keep-spawn-radius 8` | **362.93 ms** | Pruned `15,587` region + `1,417` sibling chunks · `140.05 -> 3.88 MiB` (**-97.2%**) |
| **ATM10 8.7** (`140.38 MiB`) | `find-block minecraft:spawner` | **227.86 ms** | Exact `628` matches (`534/15,876` chunks) — 100% parity with `scan` |
| **ATM10 8.7** (`140.38 MiB`) | `find-entity minecraft:cow` | **5.72 ms** | Exact `76` matches (`39/683` entity chunks) — 100% parity with `scan` |
| **ATM10 8.7** (`140.38 MiB`) | `find-nbt-key neoforge:attachments` | **223.28 ms** | `7,758` matches across `6,861/17,359` chunks |

### Phase 2: Head-to-Head Single-Region Benchmark (`r.0.0.mca`, 1,024 chunks, 24,576 sections each, 7-run median & best)

Exact 6-field checksum verified across all modes (`chunks=1024`, `sumX=15872`, `sumZ=15872`, `sumDv=4049920`, `sections=24576`, `uncompBytes=24,053,946` Vanilla / `32,378,229` ATM10):

| World (`r.0.0.mca`) | Mode | 1T Med (Best) ms | 1T Med ch/s | 1T Med MB/s | 8T Med (Best) ms | 8T Med ch/s | 8T Med MB/s |
|---|---|---:|---:|---:|---:|---:|---:|
| **Vanilla 1.21.1** (`22.94 MiB`) | `raw_tape` (zero-copy SIMD tape) | **4.45** (4.39) | 230,121 | 5,155.2 | **1.53** (1.26) | 670,747 | 15,026.1 |
| **Vanilla 1.21.1** (`22.94 MiB`) | `raw_arena` (flat owned arena) | **8.84** (8.21) | 115,868 | 2,595.7 | **3.25** (2.53) | 314,853 | 7,053.3 |
| **Vanilla 1.21.1** (`22.94 MiB`) | `mca_tape` (inflate + tape) | **30.01** (27.38) | 34,126 | 764.5 | **10.35** (6.77) | 98,927 | 2,216.2 |
| **Vanilla 1.21.1** (`22.94 MiB`) | `mca_arena` (inflate + arena) | **28.37** (25.75) | 36,099 | 808.7 | **12.77** (8.82) | 80,193 | 1,796.5 |
| **ATM10 1.21.1** (`30.88 MiB`) | `raw_tape` (zero-copy SIMD tape) | **6.22** (5.87) | 164,718 | 4,967.0 | **1.94** (1.71) | 527,533 | 15,907.5 |
| **ATM10 1.21.1** (`30.88 MiB`) | `raw_arena` (flat owned arena) | **10.01** (9.78) | 102,252 | 3,083.4 | **3.52** (2.99) | 290,584 | 8,762.4 |
| **ATM10 1.21.1** (`30.88 MiB`) | `mca_tape` (inflate + tape) | **30.92** (30.05) | 33,116 | 998.6 | **9.54** (9.25) | 107,322 | 3,236.2 |
| **ATM10 1.21.1** (`30.88 MiB`) | `mca_arena` (inflate + arena) | **35.58** (35.16) | 28,780 | 867.9 | **11.13** (9.84) | 92,016 | 2,774.7 |

## Running on the Linux build host

```sh
blood check --all-errors
blood lint blood-anvil/*.blood blood-anvil/bench/main.blood
BLOOD_RT_SCRUB=1 blood test --release
blood build anvil_bench.main --release -o mchyper-anvil

# World Audit, Defrag, Trim & Zero-Copy Search CLI
BLOOD_THREADS=8 ./mchyper-anvil scan /path/to/world --top 20
BLOOD_THREADS=8 ./mchyper-anvil defrag /path/to/world --dry-run
BLOOD_THREADS=8 ./mchyper-anvil trim /path/to/world --min-inhabited 1200 --keep-spawn-radius 8 --dry-run
BLOOD_THREADS=8 ./mchyper-anvil find-block /path/to/world minecraft:spawner --limit 50
BLOOD_THREADS=8 ./mchyper-anvil find-entity /path/to/world minecraft:villager --limit 50
BLOOD_THREADS=8 ./mchyper-anvil find-nbt-key /path/to/world neoforge:attachments --limit 50

# Paired Single-Region Benchmark
BLOOD_THREADS=8 ./mchyper-anvil /path/to/r.0.0.mca
```
