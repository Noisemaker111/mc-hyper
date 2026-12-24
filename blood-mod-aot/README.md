# `blood-mod-aot` — Content-Addressed Per-Mod-Hash JVM-to-Blood AOT Compiler

Pure-Blood (`v0.0.19`) ahead-of-time compiler that hashes any Java `.jar` mod + ordered active Mixin layers + refmap/loader version by content (composite BLAKE3 + compiler version key `blood-mod-aot-v4.1`, `AOT_COMPILER_VERSION` in [`cache.blood`](cache.blood)), lifts real JVM bytecode (including `try/catch`/`exception_table` and `synchronized`/`monitorenter`/`monitorexit`) into sharded `@overflow(wrap)` Blood source modules, compiles them with `blood build` into a cached native executable or C-ABI `.so` shared library (`--emit cdylib`), and explicitly classifies every remaining unsupported method as `FALLBACK_INTERP` (for `blood-jvm`) with zero silent drops.

## Files

- `package.blood` / `package.lock` — standalone Blood package (`mod_aot`) using `pkg/zip`, `pkg/toml` and the sibling [`blood-mixin`](../blood-mixin/README.md) package
- `classfile.blood` — JVMS §4 classfile parser (Java 1.1–25 / major 69, all 17 CP tags, MUTF-8, `ConstantValue`, `Code` + `exception_table`, `String`/`InvokeDynamic` CP helpers) and recursive Jar-in-Jar (`META-INF/jars/*.jar`) + Fabric/NeoForge/Forge metadata loader
- `lower.blood` — 2-stage JVM bytecode lowering:
  - **Pass 1A/2A/3A (Pure Zero-Overhead Native):** primitive ops, shifts, bitwise, conversions, comparisons, branches, loops, `tableswitch`/`lookupswitch`, all 7 primitive array types with zero-copy borrow-safe ownership tracking, static fields + `<clinit>` / primitive-suffix `<clinit>` extraction, primitive-field instance structs, direct `invokestatic` call graph + JDK `Math`/`StrictMath`/`Integer`/`Long`/`Float`/`Double`/`Byte`/`Short`/`Boolean` intrinsics.
  - **Pass 1B (`VmHostCtx` / `ObjRef` Shared-Heap Bridge + Phase 3 `try/catch` & `synchronized`):** lowers remaining object-graph methods (`L...;` descriptors, `<init>`, instance methods, `getfield`/`putfield`, `getstatic`/`putstatic`, `invokevirtual`/`invokespecial`/`invokeinterface`/`invokedynamic`, `new`/`anewarray`/`multianewarray`/`checkcast`/`instanceof`/`ldc`/`aaload`/`aastore`/`athrow`, `dup2_x1`/`dup2_x2`), **`exception_table` (`try/catch`/`try/finally`, multi-catch, `idiv`/`ldiv` divide-by-zero traps, deduplicated synthetic handler-dispatch blocks)**, and **`ACC_SYNCHRONIZED` + `monitorenter`/`monitorexit`** (with `defer` balanced monitor release on normal and exceptional returns) through a compact `ObjRef` (`u32`) handle + `VmHostCtx` (`u64`) callback ABI (`AotHostC`) while preserving zero-overhead direct calls into Pass 1A pure kernels.
  - **Live-stack register reuse (`alloc_reg`) + resolver-depth guard:** reuses pre-declared typed registers (`r0_i`, `r0_r`, ...) instead of per-instruction `let` bindings so giant generated Java methods stay well under Blood `0.0.19`'s `MAX_RESOLVE_DEPTH = 192`.
- `emit.blood` — structured control-flow recovery emitter (relooper recovering straight-line, `loop`, and `if`/`else` regions with dense `match` state-machine fallback), **sharded multi-file codegen (`EMIT_SHARD_SIZE = 48` methods/shard)** producing `mod_aot_common.blood`, `mod_aot_shard_NNN.blood`, sharded CLI dispatch (`mod_aot_cli_NNN.blood` + `mod_aot_main.blood`), and sharded `@export("aot_<fn>")` C-ABI trampolines (`reg6` for <=6 args, `slice` for 7+ args) + `aot_host_bridge.c`
- `cache.blood` — content-addressed per-mod & **composite modpack BLAKE3 cache** (`target JAR + ordered active Mixin JARs + refmap_version + loader_version + compiler_version`, `<cache-dir>/<mod-hash>/`: `manifest.json` with `mixin_layers`/`refmap_version`/`loader_version`/`host_fields`/`host_calls`/`host_consts`/`host_types`/`host_indys` + per-method `c_sym`/`abi`/`argc`/`ret`/`uses_host_ctx`, `package.blood`, sharded `.blood` files, `aot_host_bridge.c`, `mod_native` / `libmod_native.so`) + global `<cache-dir>/index.json`
- `main.blood` — CLI (`compile`, `weave-and-aot`, `inspect`, `run`, `bench`, `mc-proof`, `cache-list`)
- `aot_tests.blood` — self-contained unit & integration tests (passes under `BLOOD_RT_SCRUB=1 blood test --release`)

