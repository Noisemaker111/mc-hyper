# MC Hyper

Keep the launcher, unmodified mod JARs, and world you already use. The goal is to swap in a zero-JVM runtime, join a friend, build and run modded contraptions together, and find the world intact if either of you reopens it in stock Minecraft.

**Active primary stack: pure Blood (`v0.0.19`) on `hyper-v1`.** Both the earlier Rust server (`crates/`) and the Horizon Rust client fork are **stopped and reference-only**—do not add features to Rust crates; inspect them only as protocol, bytecode, or parity reference.

**Experimental — far from done on multi-version modpacks.** The long-term goal is any unmodified Java Edition mod, modpack, and Minecraft version (`1.7.10`–`26.x`) across `Fabric`, `NeoForge`, `Forge`, `Quilt`, and `Paper`, running drop-in with zero JVM on our pure-Blood server (`mc-hyper`) and pure-Blood client (`mc-client-hyper/blood-client/`), backed by MMT (`modding-accelerator`). Today, real `.mca` world loading/saving (`blood-anvil/`), a live 1.21.1 TCP multiplayer server (`blood-server/`), and unmodified MC 26.3 / Fabric / NeoForge JAR class loading and bytecode execution (`blood-jvm/`) work independently on real files, while full unmodified modpack gameplay (e.g. ATM10 end-to-end with a real stock desktop client) is not yet wired. Always use disposable copies of packs and saves.

## One workspace, three repositories

