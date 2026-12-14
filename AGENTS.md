# MC Hyper

A drop-in accelerator for Minecraft servers, modpacks first: `-javaagent:mc-hyper.jar` plus a native Rust library (`libmchyper.so`). The bar is Calcite (a Rust rewrite of vanilla that generates terrain ~3.4× faster on our box) brought to the servers people run, like All the Mods 10 on NeoForge. It must work on any Minecraft version and loader (Vanilla, Fabric, Forge, NeoForge, Paper) without hardcoded names for one version, and it must never change gameplay.

Read first: `NORTH_STAR.md` (the goal and its floor), `STATE.md` (where things stand, the staged plan, open questions), `PERF.md` (every number, hardware floors, experiments). `README.md` is the outside view.

## Layout

| path | what |
| --- | --- |
| `agent/` | Java agent: finds hot server code by structure at startup, patches only what it verified, otherwise does nothing |
| `native/*` | Rust crates (Cargo workspace root is `Cargo.toml`): SIMD kernels, compression, JNI/FFM bridge, io_uring networking |
| `tools/bench.ts` | stock vs accelerated servers with protocol bots (Idle / Load / Super-Heavy / Farm), profiles, A/B |
| `tools/chunks.ts` | terrain generation the way Calcite measures it: `--server vanilla:<mc>`, `calcite:<binary>`, `pack:<server folder>` |
| `tools/oracle.ts` | parity gate: stock vs patched world, entities and blocks on a sealed course |
| `tools/netbench.ts`, `native/mchyper-net` | Minecraft-shaped network traffic through epoll and io_uring loops |
| `results/` | one JSONL per run, committed; PERF.md links each claim to its file |
| `.runs/` | ignored scratch: server jars, worlds, logs of one run |

## Commands (run on dev-box, `ssh t3`, checkout `~/Projects/mc-hyper`)

Every tool checks the machine before it takes the lease or downloads anything and lists what is missing with its fix (exit 2). Each run writes `.runs/logs/<tool>-<id>/run.log` and `status.json` (exit 0 ok, 1 failed, 2 preflight, 130 interrupted), and every row in `results/` carries its status, machine, job and git commit. Inputs (game jars, JDKs, packs, loaders, libraries, the Calcite commit, cargo profiles) are pinned with checksums in `tools/manifest.toml`; add one with `bun tools/pin.ts`.