## Verified Measurements (Linux build host, Xeon E3-1270 v6, Blood `v0.0.19 #5e13f0cd`, OpenJDK `25.0.5.1`)

### 1. Real Unmodified Mod & MC 26.3 JAR AOT Coverage (Phase 1 -> Phase 2 -> Phase 3 `try/catch` + `synchronized`)

All 5 real unmodified Fabric/MC 26.3 mod JARs compile end-to-end to cached native `libmod_native.so` (`--emit cdylib`) with zero compiler errors (**0 `synchronized_or_monitor` fallbacks** across all 6 real JARs, **99.1%–99.81% concrete bytecode coverage**; the remaining 1–111 fallbacks are `<clinit>` methods run lazily by `blood-jvm`):

| Real Unmodified JAR | Phase 1 -> Phase 2 | Phase 3 AOT Coverage (`pure` + `host_bridged`) | Phase 2 -> Phase 3 Concrete Coverage | Shards | Cold `cdylib` Compile | Warm Hit | `.so` Size |
|---|---:|---:|---:|---:|---:|---:|---:|
| `ferritecore-7.0.0-fabric.jar` | 4.7% -> 80.7% | **322 / 379 (84.9%)** (`18` + `304`) | 94.2% -> **99.1%** (`322/325`) | 15 | **2.60 s** | **0.39 ms** | 477 KB |
| `lithium-fabric-0.15.2+mc1.21.1.jar` | 4.5% -> 89.0% | **1,966 / 2,191 (89.7%)** (`66` + `1,900`) | 98.6% -> **99.3%** (`1,966/1,979`) | 82 | **11.16 s** | **1.67 ms** | 2.6 MB |
| `waystones-fabric-1.21.1-21.1.19.jar` | 5.3% -> 92.8% | **1,764 / 1,892 (93.2%)** (`89` + `1,675`) | 99.3% -> **99.7%** (`1,764/1,769`) | 74 | **14.34 s** | **2.30 ms** | 2.4 MB |
| `sodium-fabric-0.9.3+mc26.3.jar` (Java 25, 9 nested JARs) | 7.3% -> 88.4% | **6,385 / 7,100 (89.9%)** (`454` + `5,931`) | 97.9% -> **99.5%** (`6,385/6,416`) | 263 | **56.55 s** | **8.89 ms** | 8.2 MB |
| `fabric-api-0.102.0+1.21.jar` (48 nested JARs) | 5.3% -> 85.0% | **5,515 / 6,383 (86.4%)** (`313` + `5,202`) | 98.1% -> **99.6%** (`5,515/5,539`) | 225 | **25.62 s** | **4.37 ms** | 6.5 MB |
| `minecraft-extracted_server.jar` (5 core math/pos classes) | 47.0% -> 99.6% | **318 / 319 (99.6%)** (`130` + `188`) | 99.7% -> **99.7%** (`318/319`) | — | **1.43 s** (`mc-proof` exe) | **25.12 ms** | 386 KB |
| `minecraft-extracted_server.jar` (full 7,762-class inspect) | 6.1% -> 95.4% | **69,691 / 72,269 (96.4%)** (`3,710` + `65,981`) | 98.8% -> **99.81%** (`69,691/69,821`) | 2,838 | 4.53 s (inspect) | — | — |

### 2. Real Unmodified Minecraft 26.3 Server Classes (`blood-mod-aot mc-proof`)

Compiled straight from unmodified `minecraft-extracted_server.jar` (`Mth`, `BlockPos`, `ChunkPos`, `SectionPos`, `Xoroshiro128PlusPlus`) — **318/319 methods AOT-lowered (99.6%)**, cold compile **1,581.57 ms** (down from 4,945.51 ms via sharded codegen), warm cache hit **24.13 ms**, 100% bit-for-bit identical to OpenJDK 25 HotSpot:

| Real Unmodified MC 26.3 Method | `blood-mod-aot` Native | OpenJDK 25 HotSpot | Match |
|---|---|---|---|
| `Mth.murmurHash3Mixer(123456789)` | `-1168058214` | `-1168058214` | Bit-for-bit |
| `Mth.smallestEncompassingPowerOfTwo(30000000)` | `33554432` | `33554432` | Bit-for-bit |
| `Mth.floor(-12.34)` | `-13` | `-13` | Bit-for-bit |
| `Mth.sqrt(2.0f)` | `1.4142135` (`bits=1068827891`) | `1.4142135` (`bits=1068827891`) | Bit-for-bit |
| `ChunkPos.pack(-37, 512)` / `getX` / `getZ` / `hash` | `2203318222811` / `-37` / `512` / `253556476` | `2203318222811` / `-37` / `512` / `253556476` | Bit-for-bit |
| `SectionPos.asLong(12, -3, 45)` / `x` / `y` / `z` | `52776606367741` / `12` / `-3` / `45` | `52776606367741` / `12` / `-3` / `45` | Bit-for-bit |
| `BlockPos.asLong(123456, -64, -789012)` / `getX/Y/Z` | `33935598525796288` / `(123456, -64, -789012)` | `33935598525796288` / `(123456, -64, -789012)` | Bit-for-bit |

