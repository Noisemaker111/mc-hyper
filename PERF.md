# MC Hyper performance ledger

The number Jon feels: **server tick time (MSPT p95/p99) under real load**, with TPS held at 20 and zero parity differences. Secondary: RAM, GC pause ms, CPU-seconds per tick, chunk-send latency to a moving player, bytes on the wire.

`bun tools/bench.ts` writes one JSONL line per stage per run under `results/`; `bun tools/bench.ts report` prints the latest run and its diff against the previous one.

## Hardware (dev-box, measured 2026-12-10)

Xeon E3-1270 v6: 4 cores / 8 threads, 3.8–4.2 GHz, AVX2 + FMA (no AVX-512), 8 MB L3, DDR4 dual channel (~38 GB/s peak), 62 GiB RAM, Linux 6.8 with io_uring enabled (`io_uring_disabled=0`). Shared with live ARK servers, so every A/B is interleaved and reports the box's load next to it. Peak AVX2 FMA: 2 × 8 fp32 × 2 = 32 FLOP/cycle/core, about 134 GFLOP/s per core.

## Floor table

Floors are computed from the hardware numbers above for the Super-Heavy scenario (100 players, 5,000 entities, view distance 10). "Now" is filled by the stock baselines; nothing here is measured yet.

| stage (per tick unless noted) | work that cannot be skipped | floor | stock now | gap × |
| --- | --- | --- | --- | --- |
| whole tick | sum of the rows below | ~1 ms (est.) | — | — |
| entity movement + collision broadphase | 5,000 AABBs (6 doubles, 48 B each, 240 KB, fits L3) against a spatial grid, ~20 neighbours each = 100k box tests, 4 f64 lanes per AVX2 op (Minecraft uses double) | ~10–30 µs | — | — |
| entity tracking / relevancy | 100 players × 5,000 entities = 500k distance tests, 4 f64 lanes per op | ~20 µs | — | — |
| entity AI / pathfinding | mob logic; mostly branchy Java, cannot be vectorised safely | to measure | — | — |
| chunk send compression (Netty threads: lowers CPU and chunk latency, MSPT only if the tick waits on it) | 100 players × new chunks per tick when moving; libdeflate level 6 ~2–3× zlib throughput on whole buffers | bytes ÷ ~300 MB/s/core | — | — |
| network I/O | ~100 sockets × ~20–40 packets/tick; one batched `io_uring` submit per tick vs one syscall per flush | ~10–50 µs | — | — |
| lighting, fluids, random ticks | loaded chunks × sections; skip unchanged sections | to measure | — | — |
| region/NBT save | dirty chunks only, off the main thread | 0 on the tick | — | — |
| GC | allocation rate × pause model; off-heap hot state removes the churn | ~0 ms pauses (ZGC/Shenandoah or no churn) | — | — |

## Assumptions (law, requirement or choice)

| assumption | kind | note |
| --- | --- | --- |
| exact gameplay parity with the stock server, including mods | requirement | Jon: "100% vanilla & mod exact parity" |
| works on any version and loader without per-version names | requirement | Jon: "any minecraft version and mod" |
| the main thread is the bottleneck, so MSPT is the number | choice | verify with the profiler on each baseline before building kernels |
| a JNI call per entity is cheap enough | choice, likely false | JNI crossings cost ~10–50 ns each; native only pays when work is batched per tick, not per entity |
| `java.util.zip` is "slow Java zlib" | false | `Deflater` already calls native zlib; the win is libdeflate's faster whole-buffer path and fewer copies, ~2–3×, not 10× |
| io_uring lowers MSPT | choice, unproven | Netty runs on its own threads; it can lower CPU and latency, MSPT only if the tick waits on it |

## Experiments

| date | hypothesis | predicted | measured | parity | kept? | commit |
| --- | --- | --- | --- | --- | --- | --- |

## Client

The number Jon feels on the client: **frame time p99 and FPS on a fixed scene on his RTX 3070**, with screenshots matching vanilla within vanilla's own run-to-run noise. Secondary: render-thread CPU per frame, chunk-load CPU (pop-in), VRAM.

