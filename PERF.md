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

### Floor table (client)

Hardware: RTX 3070 (GA104 spec sheet: 5,888 FP32 lanes at 1.73 GHz boost = 20.3 TFLOP/s, 96 ROPs = 166 Gpixel/s, 448 GB/s GDDR6, 8 GB, PCIe 4.0 x16 = 31.5 GB/s, 6 GPCs); meshing on this Xeon, one core.

| stage | work that cannot be skipped | floor | Sodium now | vanilla now | gap × (Sodium) |
| --- | --- | --- | --- | --- | --- |
| driver submission per frame | terrain: one indirect(-count) draw per pass; animated sprites: one batched draw | ~5–10 calls | 488 GL / 218 VK calls (Mesa, 720p); 3070, 1080p: 302 GL calls ≈ 0.3 ms of render thread (~1 µs per call incl. swap), 140 VK calls = 0.23 ms whole frame CPU | 2,634 GL / 754 VK (Mesa); 3070: 252 GL / 101 VK | 30–60× in calls; ~0.3 ms of a 0.47 ms Sodium GL frame, the largest steady-scene cost |
| terrain vertex memory, rd 8 view (spawn) | 1.16 M visible faces | 9.2 MB at 8 B/face (kernel output) | 92 MB (20 B × 4 vertices) | 129 MB (28 B × 4) | 10× (Nvidium 16 B × 4 = 74 MB); rd 32 ≈ 16× more |
| chunk upload over PCIe while flying 20 blocks/s | new sections' vertices | bytes ÷ 31.5 GB/s | 6.8–8.8 MB/s measured | 7.7–8.8 MB/s | none: 0.03% of the bus |
| triangle setup + fill, rd 8, 1080p | 238k triangles (Sodium, measured); 2.07 Mpixel × overdraw | ~23 µs at 6 tri/clk × 1.73 GHz; ~12.5 µs per full-screen layer at 166 Gpix/s (≈ 0.05 ms with a few layers) | GPU busy 0.35 ms per frame (GL), 0.16 ms (VK); Nvidium 0.44 ms | 0.29 ms (GL), 0.20 ms (VK) | ~3–7×, but not the limit: the GPU idles 22–50% of every frame waiting on the render thread |
| chunk meshing CPU | face culling + per-corner AO + emit, per non-empty section | 14 µs/section measured ([`results/client/floor/mesh-floor.jsonl`](results/client/floor/mesh-floor.jsonl), full cubes only, real sections) | 0.8–0.96 ms | 1.0–1.37 ms | ~60× measured; ≥10× after allowing for models, fluids, tint and rebuilds |
| entity rendering CPU | per entity: pose matrices to the GPU, skinning on the GPU | <1 µs/entity (estimate: ~1 KB of bone matrices) | ~13 µs/mob (Xeon, Mesa); 3070 PC: 6.0 µs (GL) / 5.1 µs (VK) per mob per frame, + 1.5 µs GPU | ~30 µs/mob (Xeon); 3070 PC: 10.5 µs (GL) / 7.7 µs (VK) | ~6× (floor still an estimate); 256 mobs = 1.5 ms of a 1.8 ms Sodium GL frame, the largest absolute gap measured |

### Where is the next order of magnitude after Sodium?

Evidence (counts and CPU on Mesa, frame and GPU time on the 3070):

1. Not terrain draw submission on 26.x. Vanilla already draws terrain with 3 GPU-indirect calls, and Sodium's ~15 terrain multidraws plus ~25 other draws are small. Nvidium's mesh-shader path removes CPU work that is already small, and it is NVIDIA-only.
2. Not PCIe or upload bandwidth (0.03% of the bus while flying).
3. Not GPU raster at normal render distances: the 3070's floor for a render-distance-8 terrain frame is tens of µs. The GPU-side lever is memory: 8-byte packed faces instead of 80 bytes per quad is 10× less VRAM and vertex fetch, which is what makes render distance 32+ cheap (Distant Horizons/Voxy territory).
4. Yes for chunk meshing: Java meshers spend ~1 ms per section where a bitmask kernel on the same real sections needs ~14 µs. This buys pop-in latency and CPU (cores freed for the render thread), not steady FPS.
5. Yes for entities, measured on the 3070: every config is render-thread bound (CPU busy ≈ frame time, GPU 50–78% busy), and 256 mobs add 1.5 ms of render-thread CPU to Sodium GL's frame against 0.37 ms of GPU work (6 µs vs 1.5 µs per mob per frame). This is the one that moves FPS in real worlds (farms, mob-heavy bases). Second lever, steady scenes: per-call driver cost (~1 µs per GL call, two thirds of the render thread; Vulkan halves the frame's CPU). Nvidium's mesh shaders cut terrain draws 15× and make the frame slightly slower, confirming item 1.

Version-agnostic? The native cores are (a mesher that takes block ids, opacity and baked quads; an instanced entity path that takes pose matrices). The glue is not: finding a version's section compiler, baked model API and entity model calls is per-version work today (Sodium is per-version mixins, and 26.3 alone renamed its palette format to `{id, properties}`). Discovery by structure is plausible for the meshing input (a 16³ paletted container is a stable shape) and unproven for entity models. The cheapest proof is a native mesher behind 26.3's section compile, A/B'd with this bench for pop-in CPU and screenshot parity.

The Windows path is proven: `doctor` opens a real window on the hidden desktop and checks none lands on Jon's, every run re-checks each second, and the 3070 run above went through `compute run --need rtx3070` (the GPU broker stops the job if Jon starts a game).
