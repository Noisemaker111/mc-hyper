# MC Hyper — Scalable Pure-Rust Substrate Architecture (Post-Swarm Plan)

> **Status:** Active architectural baseline (synthesized after 5-critic adversarial `/swarm` review + direct disk verification).
> **Implementation constraints and [rejected fixes](rejected-fixes.md)**
> - **100% pure Rust, zero HotSpot, zero JNI at runtime** (no embedded JVM, no `-javaagent` main path).
> - **One drop-in binary for any version/loader server folder** (`1.7.10–26.x`, Forge / NeoForge / Fabric) — NOT a ViaVersion cross-version join proxy.
> - **Zero mod-specific, game-version-specific, or Minecraft-class-name hardcoding** in optimizers or runtime hooks.
> - **One authority, zero split-brain:** Never maintain two live Minecraft servers or two JVMs in parallel.

---

## 1. Why the Old Path Died (Measured Whole-Space Facts)

- Our old custom substrate (`crates/mchyper-jvmrt/src/mod_shims.rs`: 17,523 LOC, 1,719 manual shims + `classloader.rs` + `vanilla_session.rs`) was **86.6% redundant** (`1,488 / 1,719` shims re-typed pure-Java classes already inside Minecraft/NeoForge/JDK archives) while delivering `0 / 1,019` Mixins, `0 / 3,045` AccessTransformers, and `0 / 225` KubeJS scripts.
- Whole-space `ACC_NATIVE` census across the real target space:
  - Minecraft 1.21.1 server: **`0`** native methods
  - All 468 ATM10 gameplay mods: **`0`** gameplay native methods (`5` in `spark` profiler only)
  - NeoForge 131 server libraries: **`0`** irreducible server natives (LWJGL is client-only; Netty epoll / LZ4 have pure-Java fallbacks)
  - OpenJDK `java.base`: **`~750`** invariant OS/JVM intrinsics across every version, loader, and modpack.

---

## 2. What Survived the 5-Critic `/swarm` Review

The adversarial wave caught four fatal traps in our initial Path A draft that are now fixed before writing workspace code:

1. **No split-brain with `mchyper-world` / `vanilla_session.rs` (Critic 1):**
   Running unmodified `MinecraftServer` bytecode inside Ristretto while also keeping `vanilla_session.rs`'s `TcpListener` and `mchyper-world`'s live chunk map creates two conflicting state machines — and hooking `Level.setBlock`/`PalettedContainer` by class name would recreate `mod_shims.rs` per MC version and break Mixins.
   - **Rule:** Bytecode execution is the **sole state authority**. Once Gate 1 passes, retire/archive duplicate `mchyper-jvmrt` / `mod_shims.rs` / `vanilla_session.rs` / duplicate AOT paths so the repo has **one runtime and one compiler** (Critic 4).
2. **Honest physics on the 10× speed target (Critic 2):**
   Pure Cranelift JIT tuning on unmodified Java bytecode tops out near **~0.5–1.5× HotSpot C2** (C2 has escape analysis, scalar replacement, speculative devirtualization, BCE, and G1/ZGC). We will NOT claim JIT-tuning alone hits 10×.
   - **Where real 10× speed over HotSpot actually comes from (all single-authority, zero version hardcoding):**
     1. **Reach ~1× HotSpot C2 parity on the pure-Rust Ristretto engine first** — driven by live `execution-profile` / CPU measurements (never guessing from static site counts).
     2. **Content-addressed Weave-Once + Compile-Once Pack Cache** — keyed by SHA-256 of jars, configs, KubeJS, datapacks, loader/game version, and VM/compiler version. Eliminates Mixin re-weaving and JIT warmup on restart (**always reported separately as cold vs warm boot, never disguised as tick speed**, with mutated-config invalidation tests).
     3. **Broad Structural Server Map Optimizer on post-Mixin woven bytecode (pre-AOT)** — matches bytecode/IR data-flow patterns (never mod or version names) to fix $O(N^2)$ mod tick scans, unindexed worklists, repeated capability/slot/block lookups, multiblock re-validation storms, AI backoff, lighting/chunk batching, and hot-loop allocations across every mod in the pack.
     4. **Thin Standard-JDK & Structural Native Hot-Path Acceleration** — zero Minecraft class coupling:
        - Standard JDK `java.util.zip.Deflater`/`Inflater` backed by our proven `libdeflate` AVX2 kernel (speeds up chunk compression + `.mca` save/load on every MC version 1.7.10–26.x).
        - Standard JDK `java.nio.channels` backed by pure-Rust `io_uring`/epoll + zero-copy buffers (works on every version/loader).
        - Structural bytecode-shape lowering for hot numeric/bit-packed/noise/BFS kernels into Cranelift SIMD / parallel workers.