### 3. 3-Way Same-Machine Head-to-Head Benchmark (`real-mod-bench.jar`, `javac 25` + Real MC 26.3 Classes)

All 5 pure-kernel benchmarks verified **100% bit-for-bit identical** across all 3 engines (see `blood-jvm/README.md` for Phase 2 live hybrid AOT+interpreter benchmarks):

| Benchmark (Exact Same `.jar`) | Bit-Exact Result | Blood AOT Native (in-proc) | HotSpot 25 C2 (warm) | AOT vs C2 (warm) | Blood AOT Cold Proc | HotSpot 25 Cold Proc | `blood-jvm` Interp | AOT vs `blood-jvm` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `tightIntLoop(500k) × 10` | `-996070623` | **0.285 ms** | 2.145 ms | **7.53× faster** | **1.091 ms** | 85.261 ms (78.1×) | 325.82 ms | **1,143× faster** |
| `sieveCount(10k) × 20` | `24580` | **1.155 ms** | 0.528 ms | 0.46× | **2.022 ms** | 85.605 ms (42.3×) | 34.83 ms | **30.2× faster** |
| `Mth.murmurHash3Mixer × 10M` | `-1963735210` | **32.901 ms** | 33.976 ms | **1.03× faster** | **33.339 ms** | 1,002.11 ms (30.1×) | 3,442.68 ms | **104.6× faster** |
| `BlockPos.asLong+getXYZ × 10M` | `5190145327829230150` | **33.864 ms** | 39.630 ms | **1.17× faster** | **37.126 ms** | 1,057.76 ms (28.5×) | 19,196.77 ms | **566.9× faster** |
| `ChunkNoiseKernel` (40 MC 16³ sections) | `1924821163834676499` | **0.739 ms** | 2.138 ms | **2.89× faster** | **1.626 ms** | 1,045.71 ms (643.1×) | 322.52 ms | **436.4× faster** |

### 4. Unified `weave-and-aot` Pipeline (`blood-mixin` In-Memory -> Sharded `libmod_native.so`)

The table below was measured on `blood-mod-aot-v4.0`. Newer `v4.1` Sodium+Nvidium coverage is recorded in [`scoreboard.md`](../scoreboard.md).

| Real Woven Modpack Input | Woven / Refmap | AOT Coverage (Concrete) | Shards | Cold Weave+AOT | Warm Cache Hit | `.so` Size |
|---|---:|---:|---:|---:|---:|---:|
| Multi-Mixin (`mod1`+`mod2`) + real MC 26.3 `Mth`/`ChunkPos`/`SectionPos`/`Vector3f` | 2 classes, 3 mixins, 6 refmaps, 3 SMTs | **472 / 473 (99.7%)** | 21 | **6.09 s** (`weave=1.26 ms`) | **0.38 ms** | — |
| Real 3-mod pack (`ferritecore`+`lithium`+`waystones`) + MC 26.3 core classes | 45 refmap remaps | **3,479 / 3,739 (93.0%, 99.46% concrete)** | 144 | **18.68 s** (`weave=13.34 ms`) | **3.28 ms** | 4.4 MB |
| Real `sodium` + `nvidium` woven onto MC 26.3 `net/minecraft/util/` (`--target-only`) | 2 classes (`SimpleBitStorage`, `ZeroBitStorage`), 2 mixins | **7,032 / 7,278 (96.6%, 99.65% concrete)** | 289 | **38.66 s** (`weave=51.18 ms`) | **25.14 ms** (26 MB target) | 9.1 MB |

### 5. Gates

- `blood check --all-errors`: `ok: check`
- `blood lint classfile.blood lower.blood emit.blood cache.blood main.blood aot_tests.blood`: `ok: 0 lint findings`
- `BLOOD_RT_SCRUB=1 blood test --release`: with `-k "mod_aot."`: `6/6 passed, 0 failed, 0 skipped, 0 refused` (checked 2026-12-24)
- `blood build --release -o blood-mod-aot`: **3.4 MiB** (3,611,296 bytes)

## Commands

```sh
blood check --all-errors
blood lint classfile.blood lower.blood emit.blood cache.blood main.blood aot_tests.blood
BLOOD_RT_SCRUB=1 blood test --release
blood build --release -o blood-mod-aot
./blood-mod-aot inspect path/to/mod.jar
./blood-mod-aot compile path/to/mod.jar --cache .aot-cache [--emit exe|cdylib] [--mixin-jar MIXIN.jar]... [--refmap-version V] [--loader-version V]
./blood-mod-aot weave-and-aot --target-jar path/to/mc.jar --mixin-jar mod1.jar [--mixin-jar mod2.jar]... [--refmap-version V] [--loader-version V] --cache .aot-cache [--emit cdylib|exe]
./blood-mod-aot run path/to/mod.jar pkg/Class method "(I)I" 42 --cache .aot-cache
./blood-mod-aot mc-proof path/to/minecraft-extracted_server.jar --cache .aot-cache
./blood-mod-aot cache-list --cache .aot-cache
```
