# `blood-anvil` — Pure-Blood Minecraft Anvil (`.mca`) + Full NBT Codec

Zero-C-FFI, zero-external-dependency Minecraft binary NBT + Anvil (`.mca`) + 1.21.1 chunk decoder/encoder written in pure Blood (`v0.0.19`), ready to wire into `blood-server/`.

Uses Blood's standard library `std.compress.deflate` and `std.compress.gzip` directly (with reusable `InflateScratch` / `CompressScratch` buffers) and `std.sys.Fs.write_atomic` for crash-safe region updates.

## Layout

- `package.blood` — standalone `anvil` library package (can be added directly as a workspace dep by `blood-server/`).
- `workspace.blood` — groups the `anvil` library (`.`) and CLI verifier/benchmark (`bench`).
- `nbt.blood` — full Java Edition binary NBT codec: all 13 tag types (`End..LongArray`), big-endian, Java Modified UTF-8 (`0xC0 0x80` NUL + 6-byte CESU-8 supplementary surrogate pairs with SIMD UTF-8 fast path), bit-exact IEEE-754 float/double NaN & `-0.0` preservation, named-root disk NBT (`decode_nbt` / `encode_nbt*`), 1.20.2+/1.21.1 anonymous network NBT (`decode_network_nbt` / `decode_network_nbt_prefix` / `encode_network_nbt*`), and zero-allocation `skip_nbt_payload`.
- `mca.blood` — full Anvil `.mca` region reader & writer: 8 KiB location + timestamp header parsing (`parse_region_header`), zero-byte empty region handling, GZip (1) / Zlib (2) / Uncompressed (3) decompression & compression via `std.compress.{deflate,gzip}`, compacted region writer (`encode_region`), first-fit free-sector single-chunk patcher (`patch_region_chunk_raw`), and atomic file replacement (`write_region_file_atomic`, `patch_region_file_atomic`).
- `chunk.blood` — Minecraft 1.21.1 chunk decoder (`decode_chunk_1_21_1` from DOM and `decode_chunk_1_21_1_bytes` direct streaming from raw NBT bytes): `sections`, `block_states` palette + non-spanning packed `long[]` (with 4-bit fast path), `biomes` palette + non-spanning packed `long[]` (1-bit min), `Heightmaps` (+ 256-column unpacker), `block_entities`, and `BlockLight`/`SkyLight`.
- `anvil_tests.blood` — unit + round-trip + atomic disk + real Vanilla & ATM10 `.mca` tests.
- `bench/` — CLI verifier & benchmark (`anvil_bench.main`) exercising bit-for-bit NBT round-trips, DOM vs. streaming parity, single-thread and `std.tasks.PoolTasks` parallel throughput.

## Verified Results on `dev-box` (`v0.0.19 #5e13f0cd`, Intel Xeon E3-1270 v6 4C/8T)

- **Quality gates:**
  - `blood check`: `ok: check` — **23 ms** warm no-op, **57 ms** warm 1-line incremental edit
  - `blood lint`: `ok: 0 lint findings`
  - `BLOOD_RT_SCRUB=1 blood test --release`: **8/8 passed** (0 leaks / scrub clean)
  - `BLOOD_RT_SCRUB=1 ./bench-anvil`: **PASS** across real Vanilla & ATM10 regions
  - Release CLI binary size (`blood build anvil_bench.main -o bench-anvil`): **728 KB** (zero C-FFI)

- **Real-world 8-region sweep (4 Vanilla 1.21.1 + 4 Modded ATM10 1.21.1 regions = 7,938 populated chunks, `DataVersion=3955`):**
  - **7,938 / 7,938** chunks passed **bit-for-bit NBT decode -> re-encode** verification.
  - **7,938 / 7,938** chunks passed **DOM vs. streaming `ChunkColumn` checksum parity**.
  - Decoded **190,512 sections**, **127,830,707 non-air blocks**, **12,192,768 biome cells**, **16,744 heightmaps** (all unpacked at 9-bit), and **2,614 block entities** (including **229,798** modded block palette entries such as `forbidden_arcanus:darkstone`, **32,293** modded biome entries such as `biomeswevegone:amaranth_grassland` / `biomeswevegone:baobab_savanna`, and **1,046** modded block entities such as `eternal_starlight:the_gatekeeper_spawner`).

### Benchmark (`r.0.0.mca`, 1,024 chunks, 24,576 sections each, best of 5 runs)

| World (`r.0.0.mca`) | File / Uncomp NBT | Mode | Time | Chunks/sec | Uncomp MB/s |
|---|---:|---|---:|---:|---:|
| **Vanilla 1.21.1** | 6.18 MB / 22.94 MB | `inflate_1T` (`std.compress.deflate`) | 18.67 ms | 54,861 | 1,229.00 |
| **Vanilla 1.21.1** | 6.18 MB / 22.94 MB | `dom_1T` (inflate + full NBT + chunk) | 100.85 ms | 10,154 | 227.47 |
| **Vanilla 1.21.1** | 6.18 MB / 22.94 MB | `stream_1T` (inflate + stream chunk) | 65.08 ms | 15,734 | 352.48 |
| **Vanilla 1.21.1** | 6.18 MB / 22.94 MB | `dom_8T_pool` (`PoolTasks`) | 34.64 ms | 29,560 | 662.21 |
| **Vanilla 1.21.1** | 6.18 MB / 22.94 MB | `stream_8T_pool` (`PoolTasks`) | 21.53 ms | **47,555** | **1,065.33** |
| **ATM10 1.21.1** | 8.44 MB / 30.88 MB | `inflate_1T` (`std.compress.deflate`) | 24.40 ms | 41,962 | 1,265.34 |
| **ATM10 1.21.1** | 8.44 MB / 30.88 MB | `dom_1T` (inflate + full NBT + chunk) | 131.05 ms | 7,814 | 235.62 |
| **ATM10 1.21.1** | 8.44 MB / 30.88 MB | `stream_1T` (inflate + stream chunk) | 83.16 ms | 12,313 | 371.29 |
| **ATM10 1.21.1** | 8.44 MB / 30.88 MB | `dom_4T_pool` (`PoolTasks`) | 49.41 ms | 20,723 | 624.88 |
| **ATM10 1.21.1** | 8.44 MB / 30.88 MB | `stream_4T_pool` (`PoolTasks`) | 32.11 ms | **31,889** | **961.60** |

## Running on `dev-box`

```sh
cd blood-anvil
blood check
blood lint
BLOOD_RT_SCRUB=1 blood test --release
blood build anvil_bench.main -o bench-anvil
BLOOD_THREADS=4 ./bench-anvil
```
