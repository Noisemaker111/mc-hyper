# `blood-jvm` — Pure-Blood JVM `.jar`/`.class` Loader & Live Hybrid AOT + Bytecode Runtime

Standalone pure-Blood (`v0.0.19`) Java Classfile (JVMS §4) parser, recursive Jar-in-Jar Minecraft mod `.jar` loader, live hybrid AOT (`dlopen`/`dlsym` `libmod_native.so` + reentrant `VmHostCtx`/`ObjRef` fiber bridge) and JVM bytecode interpreter with `invokedynamic` (`LambdaMetafactory` + `StringConcatFactory`), automatic JVMS §5.5 `<clinit>` initialization chains, `multianewarray`, core JDK shims, and a native Blood host bridge (`mc/World` + event hooks) — built for MC Hyper's zero-JVM mod execution architecture.

## Files

- `package.blood` / `package.lock` — standalone package (`jvm`) using Blood's `pkg/zip`, `pkg/toml`, and thin `aot_bridge.c` FFI (`libdl`)
- `classfile.blood` — full JVMS §4 parser (Java 1.1 through Java 25 / major 69): all 17 constant pool tags, Java Modified UTF-8 decoder, access flags, fields, methods, `Code` attributes, `BootstrapMethods`, `SourceFile`, `Signature`, and `RuntimeVisible`/`RuntimeInvisible` annotations
- `jar.blood` — recursive `.jar` container scanner & bundle loader on `pkg/zip`, unpacking nested Jar-in-Jar (`META-INF/jars/*.jar`, up to depth 8) and extracting Fabric (`fabric.mod.json`), NeoForge (`META-INF/neoforge.mods.toml`), Forge (`META-INF/mods.toml`), Paper/Bukkit (`plugin.yml`/`paper-plugin.yml`), and `META-INF/MANIFEST.MF`
- `aot_bridge.c` / `aot.blood` — **live hybrid AOT dynamic loader & `VmHostCtx` bridge**:
  - Hashes each loaded `.jar` with BLAKE3 (`blood-mod-aot-v2.0` cache key), looks up `<cache-dir>/<mod-hash>/libmod_native.so` (or compiles it on demand via `blood-mod-aot --emit cdylib`), `dlopen`s the library (entering the Blood runtime thread cleanly), parses `manifest.json`, and binds every `AOT_LOWERED` method's `@export` symbol via `dlsym`.
  - Routes pure native methods through zero-overhead direct C-ABI dispatch (`jvm_aot_call_direct_reg6` / `slice`) and `VmHostCtx`-bridged methods through a 64-slot reentrant stackful fiber pool (zero-syscall x86-64 SysV asm context switch with `ucontext` fallback) so AOT code can allocate heap objects, read/write `ObjRef` fields/arrays, and call back into `blood-jvm` (`invokevirtual`/`invokedynamic`/shims/reentrant AOT) without reentrancy hazards or ownership violations.
- `interp.blood` — pure-Blood JVM bytecode interpreter + O(1) AOT interception in `exec_frame`:
  - Transparently routes `AOT_LOWERED` methods straight to `libmod_native.so` and `FALLBACK_INTERP` methods (e.g. `try/catch` blocks, `synchronized`) to the interpreter, sharing one `JvmHeap`, `ObjRef` ID space, static table, and exception state.
  - Topological superclass linking (`Vm.link_classes`), automatic JVMS §5.5 lazy `<clinit>` chains, `invokedynamic` (`LambdaMetafactory`, `StringConcatFactory`, `ObjectMethods`), `multianewarray`, `athrow` + `exception_table` unwinding, and native `mc/World` + event hook bridge.