- Timed runs are committed recipes: `compute --need quiet,cpu:16g -- tools/job.sh <recipe>` (`bun tools/job.ts --list`: `chunk-ab`, `density`, `bench-load-heavy`). `job.sh` puts the pinned Bun on a bare VM; `job.ts` checks every step before the first and, on a disposable machine only, installs what they lack. Compare only rows of the same job.
- `bun tools/job.ts smoke` runs each tool's smallest real case and `bun tools/job.ts unit` (`bun test tools/lib`) replays the Stage 0 incidents; CI runs both from a bare container (`.github/workflows/tools.yml`).
- `bun tools/chunks.ts --server vanilla:1.21.1 --server pack:atm10-8.7 --rounds 2` (1,024 chunks, interleaved rounds, a row per round in `results/chunks-<date>.jsonl`; a pinned pack installs itself)
- `bun tools/bench.ts ab --target vanilla-1.21.1 --scenario heavy --repeat 3 --b-agent <jar>`
- `bun tools/oracle.ts run --target <t> --agent <jar> --name hyper`, then `bun tools/oracle.ts compare <stock>/snap.json <hyper>/snap.json`
- `bun tools/density/run.ts [--compiled | --calcite]` (rows in `results/density-<date>.jsonl`)
- `cargo test --release -p mchyper` (kernels bit-exact against Java's operation order)
- Correctness checks may run on a busy box with `--no-wait` (no measured-run lease, no quiet wait); timings from them are not evidence. Every run, `--no-wait` included, still waits for the host's one server slot, so two game JVMs never stack on the shared box.

## Rules, and why

- Parity beats speed. A patch that changes any observable result (world, entities, packets, mod behaviour) is a bug even if it is faster, so every speed claim in `PERF.md` comes with the parity oracle's verdict for the same run.
- Get close to the hardware where it buys big wins (Jon, 2026-12-10: "get barebones to the hardware so huge improvements is possible"). Porting Java to ordinary Rust gains little; the order-of-magnitude wins come from data laid out for the CPU (aligned structure-of-arrays that stays in cache, branchless, no allocations in the hot path), explicit SIMD where the compiler doesn't vectorise, batched I/O, libdeflate, and compiling data-driven work (density functions) instead of interpreting it. Each kernel reports its number against the Xeon's own floor. The Java side hands whole off-heap arrays to native once per tick, never one call per entity. Minecraft's boxes are `double` (4 lanes per AVX2 op), and FMA rounds differently from Java's separate multiply and add, so FMA and 8-wide `float` run only in conservative prefilters whose survivors are confirmed with Java's exact operation order.
- No version or mod names in patch logic. The next version and the next modpack must work for free; anything matched by name breaks on the next release. Discovery is structural (call graphs, bytecode shapes, JDK and library APIs every version uses) and fails closed: unsure means unpatched.
- Measure stock first, then change one thing. Every claim is an A/B against the same unmodified server, interleaved on this box, with the run's JSONL committed under `results/`. Rivals (Calcite, Paper, C2ME) are measured with the same tool, never quoted from their sites.
- Measure on a quiet machine. The dev-box is shared with the ARK project's builds, test servers and Wine clients (load 11 on 8 threads on 2026-12-13 turned ATM10's start-up into 151–289 s), and the box lease only coordinates mc-hyper. Timed A/Bs go through `compute --need quiet` (a cloud machine to itself, never the dev-box; from the dev-box it fails at once until the box has cloud credentials, so prove correctness there and hand timing to the Lead) as one committed recipe that runs every variant interleaved: `compute --need quiet,cpu:16g -- tools/job.sh <recipe>` (recipes in `tools/jobs.ts`; add one there rather than writing inline bash). The tools install the pinned pack and JDKs themselves and run without systemd there. Every row records the machine (CPU, cores, load) and the job id; compare only rows from the same job.
- Measure the server, not the harness: Calcite answers one RCON command per tick, so 1,024 RCON checks took 51 s of a 56 s run. `chunks.ts` types its checks on the server console in one batch, as Calcite's own script does.
- Run a modpack from its official server files exactly as a host does (its `user_jvm_args.txt` and loader args file). Each run gets a hard-linked copy of the server folder (`cp -al`), never symlinked `mods/`: NeoForge 21.1 could not read a mod's mixin config through a symlinked `mods/` and ATM10 stopped at start.
- Calcite is AGPL-3.0: no Calcite code, tables or data files in this repo (Jon, 2026-12-13). Jon wants a fork tried (2026-12-14): experiments live on a branch of the Calcite clone (~/Projects/calcite on dev-box), and nothing from it is linked into MC Hyper until Jon picks the licence (AGPL for tinuxongit/calcite, or the MIT ellipog/calcite).
- This box runs live ARK servers for real players. Never touch `/srv/ark`, `/srv/asa`, their services or ports (7777–7799, 7877–7878, 8080, 8790, 27015–27035, 27115, 27120). Minecraft test servers use ports 25565–26999, run inside a cgroup scope (`systemd-run --user --scope`), and are stopped by the tool that started them, also on failure. One measured run at a time (`tools/lib/lock.ts` box lease).
- Downloaded game jars, mods, modpacks and worlds live in `.runs/` or `~/.mmt` (ATM10: `~/.mmt/packs/atm10-8.7/`), never in git. The disk is shared and ~90% full: delete run folders you kept with `--keep-run` when done. No real player data in fixtures.
- `perf` is blocked on this box (`perf_event_paranoid=4`, no sudo): profile JVMs with async-profiler in `itimer` mode or JFR.
- Sibling repo `~/Projects/modding-accelerator` (`mmt`) already fetches JDKs (`~/.mmt/jdks`: Temurin 8/17/21/25), game jars and modpacks (CurseForge exports and instances, Modrinth packs), starts real servers with a bot (`server-check`, `pack-check`) and records seeded world fingerprints. Reuse it before writing a new fetcher or launcher.
