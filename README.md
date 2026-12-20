# MC Hyper

Keep the launcher, mods and world you already use. The goal is to change the runtime, join a friend, build something together and find it intact after either of you switches back to stock Minecraft.

This repository builds the Rust server and develops the Java execution code shared with our Horizon client fork. We want existing Java Edition mods to run from their original jars without a JVM in the game process. Stock Java gives us a reference for what those mods should do.

**Experimental — far from done on multi-version packs.** The long-term goal is **any existing mod, any modpack, and any Minecraft version (`1.7.10`–`26.x`) across `Forge`, `NeoForge`, `Fabric`, `Quilt`, and `Paper`**, running drop-in with zero JVM on both this Rust server and our Horizon client fork, backed by MMT. **Today, only Minecraft 1.21.1 has real end-to-end work:** the original Disenchanting Table 5.0.2 block (1 small Fabric mod) has been placed from Horizon on the Rust server, recovered after a restart and reopened in stock Fabric 1.21.1 with the player inventory and position intact. ATM10 startup is still partial (`267/456` jars clean, automatic launcher discovery selects `0` jars), and every other version/loader combo (`1.7.10`, `1.12.2`, `1.20.1`, `Forge`, `Quilt`, `Paper`, `26.x`) remains unverified end-to-end. Use disposable copies of packs and saves.

## One workspace, three repositories

| Checkout | Responsibility | Starting point |
| --- | --- | --- |
| `mc-hyper` on `hyper-v1` | Execute mod code, simulate the world, synchronize clients and persist changes | [Server](crates/mchyper-server), [Java runtime](crates/mchyper-jvmrt), [compiler](crates/mchyper-aot) |
| `mc-client-hyper` on `main` | Run client mod code inside Horizon, bake assets, translate network IDs and draw the result | The fork guide at `mc-client-hyper/docs/MC_CLIENT_HYPER.md` |
| `modding-accelerator` on `main` | Supply version and loader knowledge, generate Java references and check both Rust implementations | [Minecraft Modding Tools](https://github.com/Noisemaker111/minecraft-modding-tools) and its [shared test guide](https://github.com/Noisemaker111/minecraft-modding-tools/blob/main/bench/oracle/README.md) |

## How it works

The server reads Java class files, resolves classes and methods, and runs supported code through Cranelift or the Rust bytecode interpreter. The two paths share a heap. If a mod registers a block and then throws, the registration must happen exactly once. Replaying the method after that write could duplicate a registration or an item.

The server owns the outcomes players share. It validates placement, runs ticks, sends block and inventory updates, and saves world data. The client and server can assign different numbers to the same block. They must agree on its identity and state when it arrives in a live update and when a saved chunk loads.

We fix shared behavior across callers. A missing Java enum operation can break unrelated mods before they register anything. The [constructor investigation guide](docs/constructor-plan.md) explains how to identify the affected jars, replay the same calls and check for lost registrations or hidden initialization errors.

## Player acceptance

Use the same launcher profile and server folder a player already uses. For each supported game and loader combination, record the manual steps, prove play on an isolated copy and verify that the original installation stays intact.

1. Open the existing client instance through its normal launcher and start the server from the existing world folder. Preserve mods, resource packs, configs, accounts, player data and permissions. Detect unsupported inputs before writing. Record any repacking, conversion or mod removal as a gap.
2. Test Horizon joining stock and stock joining the Rust server independently. In the Rust pair, use a registered block. Check the hotbar, held item, placement, inventory and live update on a second client.
3. Restart from the same folder, reconnect and confirm the block, position and inventory. Reopen the changed copy in stock with the same provider. Exercise a missing provider on a separate copy and check the original files after an unsupported or interrupted launch.

The [scoreboard](scoreboard.md) tracks progress against these outcomes. The [compatibility workflow](docs/compatibility-workflow.md) covers shared fixes and measurements.

## Development workspace

The T3 project uses this repository as its root, with the Horizon fork and MMT as sibling checkouts. Use Git, Bun and Rust. Shared Java comparisons also require a JDK and the products' build dependencies.

- `bun tools/native-check.ts --ts` runs the server component and tool tests. Use [edit feedback](docs/edit-check.md) for a scoped run.
- `bun tools/mmt-oracle.ts check` compares one Java reference on both server execution paths and Horizon. See [API comparisons](docs/api-parity.md) for a smaller reproduction.

## Experimental server probes on disposable pack copies

Use a disposable pack and world copy for these experiments. The save example writes data. Verify reopening in stock before trusting any save path.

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

## Capability Map

These are component probes. Each covers only the inputs exercised. Server commands run the `mchyper-server` binary (`crates/mchyper-server/src/main.rs`); tool commands run with Bun from the repository root.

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
| Server pack integrity and wire probe | `bun tools/dropin-smoke.ts --pack <pack-dir> --loader neoforge` | `tools/dropin-smoke.ts` |
| Full workspace verification sweep | `bun tools/native-check.ts` | `tools/native-check.ts` |
| Fast Cargo error sifting | `bun tools/cargo-sift.ts check` | `tools/cargo-sift.ts` |
| Workspace DAG / disjoint-scope proof | `bun tools/crate-shovel.ts` | `tools/crate-shovel.ts` |
| Scoop one mod artifact into IR facts | `bun tools/mod-scoop.ts <artifact>` | `tools/mod-scoop.ts` |
| Tiered AOT regression sieve | `bun tools/aot-bucket.ts --tier 0` | `tools/aot-bucket.ts` |
| Audit a real `.mca` save round-trip | `cargo run -p mchyper-world --example real_save_audit -- <path>` | `crates/mchyper-world/examples/real_save_audit.rs` |
| Pack doctor example (standalone) | `cargo run -p mchyper-mmt --example pack_doctor -- <pack-dir>` | `crates/mchyper-mmt/examples/pack_doctor.rs` |

## Historical server measurements

These measurements describe **earlier component micro-probes and synthetic workloads** — NOT playable multi-era modpacks. Compiling methods, reading a cache, decoding region files, or negotiating a wire handshake measures a tiny slice compared to starting and playing an installed pack. See the [scoreboard](scoreboard.md) for actual end-to-end status across versions and loaders, and use `bun tools/status.ts` to locate the original receipts. A player-facing speed comparison requires equivalent gameplay, machines and saves.

| capability | measured |
| --- | --- |
| ATM10 8.7 method compilation (468 jars, zero JVM) | `934,800` native ELF `.o` methods (`602.5 MB`), **`45.4 s` cold** / **`1.58 s` warm (`468/468` hits)** |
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
