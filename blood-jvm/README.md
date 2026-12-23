# `blood-jvm` — Pure-Blood JVM `.jar`/`.class` Loader & Bytecode Interpreter Core

Standalone pure-Blood (`v0.0.19`) Java Classfile (JVMS §4) parser, Minecraft mod `.jar` scanner, and JVM bytecode interpreter with a native Blood host bridge (`mc/World`) — built for MC Hyper's zero-JVM mod execution architecture.

## Files

- `package.blood` / `package.lock` — standalone package (`jvm`) using Blood's `pkg/zip` and `pkg/toml`
- `classfile.blood` — full JVMS §4 parser (Java 1.1 through Java 25 / major 69): all 17 constant pool tags (`Utf8`, `Integer`, `Float`, `Long`, `Double`, `Class`, `String`, `Fieldref`, `Methodref`, `InterfaceMethodref`, `NameAndType`, `MethodHandle`, `MethodType`, `Dynamic`, `InvokeDynamic`, `Module`, `Package`), Java Modified UTF-8 decoder (fast-path ASCII + `0xC0 0x80` NUL + 6-byte CESU-8 supplementary surrogate pairs), access flags, fields, methods, `Code` attributes (max_stack/max_locals/bytecode/exception_table), `BootstrapMethods`, `SourceFile`, `Signature`, and `RuntimeVisible`/`RuntimeInvisible` annotations
- `jar.blood` — `.jar` container scanner on `pkg/zip` with reusable `DecodeScratch` + buffer, extracting Fabric (`fabric.mod.json` via `std.json.Cursor`), NeoForge (`META-INF/neoforge.mods.toml` via `pkg/toml`), Forge (`META-INF/mods.toml`), Paper/Bukkit (`plugin.yml`/`paper-plugin.yml`), and `META-INF/MANIFEST.MF`
- `interp.blood` — pure-Blood JVM bytecode interpreter: split immutable `LoadedClass` store vs mutable `VmState` (zero bytecode cloning), pre-allocated flat operand stack + locals arena (zero heap allocation per call frame), typed SoA `JvmHeap`, full int/long/float/double arithmetic, shifts, conversions, branches, `tableswitch`/`lookupswitch`, primitive & reference arrays, objects/fields/statics/inheritance/virtual dispatch, `athrow` + `exception_table` unwinding, and native Blood host bridge (`mc/World.getBlockState`/`setBlockState`/`fillBox`/`getBlockCount` + `java/lang/Math`/`Float`/`Double`/`Integer`/`String`)
- `main.blood` — CLI (`scan <jar...>`, `run <class|jar> <class> <method> <desc> [int_args...]`, `bench <bench.jar>`)
- `jvm_tests.blood` — self-contained unit & integration tests (MUTF-8, all 17 CP tags + `@Mixin` annotation, Fabric/NeoForge JAR scanning, loops/recursion/arrays, objects/virtual dispatch/exceptions/`mc/World` host bridge)

## Verified Measurements (`dev-box`, Xeon E3-1270 v6, Blood `v0.0.19 #5e13f0cd`)

### Real Mod & Minecraft JAR Scanning (0 panics, 0 leaks under `BLOOD_RT_SCRUB=1`)

| Corpus | JARs | Classes | Methods (`Code`) | CP Entries | Bytecode | Annotations (`@Mixin`) | Unscrubbed Time & Rate | `BLOOD_RT_SCRUB=1` Time & Rate |
|---|---:|---:|---:|---:|---:|---:|---|---|
| Real Fabric + NeoForge mods (`fabric-api`, `carryon`, `lithostitched`, `malilib`, `appleskin`, `betteradvancements`, `xaeroworldmap`, `xaerominimap`, `handcrafted`, `modmenu`) | 10 | 1,688 | 13,121 (12,501) | 270,003 | 633 KB | 818 (79) | **35.9 ms** (**47,063 classes/s**, **192.8 MB/s**) | **86.0 ms** (**19,626 classes/s**, **80.4 MB/s**) |
| Real Minecraft 26.3 Server (`minecraft-extracted_server.jar`, Java 25 / major 69) | 1 | 7,762 | 72,269 (69,821) | 1,533,184 | 2.88 MB | 1,130 (0) | **237.0 ms** (**32,745 classes/s**, **175.4 MB/s**) | **610.8 ms** (**12,708 classes/s**, **68.1 MB/s**) |

### Real `javac 25` Bytecode Interpreter & Native `mc/World` Bridge Benchmarks

All outputs verified bit-for-bit against HotSpot JDK 25 (`java 25.0.5.1`):

| Benchmark | Result (matches HotSpot) | Ops Executed | Native Calls | Release Rate | `BLOOD_RT_SCRUB=1` Rate |
|---|---|---:|---:|---|---|
| `tightIntLoop(500_000)` × 10 | `491571472` | 75,000,090 | 0 | **159.0 Mops/s** (471.6 ms) | **168.6 Mops/s** (444.8 ms) |
| `sieveCount(10_000)` × 20 | `1229` | 7,533,780 | 0 | **144.6 Mops/s** (52.1 ms) | **152.2 Mops/s** (49.5 ms) |
| `virtualDispatchSum(50_000)` × 5 (`BlockRule`/`BoostedRule`) | `-2106817296` | 5,375,400 | 20 | **57.2 Mops/s** (94.0 ms) | **35.5 Mops/s** (151.6 ms) |
| `worldCarveTick(16)` × 10 (`mc/World` host bridge) | `2176`, `non_air=256`, `block(0,64,0)=11` | 93,850 | 7,680 | **133.2 Mops/s** (0.704 ms = **70.4 µs/tick**) | **80.5 Mops/s** (1.166 ms) |

Real unmodified Minecraft 26.3 server methods executed straight out of `minecraft-extracted_server.jar`:
- `net/minecraft/util/Mth.murmurHash3Mixer(123456789)` → `-1168058214` (28 ops, 10.4 µs; exact match)
- `net/minecraft/util/Mth.smallestEncompassingPowerOfTwo(1000)` → `1024` (38 ops, 3.1 µs; exact match)
- `net/minecraft/util/Mth.clamp(42, 0, 15)` → `15` (6 ops, 2 native `Math.min/max` calls, 8.6 µs; exact match)

### Build, Check & Gate Numbers

- `blood check`: `ok: check` (**16 ms** warm no-op, **73 ms** warm 1-line edit)
- `blood lint classfile.blood jar.blood interp.blood main.blood jvm_tests.blood`: **0 findings**
- `BLOOD_RT_SCRUB=1 blood test --release`: **5/5 passed, 0 failed, 0 refused**
- Standalone release binary (`blood build -o blood-jvm`): **1,071,512 bytes (1.02 MiB)**

## Commands

```sh
blood check
blood lint classfile.blood jar.blood interp.blood main.blood jvm_tests.blood
BLOOD_RT_SCRUB=1 blood test --release
blood build -o blood-jvm
./blood-jvm scan path/to/mod.jar
./blood-jvm run path/to/mod.jar pkg/Class method "(I)I" 42
./blood-jvm bench path/to/jvm-bench.jar
```
