# `blood-mod-aot` — Content-Addressed Per-Mod-Hash JVM-to-Blood AOT Compiler

Pure-Blood (`v0.0.19`) ahead-of-time compiler that hashes any Java `.jar` mod by content (BLAKE3 + compiler version key), lifts real JVM bytecode into structured `@overflow(wrap)` Blood source code, compiles it with `blood build` into a cached native executable or C-ABI `.so` shared library (`--emit cdylib`), and explicitly classifies every unsupported method as `FALLBACK_INTERP` (for `blood-jvm`) with zero silent drops.

## Files

- `package.blood` / `package.lock` — standalone Blood package (`mod_aot`) using `pkg/zip` and `pkg/toml`
- `classfile.blood` — JVMS §4 classfile parser (Java 1.1–25 / major 69, all 17 CP tags, MUTF-8, `ConstantValue`, `Code` + `exception_table`) and recursive Jar-in-Jar (`META-INF/jars/*.jar`) + Fabric/NeoForge/Forge metadata loader
- `lower.blood` — JVM bytecode decoder, basic-block CFG builder, worklist stack/local type verifier, SSA-style IR lowering (primitive ops, shifts, bitwise, conversions, comparisons, branches, loops, `tableswitch`/`lookupswitch`, all 7 primitive array types with zero-copy borrow-safe ownership tracking, static fields + `<clinit>` / primitive-suffix `<clinit>` extraction, primitive-field instance structs, `invokestatic` call graph + JDK `Math`/`StrictMath`/`Integer`/`Long`/`Float`/`Double`/`Byte`/`Short`/`Boolean` intrinsics), 3-pass fixed-point call-graph closure, and 11-category explicit fallback taxonomy
- `emit.blood` — structured control-flow recovery emitter (relooper recovering single-block straight-line code, natural `loop { ... }` loops, and `if`/`else` regions for full LLVM optimization, with a dense `loop { match bb { ... } }` fallback for switches/irreducible CFGs), bounded `<128B` identifier mangling, `@overflow(wrap)` JVMS helpers, and `--emit exe` / `--emit cdylib` (`@export` C symbols)
- `cache.blood` — content-addressed per-mod cache (`<cache-dir>/<mod-hash>/`: `manifest.json`, `package.blood`, `mod_aot_gen.blood`, `mod_native` / `libmod_native.so`) + global `<cache-dir>/index.json`
- `main.blood` — CLI (`compile`, `inspect`, `run`, `bench`, `mc-proof`, `cache-list`)
- `aot_tests.blood` — self-contained unit & integration tests (passes under `BLOOD_RT_SCRUB=1 blood test --release`)

## Verified Measurements (`dev-box`, Xeon E3-1270 v6, Blood `v0.0.19 #5e13f0cd`, OpenJDK `25.0.5.1`)

### 1. Real Unmodified Minecraft 26.3 Server Classes (`blood-mod-aot mc-proof`)

Compiled straight from unmodified `minecraft-extracted_server.jar` (`Mth`, `BlockPos`, `ChunkPos`, `SectionPos`, `Xoroshiro128PlusPlus`) — **150/319 methods AOT-lowered (47.0%, 146/150 structured)**, including automatic `<clinit>` lowering for `BlockPos` (`PACKED_HORIZONTAL_LENGTH`, `X_OFFSET`, `Z_OFFSET`, masks computed from `Mth.smallestEncompassingPowerOfTwo` + `Mth.log2` with zero hardcoded constants):

| Real Unmodified MC 26.3 Method | `blood-mod-aot` Native | OpenJDK 25 HotSpot | Match |
|---|---|---|---|
| `Mth.murmurHash3Mixer(123456789)` | `-1168058214` | `-1168058214` | Bit-for-bit |
| `Mth.smallestEncompassingPowerOfTwo(30000000)` | `33554432` | `33554432` | Bit-for-bit |
| `Mth.floor(-12.34)` | `-13` | `-13` | Bit-for-bit |
| `Mth.sqrt(2.0f)` | `1.4142135` (`bits=1068827891`) | `1.4142135` (`bits=1068827891`) | Bit-for-bit |
| `ChunkPos.pack(-37, 512)` / `getX` / `getZ` / `hash` | `2203318222811` / `-37` / `512` / `253556476` | `2203318222811` / `-37` / `512` / `253556476` | Bit-for-bit |
| `SectionPos.asLong(12, -3, 45)` / `x` / `y` / `z` | `52776606367741` / `12` / `-3` / `45` | `52776606367741` / `12` / `-3` / `45` | Bit-for-bit |
| `BlockPos.asLong(123456, -64, -789012)` / `getX/Y/Z` | `33935598525796288` / `(123456, -64, -789012)` | `33935598525796288` / `(123456, -64, -789012)` | Bit-for-bit |

### 2. Real Unmodified Minecraft 26.3 & Fabric/Forge Mod JAR Coverage + Cache Hit Latency

