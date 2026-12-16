# MC Hyper

MC Hyper is a **100% pure-Rust, zero-JVM Minecraft server rewritten for mods**: no Java runtime, no bytecode agent, no `-javaagent` bolt-on. A Rust MMT compatibility layer abstracts Minecraft version (1.7.10–26.x) and mod loader while a Server Map layer auto-optimizes `.jar` bytecode and `.java` source mods found by structure (what code calls and shapes), not by mod or game names. It drops non-destructively into an existing modpack folder, and **MC Hyper trumps installed performance mods**: all 12/12 native optimizers stay on while overlapping external performance mixins are structurally suppressed before conflict resolution, with mod identities, dependencies, and gameplay patches preserved.

It is not ready for real servers yet. This page says what works, what we measured, and what comes next. Live status and the staged plan are in `STATE.md`; invariants are in `NORTH_STAR.md`; the rewrite architecture is in `docs/PLAN_PHASE0.md`.

## Measured today

Highlights verified in `STATE.md`:

| capability | measured |
| --- | --- |
| Full ATM10 8.7 AOT (468 jars, zero JVM) | `934,800` native ELF `.o` methods (`602.5 MB`), **`45.4 s` cold** (`3.5×` faster than Stock Java boot!) / **`1.58 s` warm (`468/468` hits)** |
| Direct W^X `.o` Execution (ELF & COFF) | Zero-Cranelift warm execution: 500-tick item+FE pipe (`moved=1,000`, `parity=EXACT`), real ATM10 jar (`70` symbols) loaded in **`< 10 ms`** |
| Universal F1–F12 Auto-Map (any pack) | RLCraft (`180` jars → `242,949` rows in **`4.87 s`**; `25 ms` warm cache), ATM10 (`468` jars → `486,472` rows in **`8.24 s`**) |
| ATM10 Content Registry Cache (469 jars) | `52,467` blocks, `73,025` items, `80,328` recipes, `11,607` tags, `26` custom dimensions — cold `1.38 s`, **warm `113 ms`** |
| ATM10 KubeJS Server Scripts (`204` scripts) | `440` ops (`209` removed, `223` custom added) applied in **`119 ms`** (zero JS engine) |
| ATM10 Access Transformers & Wideners (`468` jars) | `3,045` merged widening rules across `1,073` classes in **`290 ms`** |
| Real ATM10 Surgical CoW `.mca` Save Flush (`r.0.0.mca`, `1,024` chunks) | **`37 ms`**, `1,021` untouched chunks + all modded NBT tags preserved (`unexpected_diffs = 0`) |
| Real ATM10 BlockEntity Audit (`512` chunks) | `105` block entities (`20` types) hydrated in **`62 ms`** |
| 1,024 New Overworld Chunks (Terrain + Full Sky/Block Light) | **`0.19–0.22 s`** (`190–213 µs/chunk`, 5 cores) — **`176×` vs Vanilla**, **`401×` vs ATM10**, **`28×` vs Calcite** |
| 4-Base Disjoint-Island Head-to-Head (`800` pipes, `256` drawers, `4` AE2 nets, `160` mobs, `400` items) | **MC Hyper `0.153 ms` p50 (`0.345 ms` p95)** vs **Stock ATM10 `34.74 ms` p50 (`44.71 ms` p95, `104.35 ms` max)** — **`227×` faster at p50** (`results/20261216-atm10-4base-stock-meltdown.jsonl`) |
| 16 Hooked-Up Bases (`3,200` pipes, `32,768` slots, `256` machines, `640` entities) | **`0.78 ms` p50** (`1.56%` of a 20-TPS budget, `0` dupes, `parity = EXACT`, **`44.5×` faster than 4-base Stock ATM10**) |
| 2,000 Live Entities (SoA `F9` Spatial Grid + `F10` Trapped-Mob Backoff) | **`0.354–0.629 ms` p50** (`15.2×` over naive O(N²), `95.5%` trapped-mob skips, exact parity) |
| Live Multi-Era Wire Protocol (Same TCP Port) | **5 eras (`1.7.10`, `1.12.2` FML, `1.20.1` FML3, `1.21.1` NeoForge, `26.x`)** + live Source RCON & `/dim` portal streaming |
| Real mod methods lifted to the IR | `>2.5M` across 6 eras (`1.12.2–26.2`) at `99.98%–100%` |
| Real worlds decoded | `22` multi-era worlds (`1.15–26.3`), `0` failures |
| Trumps precedence across real modpacks | `16` multi-era packs: `12/12` optimizers active, `874` ATM10 & `120` RLCraft perf Mixins suppressed |

## Drop Into Any Existing Modpack

Point `mchyper-server` directly at any existing modpack folder with zero JVM and non-destructive defaults:

```bash
# 1. Read-only compatibility audit (scan mods, Trumps Mixin suppression, content & scripts)
mchyper-server --doctor <pack-dir>

# 2. Boot a live 1.21.1 multiplayer session over the pack (read-only world by default)
mchyper-server --serve --pack <pack-dir> --vanilla --multiplayer --bind 127.0.0.1:25565

# 3. Enable opt-in surgical CoW .mca + playerdata save persistence
mchyper-server --serve --pack <pack-dir> --vanilla --multiplayer --save-world --bind 127.0.0.1:25565

# 4. Probe the live TCP session (NeoForge channel sync, movement/swing, /chest open+close, /tps)
bun tools/client-probe.ts --host 127.0.0.1 --port 25565 --mode play --loader neoforge --test-move --test-chest
```

## Reference baseline: stock chunk generation

We ran the terrain benchmark (1,024 new chunks, seed 12345) on a quiet 8-vCPU cloud machine (AMD EPYC 7B12), all servers interleaved for 3 rounds in one job (`tools/chunks.ts`):