`bun tools/client-bench.ts run` fetches a real client (26.3, Fabric 0.20.1, pinned Sodium 0.9.3 and Nvidium 0.4.4-beta8; Nvidium only accepts Sodium 0.9.2/0.9.3), builds a seeded world once with the real server, and plays one camera path per config, interleaved: settle at spawn, fly 600 blocks at 20 blocks/s, hold, pan 270°, hold, 256 still mobs (NoAI) in view. A read-only probe agent (`client/probe`, wraps LWJGL's GL/Vulkan/SDL entry points by library structure) writes per-frame JSONL: frame time, render-thread CPU, GL GPU time (timer queries), API calls, draw calls, draws, directly submitted indices, upload/copy bytes, VRAM, per-API counts, sampled calling stacks, thread CPU by group; `--jfr` adds a JFR profile of the path. `doctor` checks a box in seconds; `report`, `parity`, `profile` re-read a run. On Linux each client runs in a 3-core / 6 GB cgroup scope on a private Xvfb with Mesa (llvmpipe/lavapipe, EGL forced: Xvfb's GLX has no visual 26.x accepts): parity and counts only, never timing. On Windows it runs on an invisible desktop (`CreateDesktopW`) and waits for the GPU to be idle.

GPU run (from the PC side, one at a time):

```
bun tools/client-bench.ts doctor
compute run --need rtx3070 -- bun tools/client-bench.ts run --tag 3070 --repeats 3 --jfr
```

### Counts and parity (dev-box, Mesa, 2026-12-10)

Run: [`results/client/2026-12-10-mesa-26.3/`](results/client/2026-12-10-mesa-26.3/) (`summary.jsonl` per segment, `frames/*.jsonl.gz` per frame, `parity.jsonl`, `profile/`, `shots/`). 1280×720, render distance 8, means of 2 repeats, steady scene = second half of the hold after the pan. Frame times on llvmpipe are not reported; they measure a CPU rasteriser.

| config | GL/VK calls per frame | draw API calls | draws | indices drawn directly | render-thread CPU p50 (Vulkan), still → +256 mobs | meshing CPU per new section (fly) | pixels off vs vanilla (noise 0–0.003%) |
| --- | --- | --- | --- | --- | --- | --- | --- |
| vanilla GL | 2,634 | 218 | 816 | terrain is GPU-indirect (3 calls), not visible | — | 1.33–1.37 ms | — |
| vanilla Vulkan | 754 | 218 | 816 | same | 4.5 → 12.1 ms | 1.00–1.32 ms | 0.005–0.08% |
| Sodium GL | 488 | 39 | 594 | 714k (238k triangles) | — | 0.78–0.87 ms | 0.9–3.7% |
| Sodium Vulkan | 218 | 39 | 594 | 714k | 2.0 → 5.3 ms | 0.91–0.96 ms | 0.87–3.5% |
| Sodium + Nvidium | Nvidium disables itself on llvmpipe ("Not all requirements met"); identical to Sodium GL here | | | | | | |