- `shims.blood` — core JDK shims (`java/lang/String`, `StringBuilder`, `Object`, `Record`, `Math`, `System.arraycopy`, boxed primitives, `java/util/ArrayList`, `HashMap`, `Iterator`, `Arrays`, `Objects`, `StringConcatFactory` formatter, `Codec`/`StreamCodec` stubs)
- `main.blood` — CLI (`scan`, `run`, `run-jar`, `bench`, `mc-proof`, `mod-run`, with `--aot-cache DIR` enabling live hybrid AOT dispatch)
- `jvm_tests.blood` — 10 self-contained unit & integration tests (all JVMS §4/interpreter tests + `aot_runtime_cache_key_value_packing_and_fiber_pool`)

## Verified Measurements (`dev-box`, Xeon E3-1270 v6, Blood `v0.0.19 #5e13f0cd`, JDK `25.0.5.1`)

### 1. Live End-to-End Hybrid AOT + Interpreter Proof (`--aot-cache`, Zero JVM)

Real Java 25 (`javac 25`) mod JAR bundling unmodified MC 26.3 `Mth`/`ChunkPos`/`SectionPos`/`Vec3i` + `joml` `Vector3f`, where interpreted `onInitialize` / `hybridWorkload` (`try/catch` + `HashMap` + `LambdaMetafactory` + `StringConcatFactory`) call both `VmHostCtx` object-graph AOT methods (`BiomeProfile.<init>`/`score`/`describe`) and pure native MC 26.3 kernels inside `<cache>/<hash>/libmod_native.so` (passes under `BLOOD_RT_SCRUB=1`):

- **Bit-exact parity** vs HotSpot JDK 25 and pure `blood-jvm` interpreter:
  - `MOD_LOG`: `Biome[plains,h=64,score=1611]|payload=overworld:tick=1|loop=145179489|mc=-7814361855287050407`
  - `block(10,64,-5) = 1348`, `block_score(10) = 3960`, `hybridWorkload(5) = 3030101879981101376`
- **Live real-mod `dlopen` check (`sodium-fabric-0.9.3+mc26.3.jar`)**: `blood-jvm` `dlopen`s Sodium's `7.8 MB` `libmod_native.so`, resolves **6,007 native `@export` symbols** in `29.8–45.6 ms`, and executes `ColorARGB.pack(255, 10, 20, 30) = 520030740` (`aot_calls=1(direct=1)`, `ops=0` interpreted) bit-for-bit identical to HotSpot JDK 25.

| Hybrid Workload (Exact Same `.jar`, 5-run median) | `blood-jvm` Live Hybrid (Warm `.so`) | HotSpot JDK 25 | `blood-jvm` Pure Interp | Live Hybrid Speedup |
|---|---:|---:|---:|---|
| `mod-run` (`onInitialize` + hooks + `mc/World`, `BLOOD_RT_SCRUB=1`) | **0.48 ms exec** (`4.32 ms` total incl. 510 `dlsym`s) | — | 134.04 ms exec | **278×–304× faster** than pure interp |
| `hybridWorkload(5)` in-proc (`aot_calls=21`, `interp=1`, `cb=39`) | **4.08 ms** (best **3.52 ms**) | **4.39 ms** warm C2 / **21.31 ms** first-run | 2,143.76 ms | **1.08× faster than warm C2**, **5.22× faster than first-run**, **525× faster than pure interp** |
| `hybridWorkload(5)` cold process wall-clock | **12.38 ms** (best **10.53 ms**) | **1,074.78 ms** | 2,145 ms | **86.8× faster** than HotSpot JDK 25 |

### 2. Real Unmodified Minecraft 26.3 Server Classes (`blood-jvm mc-proof`, Zero JVM)

Loaded straight from `minecraft-extracted_server.jar` + nested `joml-1.10.9.jar` inside `minecraft-server.jar` (`BlockPos` deliberately loaded before `Vec3i`). Automatic `<clinit>` chain fired lazily with zero manual init calls:
`Vec3i -> Mth -> BlockPos -> ChunkPos -> SectionPos` (**989,630 ops**, **13 `invokedynamic`**, **1 `LambdaMetafactory` closure running 65,536 iterations of `Mth.lambda$static$0`**, **11.18 ms exec**, passes under `BLOOD_RT_SCRUB=1`):

