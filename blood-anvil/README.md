# `blood-anvil` — Pure-Blood Minecraft Anvil (`.mca`) + Full NBT Codec

Zero-C-FFI, zero-external-dependency Minecraft binary NBT + Anvil (`.mca`) + 1.21.1 chunk decoder/encoder written in pure Blood (`v0.0.19`), wired into `blood-server/`.

Uses Blood's standard library `std.compress.deflate` and `std.compress.gzip` directly (with reusable `InflateScratch` / `CompressScratch` buffers) and `std.sys.Fs.write_atomic` for crash-safe region updates.

## Layout

- `package.blood` — standalone `anvil` library package.
- `nbt.blood` — full Java Edition binary NBT DOM codec (`NbtRoot`, `NbtCompound`, `NbtList`, `NbtTag`): all 13 tag types (`End..LongArray`), big-endian, Java Modified UTF-8 (`0xC0 0x80` NUL + 6-byte CESU-8 supplementary surrogate pairs with SIMD UTF-8 fast path), bit-exact IEEE-754 float/double NaN & `-0.0` preservation, named-root disk NBT (`decode_nbt` / `encode_nbt*`), 1.20.2+/1.21.1 anonymous network NBT (`decode_network_nbt*`), and zero-allocation `skip_nbt_payload`.
- `arena.blood` — flat-arena owned NBT decoder (`NbtArena`, `decode_nbt_arena_into`, `decode_nbt_arena`, `encode_arena_into`, `to_nbt_root`): single compact 16-byte POD `ArenaNode` pool + single owned byte slab + reusable iterative stack (zero heap allocations on reuse across chunks in `PoolTasks`), zero-loop SWAR/SIMD (`u8x32`/`u8x16`) ASCII/MUTF-8 validation, O(1) primitive list & subtree skipping via `end_idx`, and AVX2 `u8x32.swizzle` big-endian array decoders (`bswap32_be_to_le_simd`, `bswap64_be_to_le_simd`).
- `tape.blood` — zero-copy borrowed SIMD NBT tape (`NbtTape`, `decode_nbt_tape_into`, `decode_nbt_tape`, `validate_strings_simd`, `to_nbt_root`): 16-byte `TapeEntry` descriptors pointing directly into borrowed pre-inflated chunk bytes with zero string/array copies, O(1) fast-skip for `ByteArray`/`IntArray`/`LongArray` and primitive lists, O(1) container skipping via `end_idx`, and AVX2/SSE SIMD string validation & array byte-swapping.
- `mca.blood` — full Anvil `.mca` region reader & writer: 8 KiB location + timestamp header parsing (`parse_region_header`), zero-byte empty region handling, GZip (1) / Zlib (2) / Uncompressed (3) decompression & compression via `std.compress.{deflate,gzip}`, compacted region writer (`encode_region`), first-fit free-sector single-chunk patcher (`patch_region_chunk_raw`), and atomic file replacement (`write_region_file_atomic`, `patch_region_file_atomic`).
- `chunk.blood` — Minecraft 1.21.1 chunk decoder (`decode_chunk_1_21_1` from DOM and `decode_chunk_1_21_1_bytes` direct streaming from raw NBT bytes): `sections`, `block_states` palette + non-spanning packed `long[]` (with 4-bit fast path), `biomes` palette + non-spanning packed `long[]` (1-bit min), `Heightmaps` (+ 256-column unpacker), `block_entities`, and `BlockLight`/`SkyLight`.
- `anvil_tests.blood` & `arena_tape_tests.blood` — unit, SIMD, `@budget(max_heap_allocs: 0)` reuse, round-trip, atomic disk, and real Vanilla 1.21.1 & Modded ATM10 `.mca` 6-field parity tests.
- `bench/` — CLI verifier & benchmark (`anvil_bench.main`) exercising bit-for-bit NBT/Arena round-trips, SIMD tape validation, exact 6-field checksum parity (`chunks=1024`, `sumX=15872`, `sumZ=15872`, `sumDv=4049920`, `sections=24576`), and 7-iteration median & best 1T/`PoolTasks` parallel throughput.

## Verified Results on `dev-box` (`v0.0.19 #5e13f0cd`, Intel Xeon E3-1270 v6 4C/8T)

- **Quality gates:**
  - `blood check --all-errors`: `ok: check`
  - `blood lint` on all `blood-anvil/*.blood` + `blood-anvil/bench/main.blood`: `ok: 0 lint findings`
  - `BLOOD_RT_SCRUB=1 blood test --release` (whole workspace including `blood-server/`): **29/29 passed** (0 leaks / scrub clean)
  - `BLOOD_RT_SCRUB=1 BLOOD_THREADS=8 ./bench-anvil`: **PASS** across real Vanilla 1.21.1 & Modded ATM10 regions
  - Release CLI binary size (`blood build anvil_bench.main -o bench-anvil`): **605.8 KB** (`620,328` B, zero C-FFI)

### Head-to-Head Benchmark (`r.0.0.mca`, 1,024 chunks, 24,576 sections each, 7-run median & best)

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

## Running on `dev-box`

```sh
blood check --all-errors
blood lint blood-anvil/*.blood blood-anvil/bench/main.blood
BLOOD_RT_SCRUB=1 blood test --release
blood build anvil_bench.main -o bench-anvil
BLOOD_THREADS=8 ./bench-anvil
```
