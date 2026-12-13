# MC Hyper

Make modded Minecraft servers run lean: faster terrain generation, steadier ticks with players online, less memory. Drop it into the server you already run, modpack and all, and take it out the same way.

It is not ready for real servers yet. This page says what works, what we measured, and what comes next.

## Why not just use Calcite?

[Calcite](https://calcite.commonpowered.com) rewrote the vanilla server in Rust. We ran its own benchmark on our test box (Xeon E3-1270 v6, 3 interleaved rounds, 1,024 new chunks, seed 12345):

| server | 1,024 new chunks | CPU time | peak memory | start-up |
| --- | --- | --- | --- | --- |
| vanilla 26.4 | 18.4–21.5 s | 96–108 s | 1.1–1.3 GB | 10–11 s |
| Calcite 26.4 beta 4 | 5.6–6.2 s | 26–27 s | 0.29–0.33 GB | 1.1 s |
| vanilla 1.21.1 | 40–42 s | 166–172 s | 1.6–1.8 GB | 16 s |
| All the Mods 10 (8.7, 1.21.1) | 92–106 s | 283–303 s | 8.2–8.5 GB | 143–146 s |

Its claim (14.2 s vs 4.4 s on an i5-8500) holds: about 3.4× faster with a quarter of the CPU and memory. A modpack is where the pain is: ATM10 takes 16× as long as Calcite for the same terrain and 2.5 minutes to start. But Calcite runs vanilla 26.4 only. Mods are Java code written against the Java server's own classes, and Calcite has none of those, so a modpack like All the Mods 10 (468 server mods on NeoForge 1.21.1) can never run on it.

MC Hyper goes the other way: it stays inside the real Java server, so every mod keeps working, and swaps the server's hottest work for faster code that gives exactly the same results.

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
