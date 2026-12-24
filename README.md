# MC Hyper

**North-Star Goal:** Run **any mod, any plugin, any version, and any mod loader** — `NeoForge`, `Fabric`, `Forge`, `Quilt`, `Paper`/`Spigot`/`Bukkit` plugins, and `Vanilla` (e.g. ATM10, Forge 1.20.1, Vanilla 1.21.1, 26.x, 1.12.2, 1.7.10) — **super fast and rewritten/compiled in pure Blood (`v0.0.19`)** with zero JVM.

- **Drop-in onto any existing Minecraft server:** point MC Hyper at an existing server or modpack directory (`--pack` / drop-in launcher), keep the unmodified JARs, plugins, configs, and world saves you already have, and run it faster in Blood without hand-rewriting every mod—leaving the world intact if you reopen it in stock Minecraft.
- **Derive, never invent ("Make THAT Blood"):** real game, mod, and plugin bytecode runs through `blood-mixin/` + `blood-mod-aot/` + `blood-jvm/` (zero-JVM weaving, content-addressed AOT compilation to native Blood, and bytecode execution), and real Mojang `.nbt` structures and Jigsaw templates drive `blood-worldgen/`.

### Goal vs. Current Status

- **Active primary stack: pure Blood (`v0.0.19`) on `hyper-v1`.** The legacy Rust server (`crates/`) and Horizon Rust client fork are **stopped and reference-only**—do not add features to Rust crates; inspect them only as protocol, bytecode, or parity reference.
- **What exists on `hyper-v1` today:** the core zero-JVM compiler, weaver, and runtime pieces (`blood-mixin/`, `blood-mod-aot/`, `blood-jvm/`), bit-exact Anvil/NBT storage (`blood-anvil/`), real Mojang `.nbt`/Jigsaw worldgen (`blood-worldgen/`), and a live 1.21.1 TCP server (`blood-server/`) are all landed and individually verified on real JARs and `.mca` worlds.
- **What does NOT work yet:** the version-agnostic `--pack` bootstrap across ATM10, Vanilla, Forge, Fabric, Quilt, and Paper/Spigot/Bukkit is actively being built. **Real full modpack servers (such as ATM10 or Forge 1.20.1 packs) do not yet boot end-to-end to playable multiplayer**, and full stock-client drop-in play across versions/loaders/plugins is not yet wired. Always use disposable copies of packs and saves.

## One workspace, three repositories

