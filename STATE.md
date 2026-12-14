# MC Hyper state

Living state for the Lead and anyone picking the project up. Last updated 2026-12-13. The goal and its floor are in `NORTH_STAR.md`; every number is in `PERF.md`.

## Where we are (2026-12-13)

- **Calcite's claim holds on our box.** Calcite 26.4-beta-4 vs vanilla 26.4, Calcite's own chunk script (its repo's tools/bench-chunks.sh) (1,024 new chunks, seed 12345), 3 interleaved rounds on the dev-box Xeon: vanilla 18.4–19.7 s, Calcite 5.6–6.2 s (3.4× faster; site says 14.2 vs 4.4 s on an i5-8500), 96–101 vs 26–27 CPU-seconds, 1.05–1.13 GB vs 0.30–0.31 GB peak. `tools/chunks.ts` reproduces it (vanilla 18.8–21.5 s, Calcite 5.6–6.1 s), so the same test now runs on any server, modded ones included.
- **Calcite cannot run mods, by design.** It is 18 MB of Rust that re-implements the vanilla 26.4 server; mods are Java bytecode written against the Java server's own classes. Running ATM10 on it would mean re-implementing NeoForge and every class 468 mods touch. So the goal is pursued here: a drop-in Java agent plus native code inside the real modded server, borrowing Calcite's measured ideas, never its premise.
- **Calcite fork (Jon, 2026-12-14).** Two Calcites exist: tinuxongit/calcite (Rust, AGPL, the 26.4 server we benchmarked) and ellipog/calcite (Calx, MIT, plugin API, runs worldgen datapacks). Neither can load Forge/NeoForge mods (README "Why not just use Calcite?"), and RLCraft is 1.12.2, which neither implements. The fork that can help is Calcite's terrain engine running inside the Java server for 1.18+ packs: worker "Calcite terrain on 1.21.1" checks bit-exact parity and ns/chunk against the Java scorecard (brief /srv/t3/.handoffs/mc-hyper/2026-12-14-calcite-terrain), racing the compiled Java router. Until Jon picks a licence, Calcite code stays in the Calcite clone, not here. Result (quiet machine, PERF.md): Calcite's engine ported to 1.21.1 matches Java exactly only in an f64 mode that is 2.6x slower than Java's stock fill; its f32 path is Java's speed and differs in 15 blocks. The compiled Java router is 2.4-2.5x faster on the same math, exact, with no licence question. So the terrain work continues in Java (4.2c into the real fill); the Calcite fork stays as evidence, not a dependency. First result (e84d435 in the clone): Calcite's 26.4 registry readers reject 1.21.1's worldgen data in 305 places across 12 registries; for terrain that is renames (firstOctave, argument1/2, surface_rule), the old biome carver form, and density types Calcite's 26.4 reader does not have (interpolated, shifted_noise, cache_once/cache_2d/flat_cache, end_islands). So Calcite's engine cannot run ATM10's terrain until those are added with 1.21.1's exact semantics; phase 2 of the worker adds them and then compares every block.
- **RLCraft** (Forge 1.12.2, Java 8): baseline worker on t3/rlcraft-baseline adds 1.12 packs to chunks.ts (no forceload there; brief /srv/t3/.handoffs/mc-hyper/2026-12-14-rlcraft-baseline).
- **ATM10 baseline** (8.7: NeoForge 21.1.268, Minecraft 1.21.1, 468 server mods from its official ServerFiles-8.7.zip, at `~/.mmt/packs/atm10-8.7/server` on dev-box): 1,024 new chunks in 86–88 s on a quiet 8-vCPU sandbox (vanilla 1.21.1: 37.5–38.7 s; vanilla 26.4: 18.6–19.4 s; Calcite 26.4: 5.9–6.1 s), 290–293 CPU-s, 8.0–8.5 GB peak, 151–166 s start-up (vanilla 16–18 s). The dev-box gave 92–114 s under ARK load. Profile: GC + JIT 31%, vanilla noise/density 29%, decoration features 14%, surface rules 7%; no mod package above 1.5% of self time. So the cost is the vanilla generator plus the JVM, made heavier, which is good news: the fixes are version- and mod-agnostic.
- Server agent (branch `hyper-v1`, PR #1): loads fail-closed on Forge 1.12.2, Fabric 1.21, Forge 1.20.1 + 31 mods and vanilla 1.21.1; entity-tracking patch measured 318 → 100 ms/tick at Super-Heavy with 0 shadow mismatches and oracle SAME; compression (libdeflate ≥ 2 KiB) on. Not yet run on NeoForge or ATM10.
- Client side (branch `client-v1`, PR #2): GPU benches on the 3070; separate from the server plan below.

## In flight (2026-12-14 evening, Lead runs on the dev-box from /srv/t3/.t3/worktrees/mc-hyper/hyper-v1)

- New direction (Jon, 12/14): the server map (docs/server-map.md). Mods are scanned and fixed ahead of time by universal finders and fix families, proven per jar, and loaded as data. No analysis at server start. M1 scan merged (b82eda7): `bun tools/map/scan.ts <mods>` over ATM10's 468 jars gives 2,149 found rows (F1 714, F2 71, F3 1,049, F4 315). All 7 real-lag cases matched. Hand check: F1 is 3 of 20 real at random, so M2's measured ranking does the sorting. Not yet fixed: 8.3 GB RSS and 145 s on the loaded dev-box; F2 misses recursive walks. Stopped on Jon's word 12/14 evening, each worker's full write-up in its handoff folder's report.md: lived-in-base (branch t3/lived-in-base, WIP), track-with-mixins (branch t3/track-with-mixins: residual mode for trackers whose out-of-range path runs mod hooks, and pass 2 on non-final or non-private position fields). Neither is merged. The plan before the stop: lived-in-base (docs/real-lag.md A-G in bench.ts), track-with-mixins (G1: tracking on in ATM10 with mod hooks kept).
- Blocked on a quiet machine: the dev-box has no route to one (`compute --need quiet` exit 69: boat, colab and gcloud CLIs not installed here; the full-access link to Jon's PC is unreachable). Waiting: atm10-ticks (the per-tick bar chart), agent-ab, density-fill (compiled aquifer timing), census-limits steps 2-3.
- Stopped 12/14 on Jon's word and not relaunched: parallel-census (5.0), ram-census (6.0), warm-start (7.0). Merged: agent-atm10 (3.1), compiled-aquifer (4.2d, untimed).

## Plan

Each stage ends on a measured number in PERF.md. Slots inside a stage touch disjoint files and can run in parallel.

### Stage 0: tools that run right the first time (done 12/14, 66f0f5c merged in 7f8803f; GitHub Actions `tools.yml` runs every tool's smallest real case on a bare ubuntu:24.04; timed jobs: `compute --need quiet,cpu:16g -- tools/job.sh <recipe>`) (Jon 12/14: "why is it so badly engineered all this really focus on that first")

Tonight 15+ runs were lost to the tools, not to Minecraft: a JDK found only on local disk, systemd assumed, a Bun shell string that broke, a missing data step, the wrong cargo profile, Ctrl-C starting the next round, a stop that SIGKILLed a JVM's exit hook, a JVM that died with only "exited during start", a lock held through a 10-minute hang, output lost through `| tail`, busy-box rows thrown away, two workers editing the same files. Root causes (blind review + Lead, evidence in the review thread "Blind review: MC Hyper engineering"):
1. Each tool works out the machine on its own, mid-run (two JDK helpers until 4934982, `systemd-run` called directly in bench.ts/netbench.ts, JDK majors hardcoded per loader, hidden `~/.mmt` defaults, Bun unpinned). Cost grows as tools x machine kinds.
2. Each tool starts and stops processes its own way (server.ts signal handler, SIGKILL-only stop without systemd, no exit code or OOM in errors, lease taken before waiting).
3. Failures leave no record (rows only on success, no run log, no machine/job id on rows).
4. A class of bug gets fixed in one place and left next door (symlinked `mods/` fixed, `libraries/` still symlinked; RCON timing fixed only in chunks.ts).
5. Zero tests and no CI for 23 tool entry points while several workers edit tools/lib; the Lead wrote a new inline `compute -- bash -c` script for every job, and briefed two workers on the same file.

Fix (one worker, one branch, nothing else edits tools/lib meanwhile): one pinned manifest (Calcite's vanilla.toml model: every input with its checksum, Bun version, JDK major from the version's or pack's own metadata, cargo profile), one machine layer with a seconds-long preflight every tool calls before the lease or any download, one run lifecycle (run dir + log, process group, console stop -> wait -> TERM -> KILL on every path, exit code/OOM named, a row in `finally` with status and machine/job id), committed job recipes for compute instead of inline bash, and a CI job on a bare container (no systemd, empty ~/.mmt) that runs each tool's smallest real case in minutes (modding-accelerator's portable.yml pattern). Duplicate paths are deleted, not kept beside the new one.

### Stage 1: baselines a host recognises (in progress)

- 1.1 done: Calcite vs vanilla chunk test verified; `tools/chunks.ts` (vanilla / calcite / pack servers, same method).
- 1.2 done: ATM10 vs vanilla 1.21.1 chunk generation, start-up, peak memory (PERF.md "Terrain generation").
- 1.3 done (first pass): ATM10 generation profile by stage and owner. Next pass: wall-clock mode (`-e wall`) to see what worker threads wait on, since ATM10 keeps only ~3 of 8 cores busy, and deobfuscated vanilla 1.21.1 for a like-for-like split (`tools/lib/deobf.ts`).
- 1.4 ATM10 idle and start-up: resident memory and CPU with nobody online, the 143 s start-up split by phase (mod loading, registries, KubeJS, datapack reload, spawn prep), and the post-"Done" server-started handlers (ComputerCraft creative tabs, MEGA Cells recipe scan) that keep the main thread busy after "Done".

### Stage 2: ATM10 under players

- 2.1 Done (28ca479): 20 protocol bots join ATM10 and stay 60 s, 0 kicked, 8,578 chunks streamed (`bun tools/bot/join-check.ts --pack <server dir> --bots 20`). Channels come from NeoForge's negotiation plus the pack's jars (`tools/bot/harvest.ts`), corrected from the server's mismatch replies. Limit: a mod whose configuration task waits for its own reply needs one (today Zeta and Unrestricted's account report, in fml.ts and bot.ts); the next pack can bring another. The universal fix is a real headless client per pack for the join and protocol bots after it, not more replies.
- 2.2 `bench.ts` gains pack targets (any installed server folder, like `chunks.ts`), then ATM10 Idle / Load / Super-Heavy baselines with profiles.
- 2.3 Parity oracle proven on ATM10 (three stock runs identical after the masked noise, injected bug caught).

### Stage 3: today's agent on ATM10

- 3.0 Why this route (Jon asked 12/14 why Calcite can't take mods): ATM10's 217 mods with server mixins ship 2,368 patch classes over 673 vanilla classes (`bun tools/mixins.ts <mods-dir>`, 2 s) (110 in terrain; `Entity` by 48 mods), 238 use access transformers, 12 ship coremods. Calcite has none of those classes, so the speed has to come from inside the Java server (README "Why not just use Calcite?").
- 2.2 Done (bc64597): `bun tools/bench.ts run --target pack:<dir or name=url> --scenario load|heavy` runs ATM10 with 20 / 80 protocol bots (channels learned once per pack, cached); quiet stock timing running.
- 3.1 (worker "Agent on ATM10", t3/agent-atm10) Agent loads fail-closed on NeoForge 1.21.1 + ATM10, logs what it found by structure, shadow check on. Each takeover checks the post-mixin bytecode of the method it replaces and stays stock where a mod patched it.
- 3.2 Tracking and compression patches A/B on ATM10 Load and Super-Heavy, oracle SAME.
- 3.3 Forge's per-packet `sendto` (1.10 per packet measured on Forge 1.20.1): check whether NeoForge 1.21.1 inherited it; if so, flush batching (one write per player per tick) is the fix.

### Stage 4: terrain generation, the modded pain point

Calcite's lesson, from its numbers: it does not win by using more cores (vanilla already spreads generation over ~5 cores) but by spending 3.8× less CPU per chunk. Its worldgen compiles the data-driven density-function graph into a small program with interval analysis that skips work whose result cannot matter.

- 4.0 The JVM first, since GC + JIT is 31% of ATM10's generation CPU and start-up is 143 s. Generational ZGC vs the pack's G1: measured, no win (same 114 s, 12.0 vs 8.2 GB, slower start; PERF.md experiments), so the GC swap is out. Java 25: ATM10 runs on it unchanged (start 138 s vs 162 s, generation 98 vs 89 s in one pair: inside the noise). Java 25 AOT cache: the one-step training run wrote no cache because the cache is dumped at JVM exit and `Server.stop` kills the scope 90 s into shutdown; its log also skipped 2,837 classes (signed jars, classes linked before the dump, mixin-transformed classes from NeoForge's own loaders), so the ceiling is the JDK and plain libraries, not mod loading. Parked: the start-up profile (PERF.md "ATM10 start-up") puts class loading and Mixin at 5%, GC + JIT at 45%. G1 marking threshold: the pack's `InitiatingHeapOccupancyPercent=15` starts concurrent marking at 15% heap (G1 concurrent threads 9% of generation CPU); with 45, noisy dev-box pairs looked 25% faster, but the quiet-sandbox A/B (3 interleaved rounds) gave 87–91 vs 86–88 s: no gain, a dead end (PERF.md experiments). So no JVM flag is left to pull; GC + JIT shrinks only by allocating less and doing less work, which is Stage 4.2.
- 4.1 The floor for each part ATM10 spends on (noise, features, surface rules), from 1.3's numbers.
- 4.2 Density functions (29%, the biggest piece of real work; design and steps in `docs/density.md`). ATM10's overworld noise router is vanilla 1.21.1's, unchanged: no jar or KubeJS file overrides `data/minecraft/worldgen/noise_settings/overworld.json` (Nullscape replaces only the End's; TerraBlender changes the biome source, not terrain shape), so speeding up the vanilla router speeds up ATM10 directly. The router is data (vanilla and mod-added), so a compiled evaluator (JVM bytecode, or batched native with Java's exact operation order) can apply to any pack; unknown function types stay on the stock path. Bit-exact against stock heightmaps and block states for seeded worlds. 4.2a scorecard: `tools/density` on branch t3/density-harness (stock fill ~26–29 ms/chunk on one core, finalDensity 4,312 nodes, checksum stable across runs), proof runs finishing. 4.2b+c offline prototype (compiler + range pruning, `--compiled` against the same checksum): worker on t3/compiled-router, brief in /srv/t3/.handoffs/mc-hyper/2026-12-14-compiled-router.
- 4.3 Whatever 4.1 ranks next (feature placement, structure search, lighting, saving), each its own A/B.

### Stage 5: drop-in packaging

- 5.1 One release file (`mc-hyper.jar` with the native library inside, extracted at start) and `mc-hyper install <server folder>` that adds the one `-javaagent` line to `user_jvm_args.txt` (or the start script) and `uninstall` that removes it.
- 5.2 Proof on three real packs: ATM10 (NeoForge 1.21.1), ATM9 (Forge 1.20.1) and a Fabric pack, each started from its official server files exactly as a host would.

## Open questions for Jon

- Third-party performance mods (C2ME, Lithium's NeoForge build and others) that ATM10 does not ship: in scope as a measured "recommended mods" report, or out of scope because the pack author owns the mod list?

## Prior art

- Calcite (github.com/tinuxongit/calcite, AGPL-3.0): vanilla 26.4 rewritten in Rust, packet-for-packet parity tests; chunk generation via a compiled density-function program (`crates/worldgen/src/compile`). The chunk test's method is ours (`tools/chunks.ts`).
- Lithium (CaffeineMC): exact-parity optimisations as per-version mixins; its parity bar is ours.
- C2ME: parallel chunk generation and a density-function compiler for Fabric (NeoForge builds exist for some versions).
- Paper / Pufferfish / Purpur / Folia: libdeflate compression, Moonrise chunk system, region threading.
- Krypton, ScalableLux/Starlight, FerriteCore, ModernFix (ATM10 ships ModernFix, FerriteCore, Clumps and spark).

## Findings before 2026-12-13

- Stock vanilla 1.21.1 Super-Heavy (80 bots, 5,200 entities): 1.9 TPS, ~484 ms main-thread CPU per tick, 318 ms of it entity tracking between ticks; game MSPT under-reports the tick ~3×.
- Track 2 (native kernels, exact on Java 8/17/21/25): inflate 3.1×, deflate 2.1× on whole chunks, tracking sweep 6.9× end to end, box query 4.2× (parked).
- Track 1 (agent): tracking patch 318 → 100 ms/tick, chunk throughput ~2×, TPS 1.9 → 2.0 because chunk sending (137 ms/tick) took the freed time. Stock Forge 1.20.1 + mods: 1.0 TPS, ~950 ms main CPU/tick, Netty kernel time 41% of a core.
- Netty's incubator io_uring transport garbles Forge 1.20.1 streams: disqualified on parity. Batching flushes is the networking lever (100–270× over a syscall per packet).

## Client side

Sodium-style rendering on `client-v1` (PR #2), measured on Jon's 3070 through pc-sandbox with the client on a hidden desktop. Next there: GPU-instanced entities (mob farms are the one scene far below 144 Hz), then baking static block entities into section meshes.

- 2026-12-14: the Dec 10 client build worker (mob rendering) never started: Opus hit its rate limit. Its first slice, a walking-mob baseline (AI on) on the 3070, is briefed at dev-box `~/.handoffs/mc-hyper/2026-12-14-client-mob-baseline/brief.md` for an Ember worker on pc-sandbox; launching it failed because pc-sandbox did not answer (127.0.0.1:3774 tunnel). Launch again when `t3_environment_links` shows it reachable.
