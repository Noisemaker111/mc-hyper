# MC Hyper

MC Hyper is a Minecraft: Java Edition **server** written in [Blood](https://github.com/anomalyco/blood). The goal is to drop it onto an existing Vanilla, modded or plugin server folder, run the same unmodified JARs, configs and worlds faster with no JVM, and leave the world readable by stock Minecraft.

> [!IMPORTANT]
> **Early work. No modpack or plugin server is playable yet, and nobody has played it through a graphical Minecraft client.**

## The repositories

| Repository | What it is |
| --- | --- |
| **[mc-hyper](https://github.com/Noisemaker111/mc-hyper)** (this one, branch `hyper-v1`) | The server, and the Java runtime in Blood (`blood-jvm/`) that the client also uses (public, MIT) |
| [mc-client-hyper](https://github.com/Noisemaker111/mc-client-hyper) | The client: runs the unmodified `client.jar` on the same runtime |
| [minecraft-modding-tools](https://github.com/Noisemaker111/minecraft-modding-tools) | Minecraft Modding Tools (MMT): a tool for mod authors and pack owners, and the shared version knowledge and Java comparison suite |

## Where it stands (2026-12-24)

Live progress and every open gap are in **[scoreboard.md](scoreboard.md)**, the one file to update.

| For a player | State |
| --- | --- |
| **Works with a stock client** | On screen: an unmodified 1.21.1 client on Java 21 joined and drew the world (2026-12-25, one short session, no play; before real lighting). A headless client built from the 1.21.1 game's own network and world classes plays everyday survival, goes to the Nether and the End, wears armour, uses a lectern, shoots a bow and throws and drinks potions, plays alongside a second client, survives a server restart, and stock's server reopens the saved world; lighting matches stock section for section; a server folder's new ground gets villages from its own jar's templates, which stock reopens block for block ([how](blood-server/README.md#stock-code-client)) |
| **Works in headless tests only** | A NeoForge 1.21.1 server with up to 43 of ATM10's mod jars on `blood-jvm`: starts in 4 to 14 minutes, ticks at 20 TPS idle and stops cleanly; a protocol bot stays joined up to 16 mods and times out at 43; Serving and saving a Vanilla 1.21.1 world (stock server reads the players back); containers, crafting, anvil, enchanting, brewing, books and cartography compared with stock; releases 1.8.9 to 26.4.1 joining one port as bots, trading with villagers ([blood-refract](blood-refract/README.md)); the published Vault plugin enabling and answering `vault-info` like Paper, LuckPerms enabling, answering group commands and deciding which commands a player may run; and Chunky pre-generating chunks; 31 of the 80 most downloaded Paper plugins enabling cleanly. The unmodified 1.21.1 `server.jar` on `blood-jvm` opens its port and starts loading its world, but has never printed `Done` or answered a ping |
| **Not working or not built** | A full modpack (ATM10 cut to 43 mod jars ticks in a headless run; all 468 mods get as far as mod construction and registration, not a world; no Fabric or Forge pack reaches a server tick); JDK calls that answer differently from Java ([3 of about 3,300 compared](docs/jdk-diff.md)), most plugin events and API (login, chat, command, block, interact, move, teleport, inventory click, player damage, death and respawn events work, as do plugin scoreboards; plugin menus, titles and sounds reach the player and items move in and out of menus, except ones with lore or custom model data; plugins see no mobs or their events; WorldEdit edits only with its unsupported-version line set in its config), villagers and other mobs in generated structures, terrain and structure places that match stock's, stock-client parity, any gameplay speed comparison |

## Layout

| Path | Role |
| --- | --- |
| [`blood-server/`](blood-server/README.md) | The 1.21.1 (protocol 767) server |
| [`blood-jvm/`](blood-jvm/README.md) | Java class loader, interpreter, x86-64 compiler for hot methods (values kept in registers, with a one-template-per-instruction fallback) and the calls between them, garbage collector and JDK boundary, shared with the client |
| [`blood-mixin/`](blood-mixin/README.md) | Mixin, MixinExtras, access widener and access transformer weaver |
| [`blood-mod-aot/`](blood-mod-aot/README.md) | Compiles mod bytecode to cached native code |
| [`blood-anvil/`](blood-anvil/README.md) | `.mca` and NBT storage |
| [`blood-worldgen/`](blood-worldgen/README.md) | World generation from Mojang data |
| [`blood-refract/`](blood-refract/README.md) | Other client versions on the same port |
| `crates/`, `agent/`, `native/`, `blood-spikes/`, `blood-mc-proto/` | Stopped or reference only. Add no features here |

## Real 1:1 verification standard

Every benchmark, render, and [scoreboard](scoreboard.md) row must name the **exact real input artifact** it ran on—a real Vanilla 1.21.1 or Modded ATM10 `.mca` world, a real unmodified Mojang server/`client.jar`, or a real Fabric/NeoForge/Forge/Paper mod or plugin JAR—and state clearly whether the check proved **real stock-client / game parity** or only a **partial protocol-bot / component slice**.

- Never count synthetic toy mob/island microbenchmarks, static class scans, or headless wire handshakes as playable modpack support.
- Never rewrite mod gameplay by hand, never hand-code boxy imitation structure rooms, and never check copyrighted Mojang/mod assets into Git. Mod and plugin execution compiles or interprets the player's unmodified `.jar` files by content hash on load; structures come from real Mojang `.nbt` and Jigsaw templates.
- Always compare behavioral outputs against stock HotSpot Java on the same real world or JAR before claiming parity or speed.

## Player acceptance

Use the same launcher profile, unmodified mod/plugin JARs, and server folder a player already uses. Prove play on an isolated disposable copy and verify the original installation stays intact.

1. Point MC Hyper (`--pack` / drop-in server folder) at an existing Vanilla, modded, or plugin server folder and unmodified `.jar` files. Preserve mods, plugins, configs, playerdata, and untouched `.mca` chunks. Fail explicitly on unsupported inputs before writing anything.
2. Verify both directions independently: `blood-client-runtime/` joining stock Minecraft and a stock unmodified Minecraft desktop client joining `mchyper-blood`, then `blood-client-runtime/` joining `mchyper-blood`. Exercise real block break/place, inventory/container state, and live updates across two clients.
3. Restart from the same world folder, reconnect, and verify block state, position, and inventory. Reopen a copy of the saved world in stock Minecraft to confirm bit-exact Anvil/NBT compatibility.
4. Measure startup, join time, steady-state MSPT (p50/p95), and peak RSS against stock Minecraft on the same real world, pack, and hardware.

The [scoreboard](scoreboard.md) tracks real progress against these gates.

## Building and testing on Linux

`door` invokes `blood test` directly on changed Blood paths. Refract has its own fast wire and registry suite. The Blood JVM gate runs its classfile and archive tests; the full type and ownership check, JVM suite, and server protocol suite run after landing because cold interpreter compilation can exceed the pre-landing budget. There, one `blood test` from `blood-server/mc-proto` runs the JVM and protocol tests together: those are the only tests that depend on the VM. The server entry and session paths also run targeted native integration tests after landing.

Heavy Blood (`v0.0.19`) builds and scrubbed tests run on a Linux build host. Always run type-checking, explicit-file lint, and scrubbed release tests before landing:

```sh
# Unified root Blood workspace (blood-anvil, blood-worldgen, blood-server, blood-mixin, blood-mod-aot, blood-jvm)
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