What the counts say:
- Stock 26.3 already ships Sodium's core idea: one big GPU buffer (`UberGpuBuffer` + TLSF allocator, persistently mapped staging) and terrain drawn with 3 `glMultiDrawElementsIndirect` per frame. "Stock vs Sodium" is a smaller gap on 26.x than on older versions.
- 212 of vanilla's 218 draw calls per frame, and most of its 2,634 GL calls, are animated textures: `SpriteContents$AnimationState.drawToAtlas` draws each animated sprite into the atlas every frame (probe's sampled stacks). Sodium issues 21 instanced draws in the same scene (presumably its animate-only-visible-sprites path).
- 256 mobs add ~144k indices but only 2–3 draw calls: entity draws are already batched; the cost is building every entity vertex on the CPU each frame. Render-thread CPU (Vulkan, where lavapipe rasterises off that thread) rises by 7.6 ms in vanilla (~30 µs per mob per frame) and 3.3 ms in Sodium (~13 µs per mob).
- Meshing: JFR puts 43–54% of the mesh threads in section compile (the rest of `Worker-Main` is the integrated server's world loading); vanilla's meshing time is 41% ambient-occlusion lighting and 20% block-state lookups through `PalettedContainer`. CPU ÷ 6,733 non-empty sections the fly brings into view (counted from the save), rebuilds included; the cgroup is shared with llvmpipe, so treat as ±30%.
- Parity: Sodium differs from vanilla on side-face smooth lighting (diff images in `shots/`), above noise at every checkpoint; Sodium is not pixel-exact against vanilla. GL and Vulkan vanilla agree within 0.08%. The probe's GL readback (the Windows screenshot path) is pixel-identical to the Xvfb framebuffer.

### Frame time on the RTX 3070 (Jon's PC, 2026-12-10)

Run: [`results/client/2026-12-10-3070-26.3/`](results/client/2026-12-10-3070-26.3/) (`means.jsonl` = the tables below, `summary.jsonl` per segment and repeat, `frames/` per frame, `parity.jsonl`, `profile/` render-thread JFR, `shots/`). `compute run --need rtx3070 -- bun tools/client-bench.ts run --tag 3070 --repeats 3 --jfr`: 1920×1080, render distance 8, vsync off, uncapped, 5 configs × 3 interleaved repeats, all 15 runs ok, every client on a hidden desktop (checked every second: no window on Jon's). Means of 3 repeats; p50 spread across repeats ≤ 0.1 ms in the steady scene. Render-thread CPU is the per-segment mean (Windows charges thread CPU in 15.6 ms ticks, so per-frame percentiles are meaningless there). GPU busy = nvidia-smi utilisation sampled every 100 ms over the segment × mean frame time; the probe's `gpu_p50` is the GPU's frame period (end-of-frame timestamp deltas), which equals frame time whenever the CPU is the limit. Nvidium was active: the log says `Enabling Nvidium` and it issues 31–41 draws per frame against Sodium's 571. Vulkan configs have no screenshots on Windows (the readback is GL), so no parity for them in this run.

Steady scene (second half of the hold after the pan):

| config | FPS | frame ms p50 / p95 / p99 | render-thread CPU ms | GPU busy ms (util) | GL/VK calls | draws | pixels off vs vanilla GL (noise 0%) |
| --- | --- | --- | --- | --- | --- | --- | --- |
| vanilla GL | 1,783 | 0.53 / 0.73 / 1.19 | 0.54 | 0.29 (51%) | 252 | 604 | — |
| vanilla Vulkan | 3,398 | 0.29 / 0.34 / 0.57 | 0.27 | 0.20 (67%) | 101 | 603 | no shots |
| Sodium GL | 1,995 | 0.47 / 0.61 / 1.04 | 0.48 | 0.35 (69%) | 302 | 571 | 1.1–4.7% |
| Sodium Vulkan | 3,555 | 0.28 / 0.32 / 0.49 | 0.23 | 0.16 (59%) | 140 | 571 | no shots |
| Sodium + Nvidium | 1,783 | 0.51 / 0.71 / 1.11 | 0.53 | 0.44 (78%) | 302 | 37 | 1.5–20.9% |

256 still mobs in view:

| config | FPS | frame ms p50 / p95 / p99 | render-thread CPU ms | GPU busy ms | CPU per mob per frame | GPU per mob per frame |
| --- | --- | --- | --- | --- | --- | --- |
| vanilla GL | 301 | 3.06 / 4.73 / 6.88 | 3.24 | 1.03 | 10.5 µs | 2.9 µs |
| vanilla Vulkan | 445 | 2.14 / 3.54 / 4.84 | 2.25 | 0.76 | 7.7 µs | 2.2 µs |
| Sodium GL | 480 | 1.82 / 3.56 / 5.32 | 2.01 | 0.72 | 6.0 µs | 1.5 µs |
| Sodium Vulkan | 634 | 1.45 / 2.26 / 4.01 | 1.53 | 0.56 | 5.1 µs | 1.5 µs |
| Sodium + Nvidium | 456 | 1.98 / 3.47 / 5.44 | 2.12 | 0.77 | 6.2 µs | 1.3 µs |

(per mob = entities segment minus the steady hold, ÷ 256.)

Render thread, JFR over the whole path (rep 1; execution + native samples): Sodium GL 49% inside GL calls + 18% window/swap, 17.5% game Java, 7.7% Sodium Java; vanilla GL 51% GL calls (40.7% of samples sit in the game's own `glGetError`, where NVIDIA's threaded driver makes the caller wait for its worker thread), 41.5% game Java (top: `BufferBuilder.addVertex` 8.9%); Sodium Vulkan 55% in Vulkan calls, 24% game, 9% Sodium (top Java: `EntityRenderer.renderCuboid`). Nvidium: 51% GL, 18.5% swap, 20% game, 0.3% Nvidium itself.

Parity: vanilla GL repeats are pixel-identical (0% at every checkpoint), and both mods are deterministic (identical numbers in all 3 repeats). Sodium is 1.1–4.7% off, the side-face lighting difference Mesa already showed. Nvidium draws the same geometry but shades top faces slightly differently (mean 3/255): 1.5% with mobs, 7% at the far holds, 21% on the snow-covered spawn view where top faces fill the screen. Neither is pixel-exact against vanilla.

Where the frame goes on real hardware: the render thread, in every config. It is busy 90–96% of the frame (CPU ms ≈ frame ms) while the GPU is busy only 50–78% of it, so the 3070 waits on one CPU thread. In the steady scene that thread's time is mostly the GL driver, not Java: two thirds of Sodium GL's render-thread samples are inside GL calls or swap, about 1 µs per call across ~300 calls (0.3 ms of a 0.47 ms frame). The same work through Vulkan takes half the CPU (0.23 ms, 140 calls), and Nvidium's mesh shaders don't help here because terrain submission was never the cost (37 draws, but the same 302 GL calls and a slightly slower frame). The biggest gap in absolute frame time is entities: 256 mobs add 1.5 ms of render-thread CPU to Sodium GL's frame (6 µs per mob per frame, Java vertex building plus the calls that upload it) against 0.37 ms of GPU work. That's 3–4× more CPU than GPU for the same mobs, and it is the only segment where frames leave 1 ms. A GPU-skinned entity path (pose matrices up, vertices built on the GPU) attacks exactly that, and a lower-overhead submission path (Vulkan or a GL path with few, fat calls) is the steady-scene lever. Caveat: a hidden desktop is never composited, so present cost is not in these numbers. At 0.3–3 ms frames that is a fixed cost all configs share.

### Heavy scenes on the RTX 3070 (Jon's PC, 2026-12-10)

Run: [`results/client/2026-12-10-3070-heavy-26.3/`](results/client/2026-12-10-3070-heavy-26.3/) ([`tables.md`](results/client/2026-12-10-3070-heavy-26.3/tables.md) has every scene × config × render distance; `means.jsonl` with downsampled frame-time histograms, `summary.jsonl`, `parity.jsonl`, `profile/` with a per-scene render-thread split, `shots/`; per-frame logs stay in `.runs/`). `compute run --need rtx3070 -- bun tools/client-bench.ts run --scene heavy --rd 16,32 --configs vanilla-gl,vanilla-vk,sodium-gl,sodium-vk --repeats 3 --jfr --max-fps 240`: 1920×1080, 4 configs × render distance 16 and 32 × 3 interleaved repeats, all 24 clients ok, hidden desktop throughout. The world (seed 4242, 20,519 chunks covering every camera position at render distance 32) is pregenerated by the dedicated server in the pool (`bun tools/client-bench.ts world`, 3.4 min on a Boat VM, never on the PC), so chunks stream from disk as on a server, not from world generation.

The heavy path (`heavyPath` in `tools/client-world.ts`) follows the base path with: `tp-new` (teleport 4,000 blocks into never-seen terrain: every chunk enters range at once), `fast-fly` (32 blocks/s, elytra with rockets, 640 blocks) and `stop-fast` (the backlog after stopping), `hold-village` (the seed's nearest village from the server's own `locate`), `hold-storage` (2,583 block entities with renderers: chests, ender chests, shulkers, pots, skulls, trapped chests), `hold-mobs1000` and `hold-mobs3000` (mixed cows, pigs, sheep, chickens, villagers, creepers, wolves in view, NoAI, the 3,000 farm being the 1,000 plus 2,000 more rows).

Two changes from the earlier 3070 run. The game's own frame cap is 240 FPS: uncapped, light scenes run at 1,500+ FPS and took the 3070 past the GPU broker's 80 °C stop; any scene slower than 240 FPS is unaffected, faster ones read as "≥ 238". The cap is a spin-wait on the render thread (`FramerateLimiter`), so in capped scenes render-thread CPU includes the wait; the JFR "busy ms" below removes it. And the client gets 8 cores (`-XX:ActiveProcessorCount=8`, a typical gaming CPU) instead of the dev-box cgroup's 3. GPU busy is not comparable across configs here: the 3070 sits at 20–40% utilisation at 500–1,900 MHz in every scene, never the limit.

Frame time (FPS · frame p99 ms · share of frames missing a 144 Hz refresh, i.e. over 6.94 ms; means of 3 repeats):

| scene | rd | vanilla GL | vanilla VK | Sodium GL | Sodium VK |
| --- | --- | --- | --- | --- | --- |
| 3,000 mobs | 16 | 44 · 30.7 · 100% | 45 · 29.2 · 100% | 61 · 22.3 · 100% | 62 · 21.8 · 100% |
| 3,000 mobs | 32 | 41 · 32.2 · 100% | 38 · 37.9 · 100% | 57 · 22.7 · 100% | 62 · 21.2 · 100% |
| 1,000 mobs | 16 | 131 · 11.3 · 95% | 138 · 10.2 · 56% | 171 · 7.8 · 9% | 191 · 7.1 · 2% |
| 1,000 mobs | 32 | 107 · 13.8 · 100% | 107 · 13.0 · 100% | 154 · 9.4 · 18% | 183 · 7.6 · 7% |
| storage room, 2,583 block entities | 16 | 158 · 9.2 · 16% | 161 · 9.8 · 16% | 202 · 6.8 · 1% | 225 · 5.8 · 0.4% |
| storage room | 32 | 108 · 14.1 · 100% | 108 · 13.6 · 100% | 179 · 7.5 · 2.5% | 214 · 6.3 · 0.5% |
| fast flight, 32 blocks/s | 32 | 225 · 12.4 · 2.3% | 228 · 12.6 · 2.3% | 232 · 9.8 · 1.6% | 231 · 9.1 · 1.5% |
| teleport into new terrain | 32 | 233 · 8.4 · 1.9% | 233 · 8.3 · 2.0% | 234 · 7.8 · 1.6% | 235 · 7.6 · 1.5% |
| village | 32 | 234 · 6.2 · 0.5% | 235 · 6.7 · 0.9% | 231 · 6.3 · 0.6% | 235 · 5.7 · 0.3% |
| steady terrain (hold-pan) | 32 | 238 · 5.9 · 0.1% | 238 · 5.8 · 0.2% | 239 · 5.3 · 0% | 238 · 5.2 · 0% |
| fast flight | 16 | 236 · 6.8 · 0.9% | 236 · 7.2 · 1.1% | 237 · 6.4 · 0.6% | 237 · 6.4 · 0.6% |

Where the render thread goes (JFR, busy ms per frame and % of busy samples; "models" is 26.x's batched model submit, which is vertex building for entities and block entities alike):

| scene | rd | config | busy ms | driver | models (vertex building) | entity extract/setup | block-entity stage | terrain cull + draw prep | meshing (render thread) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 3,000 mobs | 16 | vanilla GL | 22.5 | 2% | 69% | 25% | 0% | 2% | 0% |
| 3,000 mobs | 16 | Sodium VK | 16.1 | 2% | 57% | 39% | 0% | 1% | 0% |
| 1,000 mobs | 32 | vanilla GL | 9.4 | 5% | 57% | 17% | 1% | 16% | 0% |
| storage room | 16 | vanilla GL | 6.3 | 6% | 61% | 1% | 18% | 8% | 0% |
| storage room | 16 | Sodium VK | 4.4 | 7% | 61% | 1% | 27% | 1% | 0% |
| storage room | 32 | vanilla GL | 9.3 | 5% | 56% | 1% | 13% | 20% | 0% |
| steady terrain | 32 | vanilla GL | 2.7 | 14% | 0% | 0% | 1% | 73% | 2% |
| steady terrain | 32 | Sodium VK | 1.1 | 42% | 1% | 6% | 3% | 16% | 1% |
| fast flight | 32 | vanilla GL | 3.4 | 10% | 0% | 1% | 2% | 71% | 1% |
| fast flight | 32 | Sodium VK | 2.3 | 25% | 1% | 3% | 4% | 35% | 11% |

Per object, from the busy-ms differences: each mob costs 7.4–7.6 µs of render thread per frame in vanilla (GL and VK alike) and 5.3–5.4 µs in Sodium (3,000 − 1,000 mobs ÷ 2,000), plus 9.4 KB of vertex data copied to the GPU per mob per frame in every config (28 MB per frame at 3,000 mobs; Sodium builds the same vertices faster, it doesn't send fewer). Each block entity costs 1.9 µs per frame in vanilla and 1.4 µs in Sodium (storage room − steady scene ÷ 2,583), plus 2.4 KB of vertices per frame, although none of them changes between frames. The driver is 1–7% of these scenes: Vulkan's lower per-call cost, the steady-scene lever, doesn't help here.

Pop-in. Two measures: on screen (GL configs; % of pixels still different from the settled frame, noise floor ~1.5–6% from animated water and lava in the flight scene) and, for vanilla, when the terrain bytes reached the GPU. Sodium's byte counts include its own buffer-arena copies (2.3 GB "streamed" in one teleport), so for Sodium only the screen numbers hold.

| scene | rd | config | on screen: % pixels missing at 0.5 / 1 / 2 / 4 s | vanilla: 50 / 90% of terrain bytes on the GPU |
| --- | --- | --- | --- | --- |
| teleport into new terrain | 16 | vanilla GL | 63 / 63 / 1.9 / 0 | 1.1 / 1.9 s |
| teleport into new terrain | 16 | Sodium GL | 63 / 45 / 0.4 / 0 | — |
| teleport into new terrain | 32 | vanilla GL | 66 / 66 / 8.5 / 2.2 | 3.3 / 8.0 s (VK 3.5 / 8.3 s) |
| teleport into new terrain | 32 | Sodium GL | 66 / 65 / 7.8 / 2.1 | — |
| stop after 32 blocks/s flight | 32 | vanilla GL | 4.6 / 1.9 / 0.1 / 1.7 (noise) | backlog drained in 0.3 s |

After a teleport nothing new is drawn for the first ~1 s at either distance; near terrain is in by 2 s, and at render distance 32 the far half keeps arriving until ~8 s (far chunks are few pixels, which is why the screen measure looks done long before the bytes are). During 32 blocks/s flight the drawn edge keeps up: the backlog when the camera stops drains in 0.1 s (rd 16) to 0.3 s (rd 32). What paces the fill is not compute: during the render-distance-32 teleport the mesh threads use 0.5–0.9 of 8 cores, IO 0.27 and the integrated server 0.1. The likely limiter (inferred, not yet counted) is the chunk-send protocol, read from 26.3's own classes: the client asks for `7 ms ÷ its measured ns per chunk` chunks per tick (`ChunkBatchSizeCalculator`), the server caps it at 64 per tick and starts at 9 (`PlayerChunkSender`); the ~530 chunks/s observed matches ~0.26 ms per chunk on the client. The 4,225 chunks of a render-distance-32 view take 3.3 s even at the 64-per-tick cap.

Frame spikes while streaming: fast flight at render distance 32 has 0.26–0.4% of frames over 16.7 ms (about one per second of flight), 99.9th-percentile frames of 29–41 ms and worst frames of 43–97 ms, in every config; at render distance 16 the same flight stays at p99 ≤ 7.2 ms. The averaged JFR split doesn't isolate single spikes; the render thread's terrain stage (culling and draw prep for 4× the sections) dominates the average in vanilla.

Parity: vanilla GL repeats differ by ≤ 0.26% of pixels; Sodium differs from vanilla as before (smooth lighting on side faces): 0.2–3% in the mob scenes, 1–2% in the storage room, 12.5% in new terrain, 19% in the village.

### Where does a player drop below 144 Hz, and what owns it?

Ranked by how far below 144 Hz the scene goes on the 3070 (6.94 ms budget per frame):

1. Mob farms and mob-heavy bases. 3,000 mobs in view: 38–62 FPS in every config, 100% of frames miss 144 Hz, and vanilla misses 60 Hz too. 1,000 mobs: vanilla 107–138 FPS (56–100% of frames miss), Sodium 154–191 (2–18%). Owner: the render thread's Java entity path. 94–96% of its time is building every entity's vertices on the CPU each frame (57–69%) and extracting and posing each entity (25–39%); the driver is 1–5% and the GPU idles at 20–40%. Cost: 7.5 µs (vanilla) / 5.4 µs (Sodium) of render thread and 9.4 KB of uploaded vertices per mob per frame. The 144 Hz budget therefore holds about 700 mobs in vanilla and 1,100 in Sodium. Floor: pose matrices up and vertices built on the GPU (instanced skinning): ~10 bones × 64 B ≈ 0.6 KB and ~0.5 µs of CPU per mob (estimate, not yet measured as a kernel), so ~10× less CPU than Sodium, 15× less than vanilla, and 15× less upload. That holds ~10,000 mobs at 144 Hz. The extract/pose stage alone is 1.8–2.1 µs per mob today, so the floor needs both halves rebuilt, not only the vertex building.
2. Storage rooms and builds full of block entities, at high render distance. 2,583 chests, shulkers, pots and skulls: vanilla 158 FPS at render distance 16 (16% of frames miss), 108 FPS at 32 (100% miss); Sodium 179–225 FPS (≤ 2.5% miss). Owner: the same vertex-building path (56–61% models + 13–27% block-entity stage): 1.9 µs (vanilla) / 1.4 µs (Sodium) and 2.4 KB per block entity per frame, re-built every frame although none of them changes. At render distance 32, vanilla's terrain stage adds the rest (20%). Floor: static block entities baked into the section mesh once (rebuilt only when one changes, like any block), ~0 per frame; only an opening chest lid needs a per-frame pose.
3. Fast flight at render distance 32: average frame stays above 144 Hz, but there is a visible hitch about once per second (0.3–0.4% of frames over 16.7 ms, worst 43–97 ms) in every config. Owner not isolated yet (needs per-frame attribution of the spike frames, not the averaged profile); the render thread's terrain stage is 71% of its average time in vanilla, 35% in Sodium Vulkan.
4. Pop-in after a teleport, nether portal or login: 1 s of nothing, ~2 s until the near view is in, ~8 s until all of render distance 32 is. Owner: chunk delivery pacing (inferred from 26.3's protocol constants and idle mesh threads), not meshing. Floor under the stock protocol: 4,225 chunks at the 64-per-tick cap = 3.3 s; without the cap, disk load plus meshing (4,225 chunks × ~10 non-empty sections × 14 µs on 8 cores ≈ 0.07 s of meshing). Flying at 32 blocks/s does not cause pop-in on this PC: the drawn edge is ≤ 0.3 s behind.
5. Not below 144 Hz on the 3070: steady terrain at render distance 32 (vanilla busy 2.7 ms per frame, 73% of it terrain culling and draw prep; Sodium Vulkan 1.1 ms), villages, and render distance 16 anywhere without crowds.

What to build, by this ranking: the entity path first (it is the only stage that takes real scenes below 60 Hz, and the same vertex-building code also owns block entities, item 2), then block-entity baking. A native mesher (pop-in) is behind: meshing threads are mostly idle in every scene measured here; the fill is paced by chunk delivery.

### Floor table (client)

Hardware: RTX 3070 (GA104 spec sheet: 5,888 FP32 lanes at 1.73 GHz boost = 20.3 TFLOP/s, 96 ROPs = 166 Gpixel/s, 448 GB/s GDDR6, 8 GB, PCIe 4.0 x16 = 31.5 GB/s, 6 GPCs); meshing on this Xeon, one core.

| stage | work that cannot be skipped | floor | Sodium now | vanilla now | gap × (Sodium) |
| --- | --- | --- | --- | --- | --- |
| driver submission per frame | terrain: one indirect(-count) draw per pass; animated sprites: one batched draw | ~5–10 calls | 488 GL / 218 VK calls (Mesa, 720p); 3070, 1080p: 302 GL calls ≈ 0.3 ms of render thread (~1 µs per call incl. swap), 140 VK calls = 0.23 ms whole frame CPU | 2,634 GL / 754 VK (Mesa); 3070: 252 GL / 101 VK | 30–60× in calls; ~0.3 ms of a 0.47 ms Sodium GL frame, the largest steady-scene cost |
| terrain vertex memory, rd 8 view (spawn) | 1.16 M visible faces | 9.2 MB at 8 B/face (kernel output) | 92 MB (20 B × 4 vertices) | 129 MB (28 B × 4) | 10× (Nvidium 16 B × 4 = 74 MB); rd 32 ≈ 16× more |
| chunk upload over PCIe while flying 20 blocks/s | new sections' vertices | bytes ÷ 31.5 GB/s | 6.8–8.8 MB/s measured | 7.7–8.8 MB/s | none: 0.03% of the bus |
| triangle setup + fill, rd 8, 1080p | 238k triangles (Sodium, measured); 2.07 Mpixel × overdraw | ~23 µs at 6 tri/clk × 1.73 GHz; ~12.5 µs per full-screen layer at 166 Gpix/s (≈ 0.05 ms with a few layers) | GPU busy 0.35 ms per frame (GL), 0.16 ms (VK); Nvidium 0.44 ms | 0.29 ms (GL), 0.20 ms (VK) | ~3–7×, but not the limit: the GPU idles 22–50% of every frame waiting on the render thread |
| chunk meshing CPU | face culling + per-corner AO + emit, per non-empty section | 14 µs/section measured ([`results/client/floor/mesh-floor.jsonl`](results/client/floor/mesh-floor.jsonl), full cubes only, real sections) | 0.8–0.96 ms | 1.0–1.37 ms | ~60× measured; ≥10× after allowing for models, fluids, tint and rebuilds |
| entity rendering CPU | per entity: pose matrices to the GPU, skinning on the GPU | ~0.5 µs/entity and ~0.6 KB of bone matrices (estimate) | ~13 µs/mob (Xeon, Mesa); 3070 PC, 256 mobs: 6.0 µs (GL) / 5.1 µs (VK); 1,000→3,000 mobs, 8 cores: 5.3–5.4 µs per mob per frame + 9.4 KB of vertices uploaded | ~30 µs/mob (Xeon); 3070 PC: 10.5 µs (GL) / 7.7 µs (VK) at 256 mobs; 7.4–7.6 µs at 1,000→3,000 | ~10× (Sodium) / 15× (vanilla) CPU, 15× upload; 3,000 mobs = 38–62 FPS in every config, the largest gap measured |
| block-entity rendering CPU | static block entities baked into the section mesh once; per-frame work only for animated ones (opening lids) | ~0 per frame per static block entity | 1.4 µs and 2.4 KB of vertices per block entity per frame (2,583 in view: 179–225 FPS) | 1.9 µs per block entity per frame (2,583 in view: 108 FPS at render distance 32) | unbounded for static ones: the work repeats every frame for geometry that never changes |
| chunk delivery after a teleport, rd 32 (4,225 chunks) | disk load + meshing; the stock protocol caps sending at 64 chunks per tick | 3.3 s at the protocol cap; ~0.07 s of meshing on 8 cores at the 14 µs/section kernel floor | near view in ~2 s on screen, same as vanilla; the full fill isn't measurable from Sodium's bytes (they include its arena copies) | 50% of terrain bytes in 3.3 s, 90% in 8.0 s; mesh threads 0.5 of 8 cores busy | ~2.5× to the protocol cap, then the cap itself; meshing is not the pacer |

### Where is the next order of magnitude after Sodium?

Evidence (counts and CPU on Mesa, frame and GPU time on the 3070):

1. Not terrain draw submission on 26.x. Vanilla already draws terrain with 3 GPU-indirect calls, and Sodium's ~15 terrain multidraws plus ~25 other draws are small. Nvidium's mesh-shader path removes CPU work that is already small, and it is NVIDIA-only.
2. Not PCIe or upload bandwidth (0.03% of the bus while flying).
3. Not GPU raster at normal render distances: the 3070's floor for a render-distance-8 terrain frame is tens of µs. The GPU-side lever is memory: 8-byte packed faces instead of 80 bytes per quad is 10× less VRAM and vertex fetch, which is what makes render distance 32+ cheap (Distant Horizons/Voxy territory).
4. Chunk meshing: Java meshers spend ~1 ms per section where a bitmask kernel on the same real sections needs ~14 µs. That buys CPU, but the heavy-scene run shows it does not buy pop-in on an 8-core PC: mesh threads are 0.5–1.3 of 8 cores busy even while flying at 32 blocks/s or filling a render-distance-32 view, and the fill is paced by chunk delivery (see "Heavy scenes").
5. Yes for entities, measured on the 3070: every config is render-thread bound (CPU busy ≈ frame time, GPU 50–78% busy), and 256 mobs add 1.5 ms of render-thread CPU to Sodium GL's frame against 0.37 ms of GPU work (6 µs vs 1.5 µs per mob per frame). This is the one that moves FPS in real worlds (farms, mob-heavy bases), confirmed by the heavy-scene run: 1,000 mobs take vanilla to 107–138 FPS and 3,000 take every config to 38–62 FPS, with the driver at 1–5% of the render thread. Second lever, steady scenes: per-call driver cost (~1 µs per GL call, two thirds of the render thread; Vulkan halves the frame's CPU). Nvidium's mesh shaders cut terrain draws 15× and make the frame slightly slower, confirming item 1.

Version-agnostic? The native cores are (a mesher that takes block ids, opacity and baked quads; an instanced entity path that takes pose matrices). The glue is not: finding a version's section compiler, baked model API and entity model calls is per-version work today (Sodium is per-version mixins, and 26.3 alone renamed its palette format to `{id, properties}`). Discovery by structure is plausible for the meshing input (a 16³ paletted container is a stable shape) and unproven for entity models. The heavy-scene ranking puts the entity path first, so that unproven part is the one to settle next: how to find a version's model-part and pose calls without names.

The Windows path is proven: `doctor` opens a real window on the hidden desktop and checks none lands on Jon's, every run re-checks each second, and the 3070 run above went through `compute run --need rtx3070` (the GPU broker stops the job if Jon starts a game).
