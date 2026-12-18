# MC Hyper

Open a familiar pack, join a server and come back to the world you saved. MC Hyper aims to make that work across Minecraft Java Edition versions with a native Rust client and server. The two halves still need a shared gameplay proof.

The drop-in goal is one reversible runtime choice in the existing launcher and one launch command change on the server. Keep the pack, settings and world. [Installation and rollback checks](NORTH_STAR.md#drop-in-acceptance) define what a version must prove. Historical benchmarks are background for a later performance pass.

## One workspace, three repositories

| Folder | Responsibility | First thing to inspect |
| --- | --- | --- |
| `mc-hyper` | Original Rust server, world simulation, packets and mod execution | [Player acceptance test](NORTH_STAR.md) |
| `mc-client-hyper` | Horizon fork, launcher integration, input and rendering | Fork README and client parity report |
| `modding-accelerator` | MMT version graph, loader rules and knowledge fingerprints | Shared Rust crate and its tests |

Keep the three checkouts beside each other. From the server folder with Git, Bun and Rust installed, run the same commands as the T3 buttons.

- `bun tools/product.ts` shows checkout drift and direct dependencies. The server's own `mchyper-mmt` handles Server Map rules. Its name alone says nothing about shared MMT ingestion.
- `bun tools/product.ts check` runs server tooling, library, survival and pack census tests, MMT ingestion, and scoped client tests. Compute runs the server suite when available and handles client builds on Windows without MSVC. These tests leave desktop behavior unverified.
- `bun tools/status.ts` lists server receipts and available recipes.
- `bun tools/product.ts proof` reports client parity gaps. Expect a failing exit until the live checks have evidence.

## Reading the evidence

The original server has recorded 1.21.1 gameplay. Booting an unmodified loader through the newer runtime is a separate experiment. The survival test checks furnace output across tick timing differences. The pack census distinguishes calls supplied by the runtime from outstanding host dependencies. Client launch inspection and jar scanning are earlier steps than rendering and playing. See [the shared goal](NORTH_STAR.md) for the comparison that ties them together.

## Historical server measurements

Highlights measured in this repo (benchmark receipts land in `results/`; branch, worktree, and map state come from `bun tools/status.ts`):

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