3. **Profile before tuning (Critic 5):**
   Static 563-jar census (`1,618,789` methods) showed `invokedynamic` is `11.8%` of methods (`190,456` methods / `366,184` sites) and `monitorenter` is `0.5%` (`8,663` methods). Always weight rejections by **runtime execution entries and wall time** via Ristretto's built-in `execution-profile` feature before editing the compiler.
4. **Real gameplay & steady-state MSPT gates — zero weak proxies (Critic 3):**
   `--initSettings`, `ModLauncher` time, and passive `joinedPlay + holdS` (`tools/real-client-test.ts`) do NOT prove gameplay or speed. Every milestone below requires live ticks, real client interaction, cold+warm separation, and parity checks.

---

## 3. Phased Falsifiable Go/No-Go Ladder

No workspace sprawl or crate deletion happens until the pinned fork clears Gate 1.

### Gate 0 — Live Forensics & Exact Bottleneck Map (Before Any Compiler Rewrite)
- Print full nested `Throwable.printStackTrace()` for NeoForge 21.1.268's `Main.main:115` `InvocationTargetException`.
- Run Ristretto's built-in `execution-profile` feature on Vanilla 1.21.1 and NeoForge 21.1.268 to rank:
  - exact interpreted vs compiled vs intrinsic method entries,
  - runtime-weighted JIT rejections by exact reason/opcode,
  - JIT compile time vs interpreter time vs classloading/GC overhead.

### Gate 1 — NeoForge 21.1.268 Correctness + Speed Floor (Go/No-Go Before Workspace Integration)
- Unmodified NeoForge 21.1.268 boots cleanly to `Done!`.
- Real unmodified NeoForge desktop client joins into Play **and** executes block break/place, chest/inventory mutation, and 200 live server ticks, with `tools/parity-diff.ts` parity against stock HotSpot.
- Head-to-head quiet benchmark vs HotSpot Java 25 on the same machine:
  - Close the current `11–20×` gap down to **<= 1.5–2× HotSpot** on cold boot and steady-state MSPT before scaling up to 468 mods.
- **Once Gate 1 passes:** Vendor the pinned `ristretto_vm` fork cleanly into the workspace with SHA + boot receipt, and archive/delete the dead duplicate `mchyper-jvmrt` / `mod_shims.rs` / `vanilla_session.rs` stack so only ONE runtime and ONE compiler exist.

### Gate 2 — Full 468-Mod ATM10 + Multi-Version Drop-In Proof
- Unmodified ATM10 (all 468 mods, 1,019 Mixins, 3,045 ATs, 225 KubeJS scripts) boots to `Done!`.
- Real desktop client joins and performs modded block/container/tick actions; cold vs warm boot, lived-in MSPT p50/p95, chunk gen, and RSS measured against HotSpot.
- Drop the **exact same single binary** into a second version/loader folder (e.g., 1.20.1 Forge or 1.21.1 Fabric) and prove zero-config drop-in boot + join.

### Gate 3 — The 10× Thesis Proof
- Wire Server Map structural bytecode optimizer into the post-Mixin pre-AOT pipeline + standard-JDK `libdeflate`/NIO acceleration + content-addressed weave/compile cache (with mutated-config invalidation test).
- Beat HotSpot Java 25 on **steady-state lived-in ATM10 MSPT, RAM RSS, and cold+warm boot** with `parity-diff` green and negative-control failure verified.