| Real Unmodified JAR | Classes (Nested JARs) | AOT Lowered / Total (%) | Structured | Cold AOT Compile | Warm Cache Hit |
|---|---:|---:|---:|---:|---:|
| `minecraft-extracted_server.jar` (5 core math/pos classes) | 5 | **150 / 319 (47.0%)** | 146 | 4,945.51 ms | 25.18 ms (31 MB BLAKE3) |
| `minecraft-extracted_server.jar` (full 7,762-class inspect) | 7,762 (0) | **4,462 / 72,269 (6.1%)** | 4,401 | 1,122.09 ms (inspect) | — |
| `sodium-fabric-0.9.3+mc26.3.jar` (Java 25 / major 69) | 1,274 (9) | **522 / 7,100 (7.3%)** | 505 | 40.27 ms (inspect) | — |
| `fabric-api-0.102.0+1.21.jar` | 1,377 (48) | **340 / 6,383 (5.3%)** | 338 | 49.67 ms (inspect) | — |
| `waystones-fabric-1.21.1-21.1.19.jar` (end-to-end exe) | 296 (0) | **101 / 1,892 (5.3%)** | 101 | 698.20 ms (146 KB) | **1.54 ms** |
| `ferritecore-7.0.0-fabric.jar` (end-to-end exe) | 72 (0) | **18 / 379 (4.7%)** | 18 | 542.31 ms (135 KB) | **0.30 ms** |
| `lithium-fabric-0.15.2+mc1.21.1.jar` (exe + `cdylib`) | 615 (0) | **99 / 2,191 (4.5%)** | 97 | 973.58 ms exe / 1,695.37 ms `.so` (74 KB) | **1.22 ms** |
| `create-1.20.1-6.0.8.jar` | 2,687 (0) | **710 / 24,034 (2.9%)** | 710 | 213.52 ms (inspect) | — |

### 3. 3-Way Same-Machine Head-to-Head Benchmark (`real-mod-bench.jar`, `javac 25` + Real MC 26.3 Classes)

Cold AOT compile: **5,102.33 ms** (161/329 methods, 48.9%, 157 structured -> 414 KB native binary). **Warm cache hit: `0.16 ms`** (`hash=0.06 ms`). All 5 benchmarks verified **100% bit-for-bit identical** across all 3 engines:

| Benchmark (Exact Same `.jar`) | Bit-Exact Result | Blood AOT Native (in-proc) | HotSpot 25 C2 (warm) | AOT vs C2 (warm) | Blood AOT Cold Proc | HotSpot 25 Cold Proc | `blood-jvm` Interp | AOT vs `blood-jvm` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `tightIntLoop(500k) × 10` | `-996070623` | **0.285 ms** | 2.145 ms | **7.53× faster** | **1.091 ms** | 85.261 ms (78.1×) | 325.82 ms | **1,143× faster** |
| `sieveCount(10k) × 20` | `24580` | **1.155 ms** | 0.528 ms | 0.46× | **2.022 ms** | 85.605 ms (42.3×) | 34.83 ms | **30.2× faster** |
| `Mth.murmurHash3Mixer × 10M` | `-1963735210` | **32.901 ms** | 33.976 ms | **1.03× faster** | **33.339 ms** | 1,002.11 ms (30.1×) | 3,442.68 ms | **104.6× faster** |
| `BlockPos.asLong+getXYZ × 10M` | `5190145327829230150` | **33.864 ms** | 39.630 ms | **1.17× faster** | **37.126 ms** | 1,057.76 ms (28.5×) | 19,196.77 ms | **566.9× faster** |
| `ChunkNoiseKernel` (40 MC 16³ sections) | `1924821163834676499` | **0.739 ms** | 2.138 ms | **2.89× faster** | **1.626 ms** | 1,045.71 ms (643.1×) | 322.52 ms | **436.4× faster** |

### 4. Gates

- `blood check --all-errors`: `ok: check`
- `blood lint classfile.blood lower.blood emit.blood cache.blood main.blood aot_tests.blood`: `ok: 0 lint findings`
- `BLOOD_RT_SCRUB=1 blood test --release`: `5/5 passed, 0 failed, 0 skipped, 0 refused`

## Commands

```sh
blood check --all-errors
blood lint classfile.blood lower.blood emit.blood cache.blood main.blood aot_tests.blood
BLOOD_RT_SCRUB=1 blood test --release
blood build -o blood-mod-aot
./blood-mod-aot inspect path/to/mod.jar
./blood-mod-aot compile path/to/mod.jar --cache .aot-cache [--emit exe|cdylib]
./blood-mod-aot run path/to/mod.jar pkg/Class method "(I)I" 42 --cache .aot-cache
./blood-mod-aot mc-proof path/to/minecraft-extracted_server.jar --cache .aot-cache
./blood-mod-aot cache-list --cache .aot-cache
```
