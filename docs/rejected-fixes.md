# Rejected Fixes & Dead Ends (MC Hyper)

Do not re-propose or re-implement the items below. Keep a failing control for every rejected shortcut.

**Deriving behavior from names.** A field called `MINEABLE_WITH_AXE` resolves to `minecraft:mineable/axe`. NeoForge's `NUGGETS_IRON` uses `c:nuggets/iron`. Lowercasing, splitting on underscores, or borrowing a namespace invents identities. Read the initialized value or execute the original bytecode. A path prefix such as `client/` cannot establish distribution either; inspect the loader metadata.

1. **Embedded JVM / JNI runtime bridge, or adding features to the stopped Rust server (`crates/`) / Horizon Rust client fork:** Active MC Hyper development is 100% **pure Blood (`v0.0.19`)** (`blood-anvil/`, `blood-server/`, `blood-jvm/`, `blood-mod-aot/`, and `mc-client-hyper/blood-client-runtime/`; `blood-client/` is a frozen legacy prototype) with zero JVM at runtime. Do not build an in-process HotSpot host, extend `-javaagent:mc-hyper.jar` (`agent/`), or add new features to the stopped Rust crates (reference-only).
2. **Manual per-mod rewrites in Blood (Marrow's approach) or redistributing copyrighted assets:** MC Hyper lowers unmodified Java mod `.jar` bytecode per mod hash into cached native Blood code on load (`blood-mod-aot/` + `blood-jvm/`). Never hand-port individual mods or commit Mojang/mod JARs or textures.
3. **Mod-specific, game-version-specific, or class-name-hardcoded rules:** Every finder, fix family, and AOT optimization must match bytecode/IR/JDK contracts structurally (`tools/lib/map.test.ts` fails on any mod or game name).
4. **Stale caches in front of slow mod loops:** Structural optimizations change algorithms and data shapes (indexed lists, incremental updates, early-exit queries, SoA/SIMD layouts), never a stale result cache.
5. **Count-only coverage gates or synthetic toy benchmarks ("N/N packets covered", toy mob/island benchmarks, or headless wire probes counted as playable support):** Every benchmark, render, and scoreboard entry must name the exact real Vanilla 1.21.1 / Modded ATM10 `.mca` world, real Mojang `client.jar` / server JAR, or real Fabric/NeoForge mod JAR used, and explicitly separate real stock-client / game parity from partial protocol-bot or stub slices.
6. **Debugging inside slow live server/client loops:** Keep inner-loop debugging in fast `blood check --all-errors`, `BLOOD_RT_SCRUB=1 blood test --release`, and targeted real-JAR/real-`.mca` CLI harnesses (`blood-jvm`, `bench-anvil`); use full live desktop-client sessions as acceptance gates.
7. **Per-test cold JVM boots for parity:** Capture stock HotSpot reference outputs once on real JARs/worlds and diff pure Blood against them quickly; run live Stock-vs-Blood twin sessions at stage barriers.
8. **Calcite (AGPL-3.0) code, tables, or data vendoring:** Zero Calcite source or artifacts in this repo.
9. **Symlinked `mods/` or `libraries/` trees:** Hard-link (`linkTree`) when cloning server directories for stock baseline capture so NeoForge mixin configs load cleanly.
10. **JVM GC tuning / Java 25 AOT / Netty incubator `io_uring` on Forge:** Already measured and ruled out ([docs/HISTORY.md](HISTORY.md), [PERF.md](../PERF.md)).
11. **Arithmetic-mean tick assertions under parallel CI:** Gate stress tests on median / `p50` / `p95` to avoid single OS-preemption spike flakes.
12. **Polling background tasks with `sleep` loops:** Launch async and wait for reactive wakeup.
13. **Blanket executable fallback for a reflection archive (2026-12-19):** Strictly loading every missing class from a mapped game JAR during reflection blew up allocation (17 GB failure). Keep reflection separate, check class flags and superclass before installing enums, and test additional dependencies explicitly.
