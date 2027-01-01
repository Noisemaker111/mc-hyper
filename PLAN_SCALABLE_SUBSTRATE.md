# MC Hyper — Scalable Substrate Architecture (Pure Blood `v0.0.19`)

> **Status:** Active architectural baseline. The earlier Rust/Ristretto draft previously in this file is **superseded**; active server, world, JVM loader, AOT, and client work runs on **pure Blood (`v0.0.19`)**.

## Architectural invariants

- **100% pure Blood (`v0.0.19`), zero HotSpot, zero JNI at runtime** (no embedded JVM, no `-javaagent` main path, and no new feature work in the stopped Rust `crates/` server or Horizon Rust client fork).
- **Drop-in execution of unmodified Java mod `.jar` files** across Minecraft versions and loaders (`1.7.10`–`26.x`, Fabric / NeoForge / Forge / Quilt / Paper) — zero manual mod rewrites and zero copyrighted redistribution (contrasting directly with Marrow's manual Blood-port approach).
- **Zero mod-specific, game-version-specific, or Minecraft-class-name hardcoding** in optimizers or runtime hooks ([rejected fixes](rejected-fixes.md)).
- **One authority, zero split-brain:** Never maintain two live Minecraft state machines in parallel.

## Whole-space facts from the real target space

Earlier whole-pack censuses over real unmodified archives established three permanent design constraints that carry straight into pure Blood:

1. **Hand-written game shims do not scale.** The stopped Rust substrate (`crates/mchyper-jvmrt/src/mod_shims.rs`: 2,130 method shims, 5,433 static field shims) reimplemented pure Java classes already shipping inside the pack and JDK while leaving Mixins, AccessTransformers, and modpack scripts unhandled.
2. **Real Minecraft servers and mods have virtually zero irreducible native methods:**
   - Minecraft 1.21.1 server: `0` native methods.
   - All 468 ATM10 gameplay mods: `0` gameplay native methods (`5` in the `spark` profiler only).
   - NeoForge 131 server libraries: `0` irreducible server natives (LWJGL is client-only; Netty epoll / LZ4 have pure-Java fallbacks).
   - OpenJDK `java.base`: `~750` invariant OS/JVM intrinsics across every version, loader, and modpack.
3. **Honest physics on speed:** Interpreting or naively compiling unmodified Java bytecode alone does not yield `10×` over HotSpot C2. Real speedups come from:
   - Native pure-Blood world, NBT, meshing, and networking cores (`blood-anvil/`, `blood-server/`, `mc-client-hyper/blood-client-runtime/`) with zero GC pauses, `@derive(std.SoA)`, SIMD (`u8x32`, `f64x4`), `PoolTasks`, and `@budget(max_heap_allocs: 0)` hot paths.
   - **Per-mod-hash AOT compilation (`blood-mod-aot/`)** lowering unmodified `.jar` bytecode into cached native Blood code keyed by content hash (eliminating cold JIT warmup and repeated Mixin/loader work on restart, with cold vs warm boot always reported separately).
   - **Structural bytecode/IR optimizations** matching data-flow patterns (never mod or version names) for quadratic loops, unindexed worklists, and hot-loop allocations.

## Active pure-Blood components

1. **`blood-anvil/`** — Pure-Blood Anvil `.mca` + full binary NBT (`NbtRoot`, flat `NbtArena`, zero-copy SIMD `NbtTape`) + 1.21.1 chunk codec, verified bit-for-bit on real Vanilla 1.21.1 and Modded ATM10 `r.0.0.mca` regions.
2. **`blood-server/`** — Unified `mchyper-blood` 1.21.1 TCP multiplayer server (`mc-world`, `mc-tick`, `mc-proto`, `app`) with DPOR-verified region locks, real `.mca` loading, and atomic saves.
3. **`blood-jvm/`** — Pure-Blood JVMS §4 `.jar`/`.class` loader, recursive Jar-in-Jar (`META-INF/jars/*.jar`), automatic `<clinit>` chains, `invokedynamic` (`LambdaMetafactory`, `StringConcatFactory`), and bytecode interpreter running real unmodified Mojang and mod JARs with zero JVM.
4. **`blood-mod-aot/` (in-flight)** — Per-mod-hash AOT compiler built on `blood-jvm/` that lowers unmodified Java mod `.jar` bytecode into cached native Blood code on load.
5. **`mc-client-hyper/blood-client-runtime/`** — Companion client that runs the unmodified `client.jar` and mod bytecode in Blood behind thin LWJGL/JDK native boundaries; still bootstrapping. The hand-written `blood-client/` voxel prototype is frozen legacy.

## Phased falsifiable gates (real 1:1 inputs only)

No synthetic toy mob/island benchmarks or headless handshake probes count as playable parity.

- **Gate 1 — Real Vanilla 1.21.1 round-trip:** Unmodified Vanilla 1.21.1 desktop client joins `mchyper-blood --world <real-1.21.1-world>`, breaks/places blocks, restarts, reconnects, and reopens the saved world in stock Vanilla 1.21.1 with zero corruption; `blood-client-runtime/` joins a real unmodified Vanilla 1.21.1 server.
- **Gate 2 — Real unmodified mod AOT execution (`blood-jvm/` + `blood-mod-aot/`):** Compile and execute real unmodified 1.21.1 Fabric and NeoForge mod JARs by content hash into cached native Blood code, verified bit-for-bit against HotSpot JDK 21/25 and proven live through stock-client block placement and save recovery.
- **Gate 3 — Real modpack scale (ATM10) & multi-version drop-in:** Boot unmodified ATM10 and a second version/loader pack from disposable real server folders, prove stock-client gameplay, and measure cold boot, warm cached boot, steady-state MSPT (p50/p95), and peak RSS head-to-head against stock HotSpot on the same hardware.
