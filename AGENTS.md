# MC Hyper

A drop-in accelerator for Minecraft servers: `-javaagent:mc-hyper.jar` plus a native Rust library (`libmchyper.so`). It must work on any Minecraft version and loader (Vanilla, Fabric, Forge, NeoForge, Paper) without hardcoded names for one version, and it must never change gameplay. Where the project stands and what runs now: `STATE.md`. Numbers, hardware floors and every experiment: `PERF.md`.

## Layout

| path | what |
| --- | --- |
| `agent/` | Java agent: finds hot server code by structure at startup, patches only what it verified, otherwise does nothing |
| `native/*` | Rust crates (Cargo workspace root is `Cargo.toml`): SIMD kernels, compression, JNI/FFM bridge, io_uring networking |
| `tools/` | Bun + TypeScript: `bench.ts` (stock vs accelerated servers), bot swarm, parity oracle, server fetch/launch |
| `.runs/` | ignored scratch: server jars, worlds, logs, results of one run |

## Rules, and why

- Parity beats speed. A patch that changes any observable result (world, entities, packets, mod behaviour) is a bug even if it is faster, so every speed claim in `PERF.md` comes with the parity oracle's verdict for the same run.
- Get close to the hardware where it buys big wins (Jon, 2026-12-10: "get barebones to the hardware so huge improvements is possible"). Porting Java to ordinary Rust gains little; the order-of-magnitude wins come from data laid out for the CPU (aligned structure-of-arrays that stays in cache, branchless, no allocations in the hot path), explicit SIMD where the compiler doesn't vectorise, raw `io_uring` instead of a syscall per packet, and libdeflate. Each kernel reports its number against the Xeon's own floor (ARK's bar on this CPU: 100k ray-box checks in 36 µs). These are the tools, not a checklist: use whichever closes the measured gap. The Java side hands whole off-heap arrays to native once per tick, never one call per entity. Parity still wins: Minecraft's boxes are `double` (4 lanes per AVX2 op), and FMA rounds differently from Java's separate multiply and add, so FMA and 8-wide `float` run only in conservative prefilters whose survivors are confirmed with Java's exact operation order.
- No version or mod names in patch logic. The whole point is that the next version and the next modpack work for free; anything matched by name breaks on the next release. Discovery is structural (call graphs, bytecode shapes, JDK and library APIs that every version uses) and fails closed: unsure means unpatched.
- Measure stock first, then change one thing. Every claim is an A/B against the same unmodified server, interleaved on this box, with the run's JSONL committed under `results/`.
- This box runs live ARK servers for real players. Never touch `/srv/ark`, `/srv/asa`, their services or ports (7777–7799, 7877–7878, 8080, 8790, 27015–27035, 27115, 27120). Minecraft test servers use ports 25565–26999, run inside a cgroup scope (`systemd-run --user --scope`) sized within the pool allowance `compute status` shows for the VPS, and are stopped by the tool that started them, also on failure.
- Downloaded game jars, mods and worlds live in `.runs/` or `~/.mmt`, never in git. No real player data in fixtures.
- `perf` is blocked on this box (`perf_event_paranoid=4`, no sudo): profile JVMs with async-profiler in `itimer` mode or JFR.
- Sibling repo `~/Projects/modding-accelerator` (`mmt`) already fetches JDKs (`~/.mmt/jdks`: Temurin 17/21/25), game jars and modpacks, starts real servers with a bot (`server-check`, `pack-check`) and records seeded world fingerprints (`fingerprint`). Reuse it before writing a new fetcher or launcher.
