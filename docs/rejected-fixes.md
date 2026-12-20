# Rejected Fixes & Dead Ends (MC Hyper)

Do not re-propose or re-implement the items below. Use the [compatibility workflow](compatibility-workflow.md) when evaluating alternatives. Keep a failing control for each rejected shortcut.

**Deriving behavior from names.** A field called `MINEABLE_WITH_AXE` resolves to `minecraft:mineable/axe`. NeoForge's `NUGGETS_IRON` uses `c:nuggets/iron`. Lowercasing, splitting on underscores or borrowing a namespace invents identities. Read the initialized value or execute the provider. A path prefix such as `client/` cannot establish distribution either. Inspect the loader metadata.

1. **Embedded JVM / JNI runtime bridge for the Rust server (2026-12-15):** Jon locked the server architecture to 100% pure Rust, zero JVM at runtime. Do not build an in-process HotSpot host or keep extending `-javaagent:mc-hyper.jar` as the main architecture (existing `agent/` stays archived as reference/parity baseline only).
2. **Mod-specific, game-version-specific, or class-name-hardcoded rules:** Every finder, fix family, and AOT optimization must match bytecode/IR/JDK contracts structurally (`tools/lib/map.test.ts` fails on any mod or game name).
3. **Stale caches in front of slow mod loops:** Server Map fixes change algorithms and data shapes (indexed lists, incremental updates, early-exit queries, Cranelift IR passes), never a stale result cache.
4. **Count-only coverage gates ("N/N packets covered" with stub/zero placeholders):** Every packet, RPC, opcode, and mod-hook test must assert non-zero wire/bytecode input -> real state mutation -> real outbound packet/value -> save round-trip.
5. **Debugging inside slow live server/client loops (30-min turnaround):** All debugging stays in Rung 0 (`<2s` unit/fuzzer) and Rung 1 (`<10s` headless wire client + golden trace replay). Live servers and clients are final stamps only.
6. **Synthetic-fixture-only trust:** Always audit real production worlds (`.mca` regions, playerdata) and real modpack `.jar`s from Week 1.
7. **Per-test cold JVM boots for parity:** Capture stock vanilla/modpack golden traces once (`--save-stock-baseline`) and replay pure Rust in `<10s` for dev iteration; run live Stock-vs-Rust only at stage barriers.
8. **Calcite (AGPL-3.0) code, tables, or data vendoring:** Zero Calcite source or artifacts in this repo.
9. **Symlinked `mods/` or `libraries/` trees:** Hard-link (`linkTree`) when cloning server dirs for stock baseline capture.
10. **JVM GC tuning / Java 25 AOT / Netty incubator io_uring on Forge:** Already measured and ruled out (`docs/HISTORY.md`, `PERF.md`).
11. **Arithmetic-mean tick assertions under parallel CI:** Gate stress tests on `p50`/`p95` to avoid single OS-preemption spike flakes.
12. **Polling background tasks with `sleep` / `watch-run` loops:** Launch async and wait for reactive wakeup.

13. **Blanket executable fallback for a reflection archive (2026-12-19).** On the 26 enum callers selected from `constructors-hHWUQJ`, strictly loading all missing classes from the mapped game jar terminated the Windows probe when an allocation of 17,179,869,184 bytes failed. The allocating frame was not identified. The enum-only comparison `constructors-9esdeu` completed on the same inputs. Keep reflection separate, check class flags and superclass before installing enums, and test additional trusted dependencies explicitly.
