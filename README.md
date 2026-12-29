# MC Hyper

MC Hyper makes Minecraft: Java Edition run much faster with [Blood](https://github.com/anomalyco/blood): a drop-in for existing modpacks, a Blood server and a Blood client, copied from the real game's files.

> [!IMPORTANT]
> **Early work. No modpack or plugin server is playable yet.**

## Goals

- **Drop-in speed.** Put one thing into any existing modpack, client or server, any loader, any version, and it runs much faster because of Blood. Nothing else changes for the player. This is one of Jon's core ideas.
- **A Blood server.** Any mod, plugin, loader and version, and any client version can join it.
- **A Blood client.** Looks exactly like real Minecraft and beats Java on real FPS.
- Minecraft Modding Tools is the home of the mod-loader tooling. Client and server live in one MC Hyper repo.

And for all of it:

- Copied from the real game's files, never invented.
- All Blood, with no hidden C or Rust.
- Speed only counts when the comparison is fair.

## One engine, two doors for mods

Mods are Java. There is one Blood engine, and mods reach it two ways. Both are built now; neither is parked and neither waits on the other.

- **Door one, the drop-in.** The pack keeps real Java, so every mod keeps working. The drop-in swaps Minecraft's heavy systems for the Blood engine.
- **Door two, no Java at all.** The pack's Java is converted to native code once at install, mixins are woven beforehand, and the result is linked onto the same engine. **Early:** on a small Fabric pack the mods start inside the Blood server, their blocks and items are in its world, and a recorded player places, opens, uses and removes a Waystone. NeoForge packs start too. Minecraft's own classes stay behind as a temporary layer the mods attach to, and every score says how much ran there ([what works](door-two/README.md#what-works-and-what-is-missing)).

The step-by-step Java reader in `blood-jvm/` is a fallback only; no more speed work goes into it. It can run a small Fabric pack's own Mojang server; that is not door two, and it needs a JDK's class files.

## Score

A score is how much of everything the real game has, listed by a program from its own code, gives the answer the game's own function gives. The replayed recordings are only an alarm that a merge broke something: they cover a small part of the game, so a full one never means finished. Builders' own tests and notes are not a score. The queue that merges a change writes each number below from its own run of the scorer; nobody types one. It runs on GitHub's machines and is not independently audited.

- **Hyper MC drop-in:** [![drop-in score](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/Noisemaker111/mc-hyper/dropin-score/badge.json)](https://github.com/Noisemaker111/mc-hyper/blob/dropin-score/score.json), measured on trunk after every drop-in merge across five locked recorded sessions on a 66-mod ATM10 server ([`agent/session`](agent/session/README.md)): identical packets and saved records as plain Java (gate), Blood coverage, and whole-process CPU speed beside plain Java
- **Hyper MC server:** [![of everything 1.21.1 has, proven](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/Noisemaker111/mc-hyper/server-list/badge.json)](https://github.com/Noisemaker111/mc-hyper/blob/server-list/score.json), measured after every merge, with [every entry and why it is not proven](https://github.com/Noisemaker111/mc-hyper/blob/server-list/marks.tsv). [The list](truth-pack/server-numbers/README.md#the-most-there-is) includes world generation, trades, raids, advancements and statistics. [Group the gaps](docs/server-gaps.md) to see which comparisons are missing an answer. The alarm, a small part of the game replayed: [![recorded features matched](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/Noisemaker111/mc-hyper/score/badge.json)](https://github.com/Noisemaker111/mc-hyper/blob/score/README.md). The pack is [still too small](truth-pack/README.md#what-is-missing), and the last three families are [just recorded](truth-pack/README.md#what-is-in-it). A world of another release that already holds chests, mobs or players opens read-only, because those are not converted yet
- **Hyper MC door two:** 172 of 245 recorded features (`bun truth-pack/server/score.ts --door-two`, run whole on GitHub's machines, 2026-12-27, one run; 100 earlier that day, before the larger Fabric pack started). Rounds run alone the same day, a quick check of a part and not the score: NeoForge 113 of 160, the larger Fabric pack 72 of 101, the small one 15 of 16 ([door-two](door-two/README.md))
- **Hyper MC client:** [![recorded features matched](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/Noisemaker111/mc-client-hyper/score/badge.json)](https://github.com/Noisemaker111/mc-client-hyper/blob/score/README.md)

Builders' notes on what works and what is missing (not checked) are in [scoreboard.md](scoreboard.md).

## The repositories

| Repository | What it is |
| --- | --- |
| **[mc-hyper](https://github.com/Noisemaker111/mc-hyper)** (this one, branch `hyper-v1`) | The home of MC Hyper, client and server (public, MIT) |
| [mc-client-hyper](https://github.com/Noisemaker111/mc-client-hyper) | The pure-Blood client. It belongs in this repository and has not been moved yet |
| [minecraft-modding-tools](https://github.com/Noisemaker111/minecraft-modding-tools) | Minecraft Modding Tools (MMT): the home of the mod-loader tooling |

## Layout

| Path | Role |
| --- | --- |
| [`blood-client/`](blood-client/README.md) | The pure-Blood 1.21.1 3D client (integrated Singleplayer -> `blood-server`, Microsoft/Mojang OAuth2 device-code sign-in + online-mode encrypted handshake, full Survival/Creative containers & drag-split, complete 1.21.1 HUD & F3 overlay, 3D spatial audio, 4x anisotropic atlas mipmaps, and reproducible headless GPU benchmark `--gpu-bench --rd 12`) |
| [`blood-server/`](blood-server/README.md) | The 1.21.1 (protocol 767) server, including [mob selectors, brain registrations and entity lifecycle data](blood-server/oracle/README.md) with direct lookup in generated rows, villager jobs and gifts, raid waves, player progress and shared projectile impacts |
| [`truth-pack/`](truth-pack/README.md) | What stock Minecraft does, recorded, and the locked scorer |
| [`blood-jvm/`](blood-jvm/README.md) | Java class loader, interpreter (fallback only), x86-64 compiler for hot methods, garbage collector and JDK boundary |
| [`blood-mixin/`](blood-mixin/README.md) | Mixin, MixinExtras, access widener and access transformer weaver |
| [`blood-mod-aot/`](blood-mod-aot/README.md) | Compiles mod bytecode to cached native code |
| [`blood-anvil/`](blood-anvil/README.md) | `.mca` and NBT storage |
| [`blood-worldgen/`](blood-worldgen/README.md) | World generation from Mojang data |
| [`blood-overworld/`](blood-overworld/README.md) | The overworld exactly as 1.21.1 generates it: biomes, ground, surface, caves, ores, trees and plants, ice, coral, sculk, lush and dripstone caves, springs, lakes, geodes, dungeons, fossils, mineshafts, swamp huts, desert pyramids, jungle temples, buried treasure, igloos, shipwrecks, ocean ruins, ruined portals, villages, pillager outposts, ancient cities, trail ruins and trial chambers; strongholds, monuments and mansions next |
| [`blood-refract/`](blood-refract/README.md) | Other client versions on the same port |
| [`agent/`](agent/README.md) + [`blood-dropin/`](blood-dropin/README.md) | The drop-in: one jar for an existing Java modpack that hands hot spots to Blood. Five locked recorded sessions on a 66-mod ATM10 server pass 30 of 30 with identical packets and saved records as plain Java, beating plain Java on server-thread, start-up, and whole-process CPU ([published score](https://github.com/Noisemaker111/mc-hyper/blob/dropin-score/score.json), [`agent/session`](agent/session/README.md)); on normal threads with 20 players among 1,300 creatures the whole server process uses 1.43x to 1.96x less CPU; on the client three parts of a frame (1.6x to 21x) and Sodium's chunk meshing (2.3x) run in a real 30-mod client with 0 mismatches ([which](agent/README.md#on-the-client)), with client FPS not yet measured |
| `crates/`, `native/` | Stopped or reference only. Add no features here |

## Real 1:1 verification standard

Every benchmark, render, and [scoreboard](scoreboard.md) row must name the **exact real input artifact** it ran on—a real Vanilla 1.21.1 or Modded ATM10 `.mca` world, a real unmodified Mojang server/`client.jar`, or a real Fabric/NeoForge/Forge/Paper mod or plugin JAR—and state clearly whether the check proved **real stock-client / game parity** or only a **partial protocol-bot / component slice**.

- Never count synthetic toy mob/island microbenchmarks, static class scans, or headless wire handshakes as playable modpack support.
- Never rewrite mod gameplay by hand, never hand-code boxy imitation structure rooms, and never check copyrighted Mojang/mod assets into Git. Mod and plugin execution compiles or interprets the player's unmodified `.jar` files by content hash on load; structures come from real Mojang `.nbt` and Jigsaw templates.
- Always compare behavioral outputs against stock HotSpot Java on the same real world or JAR before claiming parity or speed.

## Player acceptance

Use the same launcher profile, unmodified mod/plugin JARs, and server folder a player already uses. Prove play on an isolated disposable copy and verify the original installation stays intact.

1. Point MC Hyper at an existing Vanilla, modded, or plugin server or client folder with unmodified `.jar` files. Preserve mods, plugins, configs, playerdata, and untouched `.mca` chunks. Fail explicitly on unsupported inputs before writing anything.
2. Verify both directions independently: the Blood client joining stock Minecraft, a stock unmodified Minecraft desktop client joining `mchyper-blood`, then the Blood client joining `mchyper-blood`. Exercise real block break/place, inventory/container state, and live updates across two clients.
3. Restart from the same world folder, reconnect, and verify block state, position, and inventory. Reopen a copy of the saved world in stock Minecraft to confirm bit-exact Anvil/NBT compatibility.
4. Measure startup, join time, steady-state MSPT (p50/p95), and peak RSS against stock Minecraft on the same real world, pack, and hardware.

The score above is what counts against these gates.

## Building and testing on Linux

Every pull request runs every test in the workspace and every tool's tests ([checks.yml](.github/workflows/checks.yml)); the queue merges what is green, then scores the server on trunk and tells a merge that lost a recorded feature ([queue.yml](.github/workflows/queue.yml)).

Heavy Blood (`v0.0.19`) builds and scrubbed tests run on a Linux build host. Run `blood test <pkg>` and `blood build <entry>` from the repository root so commands share the single `.blood` store instead of creating separate 200–700 MB per-package stores and re-running `check`. Always run type-checking, explicit-file lint, and scrubbed release tests before landing:

```sh
# Unified root Blood workspace (blood-anvil, blood-worldgen, blood-overworld, blood-server, blood-mixin, blood-mod-aot, blood-jvm)
blood check --all-errors
BLOOD_RT_SCRUB=1 blood test --release

# Build and run the live 1.21.1 Blood server on a disposable real .mca world copy
blood build mchyper_blood.main -o ./mchyper-blood
./mchyper-blood --host 127.0.0.1 --port 25565 --radius 2 --compress 256 --world /path/to/world
# Optional: add --refract-client-jar /path/to/1.21.1/client.jar to serve older clients' item packs on this port.

# Real .mca Anvil/NBT benchmark (Vanilla 1.21.1 & Modded ATM10 r.0.0.mca)
blood build anvil_bench.main -o ./bench-anvil
BLOOD_RT_SCRUB=1 BLOOD_THREADS=8 ./bench-anvil

# Standalone blood-jvm / blood-mod-aot / blood-mixin CLI checks
blood build blood-jvm/main.blood -o ./blood-jvm
./blood-jvm scan /path/to/mod.jar
```

Live protocol-bot verification scripts (partial wire/persistence checks, not stock desktop client proofs) run with Bun from the repository root:

```sh
bun tools/client-probe.ts --host 127.0.0.1 --port 25565 --mode play --protocol 767 --test-move
bun blood-server/test_world_persistence_live.ts
bun blood-server/test_multiplayer_live.ts
bun blood-server/test_phase3_live.ts
```

## Reference baseline: stock chunk generation

Measured on a quiet 8-vCPU cloud machine (AMD EPYC 7B12, 1,024 new chunks, seed `12345`, 3 interleaved rounds via `tools/chunks.ts`; full profiles in [PERF.md](PERF.md)):

| Server | 1,024 new chunks | CPU time | Peak memory | Start-up |
| --- | --- | --- | --- | --- |
| Vanilla 26.4 | 18.6–19.4 s | 103–106 s | 1.2–1.3 GB | 13 s |
| Calcite 26.4 beta 4 | 5.9–6.1 s | 25–27 s | 0.30 GB | 1.1 s |
| Vanilla 1.21.1 | 37.5–38.7 s | 167–170 s | 1.5–1.6 GB | 16–18 s |
| All the Mods 10 (8.7, 1.21.1) | 86–88 s | 290–293 s | 8.0–8.5 GB | 151–166 s |
| RLCraft (2.9.3, Forge 1.12.2)\* | 28–30 s | 54–56 s | 4.0–4.1 GB | 64–71 s |

\*RLCraft ran on the Linux build host using Forge's `/forge gen` (737–786 new chunks per round on the main thread; compare CPU time rather than wall time).
