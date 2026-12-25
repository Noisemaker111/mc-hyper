# Hyper MC Drop-In Truth Map (ATM10-Core on Real Java 21)

This is the whole-system time map for **Door One (Hyper MC Drop-In)** from `hq/PLAN.md`: one real recording of a real heavy modded NeoForge 1.21.1 pack on real Java 21 HotSpot, covering every server tick, every client frame, every GC/safepoint pause, and 1 ms JFR CPU/native/allocation samples across all threads, cut into named families so every family can be attacked in parallel.

## Exact Real Recording Input

- **Pack:** ATM10-Core — **30 flagship mods** taken directly from Jon's installed `All the Mods 10 - ATM10` (`Create 6.0.10` + Flywheel/Ponder, `Mekanism 10.7.19` + Generators, `Applied Energistics 2 19.2.20` + GuideME, `Pipez`, `Functional Storage` + Titanium, `Sophisticated Storage/Backpacks/Core`, `Twilight Forest`, `Ars Nouveau` + GeckoLib/Curios/Patchouli, `Oh The Biomes We've Gone` + TerraBlender/Corgilib/Oh The Trees You'll Grow, `Mystical Agriculture` + Cucumber, `Sodium 0.8.13` + Sodium Extra, `ModernFix 5.28.0`, `FerriteCore`, `ImmediatelyFast`, `JEI` + mezz_config, `Jade`).
  - *(Note: full 494-mod ATM10 boots in ~150–180 s before world load, exceeding the 120 s shell wall; these 30 flagship ATM10 mods exercise every major modded subsystem — worldgen, biomes, dimensions, kinetics, pipes, storage, tech machines, Sodium meshing, shaders, JEI/Jade — and boot + enter the world in 39.9 s.)*
- **Loader / Game / JVM:** `neoforge-21.1.268`, Minecraft `1.21.1`, Microsoft OpenJDK `21.0.13.0.2+1-LTS` (`-Xms4G -Xmx6G -XX:+UseG1GC -XX:+DebugNonSafepoints`).
- **Hardware:** AMD Ryzen 9 3900X (12C/24T), NVIDIA GeForce RTX 3070, 64 GB RAM, Windows 11 x64 (`1280x720`, `renderDistance=12`, `simulationDistance=12`, VSync off, uncapped FPS, hidden window).
- **Live window:** **48.1 s** after world live (`bootMs = 39,942 ms`).
  - **Server:** **619 ticks** (`12.9 TPS` during initial modded worldgen + live play; mean **18.23 ms**, p50/p95 **38.73 ms**, p99 **144.91 ms**, max **346.55 ms**).
  - **Client:** **19,439 frames** (**403.8 FPS**; mean **2.44 ms**, p95 **3.59 ms**, p99 **8.71 ms**, max **13,391.42 ms** world-join stall).
  - **GC & Safepoints:** **21 GC pauses** (total **481.0 ms** = **1.00% of wall**, p99 **57.00 ms**, max **57.00 ms**) + **167 JVM safepoints** (**89.1 ms**).
  - **JFR Samples:** **34,212 active CPU+native samples** (`19,659` OS-blocked idle-wait samples in `WEPoll.wait` and `GetQueuedCompletionStatus0` separated transparently so active percentages reflect real execution).
- **Preserved truth recording:** [`fixtures/dropin-map/atm10-truth.json.gz`](../fixtures/dropin-map/atm10-truth.json.gz) (2.9 MB gzipped; raw 19.6 MB `.jfr` + `.jsonl` kept locally in `.runs/dropin-truth/out-core/`).

## Complete Time Breakdown by Named Family

Coverage: **99.99% active CPU/native** | **100.00% server thread** | **100.00% client render thread** | **98.05% sampled allocations** (gate: >= 95.0%).

| Family | Side | Active % | Server % | Est ms/tick | Client % | Est ms/frame | Worker % | Alloc % | Top Hotspot |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| `worldgen-chunks` | server | **70.67%** | 36.48% | 6.65 ms | 9.34% | 0.23 ms | 83.91% | 31.16% | `Aquifer$NoiseBasedAquifer.computeSubstance` |
| `render-draw` | client | **6.99%** | 0.10% | 0.02 ms | 44.46% | 1.08 ms | 1.98% | 5.15% | `org.lwjgl.system.JNI.invokePV` / `glDrawElements` |
| `entity-tick` | both | **5.85%** | 34.54% | 6.30 ms | 13.98% | 0.34 ms | 1.56% | 9.91% | `EntitySection.getEntities` / `LivingEntity` / `VoxelShape` |
| `world-io-nbt` | server | **3.60%** | 4.91% | 0.90 ms | 0.55% | 0.01 ms | 3.93% | 30.14% | `FileDispatcherImpl.pwrite0` / `ChunkSerializer` / NBT |
| `chunk-meshing` | client | **3.54%** | 0.00% | 0.00 ms | 6.22% | 0.15 ms | 3.52% | 0.48% | Sodium `BlockOcclusionCache.shouldDrawSide` / `ChunkBuilder` |
| `mod-loader-events` | both | **3.49%** | 8.58% | 1.56 ms | 13.96% | 0.34 ms | 1.35% | 8.39% | NeoForge EventBus / Mixin `CallbackInfoReturnable` / FerriteCore |
| `lighting` | both | **2.25%** | 1.35% | 0.25 ms | 1.85% | 0.05 ms | 2.41% | 1.96% | `SkyLightEngine.propagateIncrease` / `DataLayerStorageMap` |
| `fluid-random-tick` | server | **1.41%** | 11.89% | 2.17 ms | 0.31% | 0.01 ms | 0.47% | 3.37% | `FluidState.getType` / `ServerLevel.tickChunk` |
| `client-tick-input` | client | **0.94%** | 0.03% | 0.01 ms | 6.63% | 0.16 ms | 0.16% | 1.00% | `ClientChunkCache$Storage.getChunk` / particles / OpenAL |
| `net-protocol` | both | **0.51%** | 1.24% | 0.23 ms | 1.37% | 0.03 ms | 0.30% | 1.12% | `EntityDataAccessor.id` / Netty codec & compression |
| `jvm-runtime` | jvm | **0.46%** | 0.17% | 0.03 ms | 0.17% | 0.00 ms | 0.30% | 0.45% | HotSpot JIT / JFR / classloading |
| `block-entity-tick` | both | **0.24%** | 0.62% | 0.11 ms | 1.10% | 0.03 ms | 0.06% | 2.12% | `BlockEntity` tickers (grows dramatically in lived-in bases) |
| `gc-memory` | jvm | **0.04%** | 0.07% | 0.01 ms | 0.05% | 0.00 ms | 0.04% | 2.79% | 21 G1GC pauses (**481 ms** = **1.00% wall**, max **57 ms**) |
| `unclassified` | both | **0.01%** | 0.00% | 0.00 ms | 0.00% | 0.00 ms | 0.02% | 1.95% | — |

### Key Takeaways for Parallel Drop-In Attack

1. **Server tick (`18.23 ms` mean, `144.9 ms` p99) is dominated by four families (91.5% of server thread):**
   - `worldgen-chunks` (**36.5%**, 6.65 ms/tick) + **83.9% of all worker threads** (noise/aquifer/density/biome gen).
   - `entity-tick` (**34.5%**, 6.30 ms/tick) — entity iteration, collision/VoxelShape, AI/sensors.
   - `fluid-random-tick` (**11.9%**, 2.17 ms/tick) — chunk random ticks, fluid state ticks, neighbor updates.
   - `mod-loader-events` (**8.6%**, 1.56 ms/tick) + `world-io-nbt` (**4.9%**, 0.90 ms/tick, **30.1% of all heap allocations**!).
2. **Client frame (`2.44 ms` mean, `8.71 ms` p99) is dominated by five families (85.2% of render thread):**
   - `render-draw` (**44.5%**, 1.08 ms/frame) — GL draw calls, FBO binds, shader switches, entity/block-entity render dispatch.
   - `entity-tick` (**14.0%**, 0.34 ms/frame) + `mod-loader-events` (**14.0%**, 0.34 ms/frame).
   - `worldgen-chunks` (**9.3%**, 0.23 ms/frame) — client chunk section lookups & biome color queries.
   - `client-tick-input` (**6.6%**, 0.16 ms/frame) + `chunk-meshing` (**6.2%**, 0.15 ms/frame + worker mesh builders).
3. **Memory / GC pressure (61.3% of all sampled allocations) comes from just two families:**
   - `worldgen-chunks` (**31.2%** of allocations) and `world-io-nbt` (**30.1%** of allocations) — moving chunk gen and NBT/region serialization into Blood arenas cuts both CPU and GC pause spikes (57 ms max pause) simultaneously.

## Offline Replay & Family Measurement Commands (< 0.2 s from a clean checkout)

```sh
# Full map across all families (with >=95% coverage gate)
bun tools/dropin-map.ts --check-coverage

# Deep-dive measurement of any single named family
bun tools/dropin-map.ts --family worldgen-chunks
bun tools/dropin-map.ts --family render-draw
bun tools/dropin-map.ts --family entity-tick
bun tools/dropin-map.ts --family world-io-nbt
bun tools/dropin-map.ts --family chunk-meshing
bun tools/dropin-map.ts --family lighting
bun tools/dropin-map.ts --family gc-memory

# List all named families or emit JSON for automated scoring
bun tools/dropin-map.ts --list-families
bun tools/dropin-map.ts --json --family worldgen-chunks

# Unit & coverage invariant tests
bun test tools/lib/dropin-map.test.ts
```