| Checkout | Status & responsibility | Starting point |
| --- | --- | --- |
| `mc-hyper` on `hyper-v1` | **Active (pure Blood `v0.0.19`).** World storage/NBT, 1.21.1 TCP server, zero-JVM `.jar`/`.class` loader & bytecode interpreter, and per-mod-hash AOT compiler | [blood-anvil/](blood-anvil/README.md), [blood-server/](blood-server/README.md), [blood-jvm/](blood-jvm/README.md), `workspace.blood` |
| `mc-client-hyper` on `main` | **Active (pure Blood `v0.0.19` + thin `wgpu-native` C shim).** Standalone 3D Minecraft 1.21.1 voxel client (`blood-client/`). Upstream Horizon Rust fork (`crates/`) is **stopped / retired** | `mc-client-hyper/blood-client/README.md` |
| `modding-accelerator` on `main` | **Active.** Version and loader knowledge, Java reference oracle, and compatibility checks | [Minecraft Modding Tools](https://github.com/Noisemaker111/minecraft-modding-tools) |

## Active pure-Blood layout

| Path | Role | Current verified scope |
| --- | --- | --- |
| `blood-anvil/` | Pure-Blood Anvil `.mca` + full binary NBT (`NbtRoot`, flat `NbtArena`, zero-copy SIMD `NbtTape`) + 1.21.1 chunk codec | Bit-for-bit verified on real Vanilla 1.21.1 and Modded ATM10 `r.0.0.mca` regions (1,024 chunks, 24,576 sections each; `9.54 ms` ATM10 8T / `3.24 GB/s` `mca_tape`) |
| `blood-server/` | Unified `mchyper-blood` 1.21.1 (protocol 767) TCP multiplayer server (`mc-world`, `mc-tick`, `mc-proto`, `app`) | Boots real Vanilla 1.21.1 `r.0.0.mca` (`--world`), streams chunks across regions, atomic `.mca` saves, DPOR-verified region locks, live 3D multiplayer with `blood-client/` and protocol-bot probes; **stock desktop client parity still open** |
| `blood-jvm/` | Pure-Blood JVMS §4 `.jar`/`.class` loader, recursive Jar-in-Jar (`META-INF/jars/*.jar`), automatic `<clinit>` chains, `invokedynamic` (`LambdaMetafactory`, `StringConcatFactory`), and bytecode interpreter | Executes unmodified MC 26.3 server classes (`BlockPos`, `ChunkPos`, `Mth`, `SectionPos`) bit-for-bit vs HotSpot JDK 25 and scans real Fabric/NeoForge mod JARs with zero JVM |
| `blood-mod-aot/` | **In-flight AOT layer (built on `blood-jvm/`).** Per-mod-hash AOT compiler lowering unmodified Java mod `.jar` bytecode into cached native Blood code on load | Zero manual mod rewrites and zero copyrighted redistribution—contrasts directly with Marrow's manual Blood-port approach; not yet landed on trunk |

### Stopped / reference-only directories

- `crates/` (`mchyper-server`, `mchyper-jvmrt`, `mchyper-aot`, `mchyper-world`, `mchyper-proto`, `mchyper-mmt`, `mchyper-ir`, `mchyper-core`) — **stopped Rust server rewrite.** Do not add features here; consult only as protocol, bytecode, or parity reference.
- `blood-spikes/` and `blood-mc-proto/` — completed prototype spikes already folded into `blood-server/` and `blood-anvil/`.
- `agent/` and `native/` — archived Java `-javaagent` and JNI baselines kept for reference and stock benchmark comparisons (`docs/HISTORY.md`, `PERF.md`).

## Real 1:1 verification standard

Every benchmark, render, and [scoreboard](scoreboard.md) row must name the **exact real input artifact** it ran on—a real Vanilla 1.21.1 or Modded ATM10 `.mca` world, a real unmodified Mojang `client.jar` or server JAR, or a real Fabric/NeoForge mod JAR—and state clearly whether the check proved **real stock-client / game parity** or only a **partial protocol-bot / component slice**.

- Never count synthetic toy mob/island microbenchmarks, static class scans, or headless wire handshakes as playable modpack support.
- Never rewrite mod gameplay by hand or check copyrighted Mojang/mod assets into Git. Mod execution compiles or interprets the player's unmodified `.jar` files by content hash on load.
- Always compare behavioral outputs against stock HotSpot Java on the same real world or JAR before claiming parity or speed.

## Player acceptance

Use the same launcher profile, unmodified mod JARs, and server folder a player already uses. Prove play on an isolated disposable copy and verify the original installation stays intact.

1. Start from an existing Vanilla or modded world folder and unmodified `.jar` files. Preserve mods, configs, playerdata, and untouched `.mca` chunks. Fail explicitly on unsupported inputs before writing anything.
2. Verify both directions independently: `blood-client/` joining stock Minecraft and a stock unmodified Minecraft desktop client joining `mchyper-blood`, then `blood-client/` joining `mchyper-blood`. Exercise real block break/place, inventory/container state, and live updates across two clients.
3. Restart from the same world folder, reconnect, and verify block state, position, and inventory. Reopen a copy of the saved world in stock Minecraft to confirm bit-exact Anvil/NBT compatibility.
4. Measure startup, join time, steady-state MSPT (p50/p95), and peak RSS against stock Minecraft on the same real world, pack, and hardware.

The [scoreboard](scoreboard.md) tracks real progress against these gates.

## Building and testing on `dev-box`

Blood (`v0.0.19`) builds and tests run on Linux (`dev-box`). Always run type-checking, lint, and scrubbed release tests before landing:

```sh
# Unified root Blood workspace (blood-anvil/ + blood-server/)
blood check --all-errors
blood lint blood-anvil/*.blood blood-anvil/bench/*.blood blood-server/mc-world/*.blood blood-server/mc-tick/*.blood blood-server/mc-proto/*.blood blood-server/app/*.blood
BLOOD_RT_SCRUB=1 blood test --release

# Build and run the live 1.21.1 Blood server on a disposable real .mca world copy
blood build mchyper_blood.main -o ./mchyper-blood
./mchyper-blood --host 127.0.0.1 --port 25565 --radius 2 --compress 256 --world /path/to/world

# Real .mca Anvil/NBT benchmark (Vanilla 1.21.1 & Modded ATM10 r.0.0.mca)
blood build anvil_bench.main -o ./bench-anvil
BLOOD_RT_SCRUB=1 BLOOD_THREADS=8 ./bench-anvil

# Standalone blood-jvm package (unmodified Mojang/mod JAR loader & interpreter)
cd blood-jvm
blood check --all-errors
blood lint classfile.blood jar.blood interp.blood shims.blood main.blood jvm_tests.blood
BLOOD_RT_SCRUB=1 blood test --release
blood build -o ./blood-jvm
./blood-jvm mc-proof /path/to/minecraft-extracted_server.jar /path/to/minecraft-server.jar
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
