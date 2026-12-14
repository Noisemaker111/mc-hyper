# MC Hyper

Make modded Minecraft servers run lean: faster terrain generation, steadier ticks with players online, less memory. Drop it into the server you already run, modpack and all, and take it out the same way.

It is not ready for real servers yet. This page says what works, what we measured, and what comes next.

## Why not just use Calcite?

[Calcite](https://calcite.commonpowered.com) rewrote the vanilla server in Rust. We ran its benchmark (1,024 new chunks, seed 12345, its batched `execute if loaded` checks) on a quiet 8-vCPU cloud machine (AMD EPYC 7B12), all five servers interleaved for 3 rounds in one job (`bun tools/chunks.ts`):

| server | 1,024 new chunks | CPU time | peak memory | start-up |
| --- | --- | --- | --- | --- |
| vanilla 26.4 | 18.6–19.4 s | 103–106 s | 1.2–1.3 GB | 13 s |
| Calcite 26.4 beta 4 | 5.9–6.1 s | 25–27 s | 0.30 GB | 1.1 s |
| vanilla 1.21.1 | 37.5–38.7 s | 167–170 s | 1.5–1.6 GB | 16–18 s |
| All the Mods 10 (8.7, 1.21.1) | 86–88 s | 290–293 s | 8.0–8.5 GB | 151–166 s |
| RLCraft (2.9.3, Forge 1.12.2)\* | 28–30 s | 54–56 s | 4.0–4.1 GB | 64–71 s |

\*RLCraft ran on the busier dev-box (its vanilla 1.21.1 control there took 44.6 s, about 17% slower than above), and 1.12 has no `forceload`, so it is timed with Forge's own `/forge gen` over the same 32 × 32 area, which generated 737–786 new chunks per round on the main thread. Compare its CPU time, not its wall time, with the rows above.

Calcite's own script on our Xeon E3-1270 v6 test box gave the same ratio (vanilla 18.4–19.7 s, Calcite 5.6–6.2 s).

Its claim (14.2 s vs 4.4 s on an i5-8500) holds: about 3.4× faster with a quarter of the CPU and memory. A modpack is where the pain is: ATM10 takes 16× as long as Calcite for the same terrain and 2.5 minutes to start. But Calcite runs vanilla 26.4 only, and no bridge could fix that. Mods are Java code that calls the Java server's own classes and rewrites their method bodies while the server loads. In All the Mods 10 (468 server mods on NeoForge 1.21.1), 253 mods ship Mixin patches, 217 of them for the server: 2,368 server-side patch classes that rewrite 673 of Minecraft's own classes (Entity by 48 mods, LivingEntity 45, ServerLevel 24, and 110 terrain classes, NoiseChunk by 5). Another 238 mods use access transformers to reach private fields, and 12 ship raw bytecode coremods. Calcite has none of those classes for them to call or patch, and a JVM bolted onto it would have to keep every block and entity in sync across a language boundary on each of the billions of calls mods make. That is the Java server again, only slower.

MC Hyper goes the other way: it stays inside the real Java server, so every mod keeps working, and swaps the server's hottest work for bare-bones code (flat arrays instead of object graphs, one compiled method instead of a tree of interface calls, AVX2 kernels in a small native library) that gives exactly the same results. It rewrites the bytecode the server is actually running, after every mod's patches are applied, and leaves any method alone whose shape it does not recognise, so a mod that patches the same spot keeps its behaviour.

## How it works

- A Java agent (`-javaagent:mc-hyper.jar`) looks at the server's code as it loads and finds the hot paths by their shape (what they call, which JDK and library APIs they use), not by class names, so it works on any version and loader and fails closed: if it is unsure, it leaves the code alone.
- Hot work runs in a native Rust library over whole batches per tick, with SIMD where it pays and libdeflate for compression, in Java's exact order of operations so results are bit-for-bit the same.
- Every patch must pass the parity oracle: the same seeded course run on the stock and patched server, comparing every entity and block.

## What it does today

| on | change | measured |
| --- | --- | --- |
| vanilla 1.21.1, 80 players, 5,900 entities | entity tracking between ticks | 318 → 100 ms per tick of main-thread work, chunks reaching players ~2×, 0 differences in 3,828 full stock re-checks |
| any server | packet compression ≥ 2 KiB through libdeflate | 2.1× compress, 3.1× decompress, byte-identical |

The agent loads on Forge 1.12.2, Forge 1.20.1 with 31 mods, Fabric 1.21 and vanilla 1.21.1. NeoForge and ATM10 are next (see `STATE.md`).

## Measuring a server

On the Linux test box:

```sh
bun tools/chunks.ts --server vanilla:1.21.1 --server pack:~/.mmt/packs/atm10-8.7/server --rounds 2
bun tools/chunks.ts --server calcite:~/Projects/calcite/.bin/calcite-26.4-beta-4-linux-x86_64 --server vanilla:26.4
```

`chunks.ts` runs any vanilla version, a Calcite binary, or an installed modpack server (its own JVM flags and loader, as its start script does) through Calcite's chunk test and writes one JSONL row per run to `results/`. `tools/bench.ts` adds protocol bots, mobs and profiles. Numbers and methods: `PERF.md`.

## Status and plan

`STATE.md` has the staged plan: ATM10 baselines, bots on NeoForge, the agent on ATM10, terrain generation, then the one-file install.