| server | 1,024 new chunks | CPU time | peak memory | start-up |
| --- | --- | --- | --- | --- |
| vanilla 26.4 | 18.6–19.4 s | 103–106 s | 1.2–1.3 GB | 13 s |
| Calcite 26.4 beta 4 | 5.9–6.1 s | 25–27 s | 0.30 GB | 1.1 s |
| vanilla 1.21.1 | 37.5–38.7 s | 167–170 s | 1.5–1.6 GB | 16–18 s |
| All the Mods 10 (8.7, 1.21.1) | 86–88 s | 290–293 s | 8.0–8.5 GB | 151–166 s |
| RLCraft (2.9.3, Forge 1.12.2)\* | 28–30 s | 54–56 s | 4.0–4.1 GB | 64–71 s |

\*RLCraft ran on the busier dev-box (its vanilla 1.21.1 control there took 44.6 s, about 17% slower than above), and 1.12 has no `forceload`, so it is timed with Forge's own `/forge gen` over the same 32 × 32 area, which generated 737–786 new chunks per round on the main thread. Compare its CPU time, not its wall time, with the rows above.

## How it works

- The pure-Rust server (`crates/mchyper-server`) owns the wire protocol, world, and tick loop with no JVM anywhere. Multi-version codecs, compression framing, and headless joins live in `crates/mchyper-proto`.
- Worlds are flat structure-of-arrays chunks with Anvil `.mca` persistence in `crates/mchyper-world`.
- Mods enter two ways: `.jar` bytecode and `.java` source are both lifted into one typed IR (`crates/mchyper-ir`), then the Server Map finds hot paths structurally and either interprets them through the pure-Rust runtime (`crates/mchyper-jvmrt`) or compiles them with Cranelift to native code (`crates/mchyper-aot`). Unrecognised shapes are left alone — the optimizer fails closed.
- The MMT layer (`crates/mchyper-mmt`) abstracts version and loader across eras, resolves 12/12 optimizer families, and applies MC Hyper Trumps precedence so overlapping performance mixins never displace the native optimizers.

## Capability Map

Every command below is a real, checked entry point. Server commands run the `mchyper-server` binary (`crates/mchyper-server/src/main.rs`); tool commands run with Bun from the repository root.

| Task | Exact Command | Owner Path |
| --- | --- | --- |
| Inspect a pack read-only (compat doctor) | `mchyper-server --doctor <pack-dir>` | `crates/mchyper-server/src/main.rs` |
| Serve a pack folder in place, vanilla wire | `mchyper-server --serve --pack <pack-dir> --vanilla` | `crates/mchyper-server/src/main.rs` |
| Serve a vanilla 1.21.1 session | `mchyper-server --serve --vanilla --bind <addr>` | `crates/mchyper-server/src/main.rs` |
| Bench 4-base item automation | `mchyper-server --bench-4base` | `crates/mchyper-server/src/main.rs` |
| Bench base scaling | `mchyper-server --bench-scale` | `crates/mchyper-server/src/main.rs` |
| Multi-pack compatibility matrix | `bun tools/pack-matrix.ts` | `tools/pack-matrix.ts` |
| Pure-Rust vs stock benchmark receipts | `bun tools/bench-rust.ts` | `tools/bench-rust.ts` |
| Headless 1.21.1 TCP wire probe (status/play/move/chest) | `bun tools/client-probe.ts --port <p> [--mode play] [--loader neoforge] [--test-move] [--test-chest]` | `tools/client-probe.ts` |
| End-to-end read-only multi-pack drop-in smoke | `bun tools/dropin-smoke.ts --pack <pack-dir> --loader neoforge` | `tools/dropin-smoke.ts` |
| Full workspace verification sweep | `bun tools/native-check.ts` | `tools/native-check.ts` |
| Fast Cargo error sifting | `bun tools/cargo-sift.ts check` | `tools/cargo-sift.ts` |
| Workspace DAG / disjoint-scope proof | `bun tools/crate-shovel.ts` | `tools/crate-shovel.ts` |
| Scoop one mod artifact into IR facts | `bun tools/mod-scoop.ts <artifact>` | `tools/mod-scoop.ts` |
| Tiered AOT regression sieve | `bun tools/aot-bucket.ts --tier 0` | `tools/aot-bucket.ts` |
| Audit a real `.mca` save round-trip | `cargo run -p mchyper-world --example real_save_audit -- <path>` | `crates/mchyper-world/examples/real_save_audit.rs` |
| Pack doctor example (standalone) | `cargo run -p mchyper-mmt --example pack_doctor -- <pack-dir>` | `crates/mchyper-mmt/examples/pack_doctor.rs` |

## Status and plan

`STATE.md` is the live board: Phase 30 is complete (**`123/123` parallel worktrees, `0` conflicts, `0` stubs** — `0.19 s` parallel 1,024-chunk terrain + full lighting [`401×` vs ATM10], `0.78 ms` p50 across 16 hooked-up bases, live 5-era server spanning `1.7.10`–`26.x` on the same TCP port, live Source RCON admin CLI, `45.4 s` cold / `1.58 s` warm full 468-jar ATM10 AOT, direct W^X `.o` zero-Cranelift execution + IR helper inliner, `4.9–8.8 s` universal F1–F12 auto-map with `303 ms` warm 7-stage `PackRuntimePlan`, live 20-TPS ticker + `/tps` + `/profiler`, live multi-dim `.mca` `/dim` portal streaming & atomic CoW saves, and live read-only `dropin-smoke` passing across real modpacks). Older measured numbers and methods are in `PERF.md`, and benchmark receipts land in `results/`.