| Checkout | Status & responsibility | Starting point |
| --- | --- | --- |
| `mc-hyper` on `hyper-v1` | **Active (pure Blood `v0.0.19`).** Zero-JVM Minecraft server: Anvil/NBT, real `.nbt`/Jigsaw worldgen, 1.21.1 TCP server, Mixin bytecode weaver, per-mod/pack-hash AOT compiler, and JVMS §4 loader/runtime | `workspace.blood`, [blood-anvil/](blood-anvil/README.md), [blood-worldgen/](blood-worldgen/README.md), [blood-server/](blood-server/README.md), [blood-mixin/](blood-mixin/README.md), [blood-mod-aot/](blood-mod-aot/README.md), [blood-jvm/](blood-jvm/README.md) |
| `mc-client-hyper` on `main` | **Active (pure Blood `v0.0.19` + thin `wgpu-native` C shim).** Runs the unmodified `client.jar` and mod bytecode in Blood (`blood-client-runtime/`); still bootstrapping, real clients do not play end-to-end yet. The hand-written `blood-client/` prototype is **frozen legacy**; the upstream Horizon Rust fork (`crates/`) is **stopped / retired** | `mc-client-hyper/blood-client-runtime/README.md` |
| `modding-accelerator` on `main` | **Active.** Shared oracle hub for server and client: version and loader knowledge, Java reference oracle, and compatibility checks | [Minecraft Modding Tools](https://github.com/Noisemaker111/minecraft-modding-tools) |

## Active pure-Blood layout

The core Blood components are landed on `hyper-v1` and listed in [`workspace.blood`](workspace.blood):

| Path | Role | Landed status & open gap |
| --- | --- | --- |
| [`blood-anvil/`](blood-anvil/README.md) | Pure-Blood Anvil `.mca` + full binary NBT (`NbtRoot`, flat `NbtArena`, zero-copy SIMD `NbtTape`) + 1.21.1 chunk codec | **Landed.** Bit-for-bit verified on real Vanilla 1.21.1 and Modded ATM10 `r.0.0.mca` regions (1,024 chunks, 24,576 sections each; `9.54 ms` ATM10 8T / `3.24 GB/s` `mca_tape`). Pre-1.21 chunk schemas (`1.20.1`, `1.12.2`, etc.) still open |
| [`blood-worldgen/`](blood-worldgen/README.md) | Pure-Blood 3-dimension (Overworld, Nether, End) worldgen loading real Mojang 1.21.1 `.nbt` structures and `template_pool/*.json` Jigsaw templates from the real server JAR | **Landed.** Deterministic multi-threaded `.mca` generation, 26,684-state codec, real `.nbt`/Jigsaw assembly, authentic End Island terrain, and zero-seam disk lighting audit. Multi-version worldgen data pipelines still open |
| [`blood-server/`](blood-server/README.md) | Unified `mchyper-blood` 1.21.1 (protocol 767) TCP multiplayer server (`mc-world`, `mc-tick`, `mc-proto`, `app`) | **Landed.** Boots real Vanilla 1.21.1 `.mca` worlds (`--world`), atomic `.mca` saves, DPOR-verified region locks, live 3D multiplayer exercised with the now-frozen `blood-client/` prototype and protocol probes. [Drops into an existing server folder](blood-server/README.md#drop-into-an-existing-server-folder) (`--pack`) loads and saves vanilla playerdata, and runs plugin bytecode on `blood-jvm`. **Some tiny published plugins enable but no published plugin command works yet; stock desktop client parity and full modpack play still open** |
| [`blood-mixin/`](blood-mixin/README.md) | Pure-Blood JVMS §4 classfile writer + SpongePowered `@Mixin` / MixinExtras / refmap / AW / AT weaver + tolerant JAR reader | **Landed.** Loads 468/468 ATM10 JARs, weaves Sodium+Nvidium (383/383 `javap -v`) and ATM10 (1,083/1,083 `javap -v`), and passes `java -Xverify:all` on Phase 2/3 MixinExtras suites. Remaining edge `@At`/redirect targets open |
| [`blood-mod-aot/`](blood-mod-aot/README.md) | Content-addressed per-mod & composite-modpack-hash `weave-and-aot` compiler lowering unmodified Java bytecode into cached native Blood `.so` libraries | **Landed.** Lowers real unmodified Fabric/NeoForge/MC 26.3 JARs (including `try/catch` and `synchronized`) into cached native Blood code with zero manual mod rewrites. Live modpack server execution coverage still open |
| [`blood-jvm/`](blood-jvm/README.md) | Pure-Blood JVMS §4 `.jar`/`.class` loader, recursive Jar-in-Jar (`META-INF/jars/*.jar`), `<clinit>`, `invokedynamic`, bytecode interpreter, and live `dlopen`/`VmHostCtx` hybrid AOT runtime | **Landed.** Scans 468/468 ATM10 JARs and executes unmodified MC 26.3 + woven MixinExtras/stream/reflect bytecode bit-for-bit vs HotSpot JDK 25. Broad JDK/loader/plugin native boundary coverage and full modpack boot still open |

| [`blood-refract/`](blood-refract/README.md) | Embedded version translator with optional standalone TCP proxy | **Headless verified on MC Hyper.** 1.8.9, 1.12.2, 1.16.5, 1.18.2, 1.19.4, 1.20.1, 1.20.2, 1.20.4, 1.20.6, 1.21.1, 1.21.3 and 1.21.4 share the normal server port and receive the full 1.21.1 item registry. Packet-family and gameplay coverage are partial. |

### Stopped / reference-only directories

- `crates/` (`mchyper-server`, `mchyper-jvmrt`, `mchyper-aot`, `mchyper-world`, `mchyper-proto`, `mchyper-mmt`, `mchyper-ir`, `mchyper-core`) — **stopped Rust server rewrite.** Do not add features here; consult only as protocol, bytecode, or parity reference.
- `blood-spikes/` and `blood-mc-proto/` — completed prototype spikes already folded into `blood-server/` and `blood-anvil/`.
- `agent/` and `native/` — archived Java `-javaagent` and JNI baselines kept for reference and stock benchmark comparisons (`docs/HISTORY.md`, `PERF.md`).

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

## Building and testing on `dev-box`

`door` invokes `blood test` directly on changed Blood paths. Refract has its own fast wire and registry suite. The Blood JVM gate runs its classfile and archive tests; the full type and ownership check, JVM suite, and server protocol suite run after landing because cold interpreter compilation can exceed the pre-landing budget. The server entry and session paths also run targeted native integration tests after landing.

Heavy Blood (`v0.0.19`) builds and scrubbed tests run on Linux (`dev-box`, `ssh t3`). Always run type-checking, explicit-file lint, and scrubbed release tests before landing:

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

\*RLCraft ran on `dev-box` using Forge's `/forge gen` (737–786 new chunks per round on the main thread; compare CPU time rather than wall time).
