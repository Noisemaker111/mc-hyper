# MC Hyper state

Living state for the Lead and anyone picking the project up. Last updated 2026-12-10.

## Goal

One drop-in (`-javaagent:mc-hyper.jar` + `libmchyper.so`) that makes any Minecraft server (any version, any loader, any modpack) measurably faster with zero gameplay difference, proven by A/B runs against the same stock server across at least two versions/loaders.

## Approach

1. Measure stock first: the server bench (`bun run bench`, whose script is on the `hyper-v1` branch) runs real unmodified servers (Fabric 1.21.x and Forge 1.20.1 with real mods to start) at Idle, Load (20 bots) and Super-Heavy (60–100 bots, 5,000+ entities, chunk streaming), and profiles each, so we build for the stages that actually cost time.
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

## Client side (idea, not started; Jon's call on when)

Sodium's approach (compact vertices, one GPU buffer per region with multidraw, visibility culling, off-thread meshing into native memory) is the client-side version of this project; Nvidium (mesh shaders) and VulkanMod go further. If it starts, it reuses:
- `~/Projects/modding-accelerator/coverage/changes/*.json`: the game's change map between every version pair from 1.10.2 to 26.2, including rendering, so version-to-version renderer changes are looked up, not rediscovered.
- GPU proofs on Jon's RTX 3070 through `pc-sandbox` with `compute run --need rtx3070`, the client always on a hidden desktop (never on Jon's screen; pattern in `asa-render/lib/hidden-launch.ts`); builds and headless checks stay on dev-box.

### Client tools and findings (2026-12-10)

- `bun tools/client-bench.ts doctor|run|profile` launches a real client (vanilla / Sodium / Sodium + Nvidium, GL or Vulkan) on a seeded world and fixed camera path, recording per-frame JSONL, per-API GL/VK call counts, JFR and screenshots; `client/probe` is its read-only in-game probe, `client/floor` the native meshing floor kernel. Linux runs under Xvfb + Mesa (counts, CPU, parity; never timing); the 3070 run goes through pc-sandbox on a hidden desktop.
- Mesa findings (`results/client/2026-12-10-mesa-26.3/`, PERF.md Client section): stock 26.3 already draws terrain from one GPU buffer with 3 indirect draws, so Sodium's core trick is in vanilla now; animated textures are 212 of vanilla's 218 draws per frame; mobs cost ~30 µs (vanilla) / ~13 µs (Sodium) of render-thread CPU each; chunk meshing 0.8–1.4 ms per section vs ~14 µs for a native full-cube kernel. Sodium is 0.9–3.7% pixels off vanilla (smooth lighting on side faces); vanilla-vs-vanilla noise is ≤0.003%.
- Heavy scenes (`--scene heavy`: new-terrain teleport, 32 blocks/s flight, village, 2,583 block entities, 1,000/3,000 mobs; `--rd 16,32`): its world is pregenerated server-only in the pool with `compute --cloud --out ".runs/client/worlds/*" -- bun tools/client-bench.ts world --scene heavy --rd 32`, and `bun tools/client-bench.ts tables` renders a run's `tables.md`. 3070 findings (`results/client/2026-12-10-3070-heavy-26.3/`, PERF.md "Heavy scenes" and "Where does a player drop below 144 Hz"): mob farms are the one real scene far below 144 Hz (3,000 mobs: 38–62 FPS in every config; 1,000: vanilla 107–138), owned by the render thread's Java entity vertex building and posing (driver 1–5%, GPU idle); block-entity rooms second (vanilla 108 FPS at rd 32); fast flight at rd 32 hitches ~once a second; pop-in after a teleport is paced by chunk delivery, not meshing.
- Next build by that ranking: GPU-instanced entities (pose matrices up, skinning on the GPU), then baking static block entities into section meshes. Native mesher and packed faces are behind (mesh threads mostly idle in every scene measured).