| Real MC 26.3 Method | `blood-jvm` (Zero JVM) | HotSpot JDK 25 | Match |
|---|---|---|---|
| `BlockPos.asLong(123456, -64, -789012)` | `33935598525796288` | `33935598525796288` | Bit-for-bit |
| `BlockPos.getX/Y/Z(packed)` | `(123456, -64, -789012)` | `(123456, -64, -789012)` | Bit-for-bit |
| `new BlockPos(123456,-64,-789012).asLong()` | `33935598525796288` | `33935598525796288` | Bit-for-bit |
| `ChunkPos.pack(-37, 512)` | `2203318222811` | `2203318222811` | Bit-for-bit |
| `ChunkPos.getX / getZ / hash` | `-37 / 512 / 253556476` | `-37 / 512 / 253556476` | Bit-for-bit |
| `ChunkPos.containing(bp).pack()` | `-211802017227228` | `-211802017227228` | Bit-for-bit |
| `Mth.sin(1.0d)` / `Mth.cos(1.0d)` | `0.8414514` (`1062693212`) / `0.54033285` (`1057641281`) | `0.8414514` (`1062693212`) / `0.54033285` (`1057641281`) | Bit-for-bit |
| `Mth.log2(30_000_000)` | `24` | `24` | Bit-for-bit |
| `Mth.atan2(1.0, 2.0)` | `0.46364726346100127` | `0.4636472634610012` | 1 ULP (`5.5e-17`, `std.f64.asin` vs `StrictMath.asin`) |

### 3. Recursive Jar-in-Jar (`META-INF/jars/*.jar`) Scanning on Real Mod JARs

| Real Mod JAR | Nested JARs | Total Classes (Nested) | Nested Mods | `@Mixin` Classes | Time & Rate |
|---|---:|---:|---:|---:|---|
| `fabric-api-0.102.0+1.21.jar` | 48 | 1,377 (1,377) | 48 | 305 | **31.5 ms** (43,783 classes/s) |
| `fabric-api-0.106.1+1.21.2.jar` | 47 | 1,372 (1,372) | 47 | 303 | **29.4 ms** (46,720 classes/s) |
| `sodium-fabric-0.9.3+mc26.3.jar` (Java 25 / major 69) | 9 | 1,274 (478) | 9 | 222 | **27.8 ms** (45,820 classes/s) |
| 8-mod Fabric + NeoForge batch (above + `carryon`, `lithostitched`, `malilib`, `appleskin`, `betteradvancements`) | **104** | **4,548 (3,227)** | **104** | **862** | **97.9 ms** (**46,432 classes/s**, **128.9 MB/s**) |

### 4. Build, Check & Gate Numbers

- `blood check --all-errors`: `ok: check`
- `blood build --release -o blood-jvm`: **1.8 MiB**
- `blood lint classfile.blood jar.blood aot.blood interp.blood shims.blood main.blood jvm_tests.blood`: **0 findings**
- `BLOOD_RT_SCRUB=1 blood test --release`: **10/10 passed, 0 failed, 0 skipped, 0 refused**

## Commands

```sh
blood check --all-errors
blood lint classfile.blood jar.blood aot.blood interp.blood shims.blood main.blood jvm_tests.blood
BLOOD_RT_SCRUB=1 blood test --release
blood build --release -o blood-jvm
./blood-jvm scan path/to/mod.jar
./blood-jvm run-jar path/to/app.jar pkg/Class method "(I)Ljava/lang/String;" 7 [--aot-cache .aot-cache]
./blood-jvm mc-proof path/to/minecraft-extracted_server.jar path/to/minecraft-server.jar
./blood-jvm mod-run path/to/fabric-mod.jar [--aot-cache .aot-cache]
./blood-jvm bench path/to/jvm-bench.jar [--aot-cache .aot-cache]
```
