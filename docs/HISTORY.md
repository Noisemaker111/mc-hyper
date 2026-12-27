# MC Hyper history

Completed stages, prior measurements, and ruled-out experiments. Full benchmark numbers and JSONL links live in [PERF.md](../PERF.md).

## Stage 5: Pivot to pure Blood (`v0.0.19`) and retirement of Rust/Horizon (2026-12)

- **Why the Rust rewrite (`crates/`) and Horizon Rust client fork stopped:** The Rust server accumulated `2,130` hand-written method shims and `5,433` static field shims (`crates/mchyper-jvmrt/src/mod_shims.rs`) covering only `176,201/284,710` (`61.9%`) of ATM10's external calls from original bytecode, proving only 1 small Fabric mod (`Disenchanting Table 5.0.2`) end-to-end while stopping short of listen on ATM10 (`267/456` isolated, `194/288` session constructors). Both `crates/` and the Horizon Rust client fork are now stopped and kept as protocol/parity reference only.
- **Active pure-Blood stack built on `hyper-v1`:**
  - `blood-spikes/` and `blood-mc-proto/` validated Blood `v0.0.19` SoA/SIMD `trackXZ`, `PoolTasks` meshing, `pkg/verify` DPOR chunk locking, and live 1.21.1 TCP + zlib compression (`1.50–1.69×` faster than `libdeflate` at level 1 on real `.mca` chunks).
  - `blood-anvil/` delivered zero-FFI `.mca` + full binary NBT (`NbtRoot`, flat `NbtArena`, zero-copy SIMD `NbtTape`) verified bit-for-bit on real Vanilla 1.21.1 and Modded ATM10 `r.0.0.mca` regions (`9.54 ms` ATM10 8T / `3.24 GB/s`).
  - `blood-server/` unified `mc-world`, `mc-tick`, `mc-proto`, and `app` into `mchyper-blood`, booting real Vanilla 1.21.1 `r.0.0.mca` worlds with atomic `.mca` saves and live multiplayer with `mc-client-hyper/blood-client/` (since frozen as a legacy prototype; active client work is `blood-client-runtime/`).
  - `blood-jvm/` delivered a pure-Blood JVMS §4 `.jar`/`.class` loader, recursive Jar-in-Jar, `<clinit>` chains, `invokedynamic` (`LambdaMetafactory`/`StringConcatFactory`), and bytecode interpreter executing unmodified MC 26.3 server classes bit-for-bit against HotSpot JDK 25.
  - `blood-mod-aot/` (in-flight) lowers unmodified Java mod `.jar` bytecode per mod hash into cached native Blood code on load (zero manual mod rewrites, contrasting with Marrow's manual Blood-port approach).

## Calcite verification and fork test (2026-12-13 to 2026-12-14)

- Calcite 26.4-beta-4 vs vanilla 26.4 (`1,024` new chunks, seed `12345`, 3 interleaved rounds on the build host Xeon): vanilla `18.4–19.7 s`, Calcite `5.6–6.2 s` (`3.4×` faster), `96–101` vs `26–27` CPU-s, `1.05–1.13 GB` vs `0.30–0.31 GB` peak. `tools/chunks.ts` reproduces this method for any vanilla, Calcite, or modpack server.
- Why Calcite cannot run mods: Calcite is an 18 MB Rust rewrite of vanilla 26.4, while ATM10's 217 server-mixin mods ship `2,368` patch classes over `673` vanilla classes (`110` in terrain, `48` mods on `Entity`), `238` access transformers, and `12` coremods (`bun tools/mixins.ts <mods-dir>`). Neither `tinuxongit/calcite` (AGPL) nor `ellipog/calcite` (MIT) loads Forge/NeoForge mods or implements 1.12.2 (RLCraft).
- Calcite terrain fork test (`~/Projects/calcite` on the build host, branch `t3/calcite-terrain`): Calcite's 26.4 registry readers rejected 1.21.1 worldgen data in `305` places across `12` registries. Ported to 1.21.1 on a quiet machine, Calcite's engine matched Java bit-for-bit only in `f64` mode (`2.6×` slower than stock Java fill); its `f32` path matched Java speed but differed on `15` blocks. The compiled Java density router (`tools/density`) ran `2.4–2.5×` faster bit-exact with no AGPL dependency, so terrain work stayed in Java.

## Stage 0: reliable tooling and CI (done 2026-12-14, `66f0f5c` merged in `7f8803f`)

Fifteen-plus early runs were lost to tooling bugs (local-only JDKs, hardcoded `systemd-run`, broken Bun shell templates, unpinned Bun, SIGKILLing JVM exit hooks, lingering locks after hangs, symlinked `mods/` breaking NeoForge mixins). Replaced by:
- Pinned checksummed inputs in `tools/manifest.toml` (`bun tools/pin.ts`).
- Shared machine detection and fail-fast preflight (`tools/lib/machine.ts`, exit `2` before any lock or download).
- One run lifecycle (`tools/lib/run.ts`): `.runs/logs/<tool>-<id>/run.log`, `status.json`, process-group stop (`stop` -> wait -> `SIGTERM` -> `SIGKILL`), server-slot lock (`tools/lib/lock.ts`), row written in `finally`.
- Committed recipes (`tools/jobs.ts`, `tools/job.ts`, `tools/job.sh`) and bare-container CI (`.github/workflows/tools.yml`) plus regression lint (`tools/lib/lint.test.ts`).

## Stage 1–3: baselines, NeoForge bots, and initial speed-up add-on (2026-12-10 to 2026-12-14)

- Pre-ATM10 baselines: stock vanilla 1.21.1 Super-Heavy (`80` bots, `5,200` entities) ran `1.9 TPS`, `~484 ms` main-thread CPU/tick (`318 ms` entity tracking). Stock Forge 1.20.1 + 31 mods ran `1.0 TPS`, `~950 ms` main CPU/tick, Netty kernel time `41%` of a core.
- Native Rust kernels (`native/mchyper`, bit-exact on Java 8/17/21/25): inflate `3.1×`, deflate `2.1×`, tracking sweep `6.9×` end to end, box query `4.2×`. Deleted 2026-12-27: `blood-dropin/` replaced them.
- Initial `mc-hyper.jar` patches: entity tracking cut vanilla Super-Heavy `318 -> 100 ms/tick` (`0` shadow mismatches, oracle `SAME`), chunk throughput `~2×` (up to `3.7×` on vanilla, `2.5×` on Forge + 31 mods), compression (`libdeflate >= 2 KiB`) active. Netty incubator `io_uring` garbled Forge 1.20.1 streams and was disqualified on parity; flush batching (`100–270×` over per-packet syscalls) is the safe networking lever.
- NeoForge bots (`28ca479`, `bc64597`): `20` and `80` protocol bots join ATM10 (`tools/bot/harvest.ts`, `tools/bot/neoforge.ts`) and stream chunks via `tools/bench.ts --target pack:atm10-8.7`.
- `agent-atm10` (`b572220`, merged `882f9b1`): verified fail-closed load and parity on ATM10 Load and Super-Heavy; entity tracking stayed off automatically where SecurityCraft and Ars Nouveau mixins hooked `updatePlayer` (addressed on unmerged branch `t3/track-with-mixins`).
- RLCraft (Forge 1.12.2, Java 8): `tools/chunks.ts` extended for 1.12 packs without `forceload`, baseline committed (`cfddbd4`).

## Stage 4: JVM dead ends and compiled density work (2026-12-14)

- Ruled-out JVM flags on ATM10 8.7 (all tested in `PERF.md`): Generational ZGC (`114 s`, `12.0 GB` vs G1 `8.2 GB`, slower start), Java 25 (inside noise), Java 25 AOT cache (skipped `2,837` signed/mixin/NeoForge classes; start-up profile puts class loading + Mixin at only `5%` vs GC + JIT `45%`), and `InitiatingHeapOccupancyPercent=45` vs `15` (quiet 3-round A/B: `87–91 s` vs `86–88 s`, no gain).
- Compiled density evaluator (`tools/density/`): ATM10 uses vanilla 1.21.1's overworld noise router unchanged. `CompiledFill` (`028af1f`) ran `1.15–1.21×` faster bit-exact in separate JVMs; `CompiledAquifer` (`0bcfb71`, merged `3c89899`) cut aquifer share `38% -> 14%` of compiled fill bit-exact (awaiting quiet-machine `density-fill` timing).

## Prior art reference

- Calcite (`github.com/tinuxongit/calcite`, AGPL-3.0): vanilla 26.4 Rust rewrite; chunk-bench method and compiled density-function inspiration.
- Lithium (CaffeineMC): exact-parity vanilla mixins; parity standard.
- C2ME: parallel chunk generation and density compiler.
- Paper / Pufferfish / Purpur / Folia: libdeflate compression, Moonrise chunk system, region threading.
- Krypton, ScalableLux/Starlight, FerriteCore, ModernFix (ATM10 ships ModernFix, FerriteCore, Clumps, spark).
