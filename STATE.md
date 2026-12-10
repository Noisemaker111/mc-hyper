# MC Hyper state

Living state for the Lead and anyone picking the project up. Last updated 2026-12-10.

## Goal

One drop-in (`-javaagent:mc-hyper.jar` + `libmchyper.so`) that makes any Minecraft server (any version, any loader, any modpack) measurably faster with zero gameplay difference, proven by A/B runs against the same stock server across at least two versions/loaders.

## Approach

1. Measure stock first: `tools/bench.ts` runs real unmodified servers (Fabric 1.21.x and Forge 1.20.1 with real mods to start) at Idle, Load (20 bots) and Super-Heavy (60–100 bots, 5,000+ entities, chunk streaming), and profiles each, so we build for the stages that actually cost time.
2. Discovery by structure, not names: the agent finds hot code by what it calls (JDK and library APIs that every version shares: `java.util.zip.Deflater`, Netty channels and pipelines, `AABB`-shaped double math, entity list iteration) and verifies the shape before patching; anything unsure stays stock.
3. Close to the hardware where it buys big wins (Jon 2026-12-10: "get barebones to the hardware so huge improvements is possible", not a rule that every kernel is hand assembly). Per-tick batches go through one JNI/FFM call over aligned off-heap SoA buffers into cache-friendly, branchless code with explicit SIMD where the compiler misses it, each measured against its floor. Parity shapes the vector width: exact work on Minecraft's `double` boxes is 4 lanes per op in Java's operation order; 8-wide `float` and FMA are used as conservative prefilters whose survivors get the exact check.
4. Networking straight to raw `io_uring` (registered buffers, batched submission, multishot receive) with libdeflate compression. Minecraft is TCP, so GSO/GRO help only through the kernel's own TCP offloads, and true kernel bypass (DPDK/AF_XDP plus a user-space TCP stack) needs root and a dedicated NIC this shared box doesn't have; the track measures io_uring first and records what bypass would add.
5. Every patch ships with a parity verdict from the differential oracle (same seed, same bot script, stock vs patched, compare world, entities and packets).

## Tracks (sub-threads, push to `hyper-v1`; all three started 2026-12-10)

| track | owns | first proof |
| --- | --- | --- |
| 1 agent | `agent/` | agent loads on 2+ versions/loaders, logs what it found by structure, patches nothing it can't verify, server behaves identically |
| 2 native | `native/mchyper` | SIMD kernels + JNI/FFM bridge, bit-exact vs scalar reference on real captured entity data, measured speedup per kernel |
| 3 harness + net | `tools/`, `results/`, `native/mchyper-net` | stock baselines on 2 versions × 3 scenarios in `PERF.md`, bot swarm, parity oracle; then io_uring transport A/B |

## Prior art to build on

- Lithium (CaffeineMC): exact-parity optimisations as per-version Fabric mixins; its parity bar is ours.
- Paper / Pufferfish / Purpur: already use Velocity's native libdeflate for packet compression and Moonrise's chunk system; Folia splits the world into regions ticked in parallel.
- Krypton (Fabric): Velocity natives + Netty pipeline tweaks for Fabric. C2ME: parallel chunk generation. ScalableLux/Starlight: lighting. FerriteCore/ModernFix: memory.
- Netty 4.2: io_uring transport built in (was incubator); Minecraft already uses epoll on Linux.

## Open questions

- Which stages dominate stock MSPT on each scenario (profiles pending).
- Whether a version-agnostic structural match can find entity collision and tracking safely on 1.12.2 through 1.21.x, or only JDK/library-level hooks (compression, Netty, GC) are truly version-agnostic.

## Client side (started 2026-12-10 on `client-v1`, PR #2)

Sodium's approach (compact vertices, one GPU buffer per region with multidraw, visibility culling, off-thread meshing into native memory) is the client-side version of this project; Nvidium (mesh shaders) and VulkanMod go further. If it starts, it reuses:
- `~/Projects/modding-accelerator/coverage/changes/*.json`: the game's change map between every version pair from 1.10.2 to 26.2, including rendering, so version-to-version renderer changes are looked up, not rediscovered.
- GPU proofs on Jon's RTX 3070 through `pc-sandbox` with `compute run --need rtx3070`, the client always on a hidden desktop (never on Jon's screen; pattern in `asa-render/lib/hidden-launch.ts`); builds and headless checks stay on dev-box.
- GPU route (fixed 2026-12-10 by the Compute Lead): dev-box is linked full-access to pc-sandbox (`t3_environment_links` lists it; expires 2027-01-09), where MC Hyper is cloned and registered as its own project (id from `t3_project_list` with that environmentId). The Lead delegates the 3070 run there (`target.environmentId` + that projectId, no worktree isolation), and the child runs `compute run --need rtx3070` with the client on a hidden desktop. The PC's main T3 is linked read-only, so PC threads are searchable from here.

## Findings so far (2026-12-10)

- First stock baseline (vanilla 1.21.1, 80 bots, 5,200 entities; `results/20261210-054645-*`): the server runs at 1.9 TPS, ~484 ms of main-thread CPU per tick, ~318 ms of it entity tracking (each tracked entity × each player range check). That is the main target now, ahead of compression. The harness's MSPT (161 ms) under-reports the tick ~3× because its tick boundaries skip tracking; Track 3 is fixing it, and the box had ~310% CPU of other load during that run, so it gets rerun.
- Track 2 (done, head 8ed97ae): bridge contract `docs/bridge.md`, kernels exact on Java 8/17/21/25 (Lead re-ran `cargo test --release -p mchyper`: pass). Inflate 3.1×, deflate 2.1× on whole chunks (packets under ~1–2 KB stay on Java), tracking sweep 6.9× end to end, box query 4.2× (parked: not parity-safe as a per-tick batch, and only ~4% of the tick). The `seen` mask lets stock `updatePlayer` run only for pairs that can change state; projected ~318 → ~48 ms, not yet measured in a server.
- Track 1 done (head 471a84d): the agent loads on Forge 1.12.2, Fabric 1.21, Forge 1.20.1 (31 mods) and vanilla 1.21.1, fail-closed per class loader, shadow-verified. Compression patch (≥2 KiB packets) and the entity-tracking patch are on by default. Tracking on vanilla 1.21.1 Super-Heavy: stage 318 → 100 ms/tick, chunk throughput ~2×, 0 shadow mismatches in 3,828 full stock re-runs, oracle SAME; TPS only 1.9 → 2.0 because chunk sending (137 ms/tick) took the freed time. Stock Forge 1.20.1 + mods: 1.0 TPS, ~950 ms main CPU/tick, Netty kernel time 41% of a core.
- Track 4 (started 2026-12-10, owns `agent/` + `native/mchyper` now): Forge proof of tracking, chunk-send reuse across players, tracking second pass, then the next top stage.
