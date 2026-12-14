// chunks.ts: how fast a server generates new terrain, measured the way Calcite measures it (tools/bench-chunks.sh in
// github.com/tinuxongit/calcite): brand-new world, seed 12345, normal terrain with structures, `forceload add` over an
// N x N chunk square, timed until every chunk answers `execute if loaded`. Any server goes through the same steps:
//   vanilla:<mc>          Mojang's server jar (any version with /forceload and /execute if loaded: 1.19.4+)
//   calcite:<binary>[@mc] a Calcite release binary (game data from that vanilla version's jar; mc defaults to 26.4)
//   pack:<server dir>     an installed modpack server (e.g. ATM10's ServerFiles with NeoForge installed), run with the
//                         pack's own user_jvm_args.txt and loader args file, exactly as its run.sh does
//   pack:<name>           a pack pinned in tools/manifest.toml [packs] (e.g. pack:atm10-8.7): its official server files,
//                         sha256-checked, downloaded and installed once into ~/.mmt/packs/<name> (JDKs: the pinned
//                         Temurin release of the pack's Minecraft version, downloaded when missing, so a bare VM works)
//                         Legacy Forge packs (the pre-1.13 tweaker-launcher era, e.g. a 1.12.2 pack) have no forceload
//                         or `execute if loaded`: they run from the loader's own forge-<mc>-<ver>.jar on Java 8 and
//                         generate with Forge's `/forge gen <x> <y> <z> <count> [dimension]`, which spirals generation
//                         outward and logs "Finished generating ..." when the queue drains. A pack zip that ships no
//                         installer and no launch jar gets the installer for the Minecraft version its mods declare
//                         (mcmod.info), fetched from maven.minecraftforge.net, exactly as a host installs it.
//   bun tools/chunks.ts --server vanilla:26.4 --server calcite:/path/calcite-26.4-beta-4-linux-x86_64 [--chunks 32] [--rounds 3]
//   bun tools/chunks.ts --server pack:~/.mmt/packs/atm10-8.7/server --chunks 32 --rounds 1 [--jvm-arg -javaagent:...]
//   bun tools/chunks.ts --server pack:<dir> --server "pack:<dir>#zgc=-XX:-UseG1GC -XX:+UseZGC -XX:+ZGenerational"  (JVM A/B)
// Rounds interleave the servers (A, B, A, B...). Each run gets a fresh world under .runs/chunks/ and one JSONL row in
// results/chunks-<date>.jsonl, written in `finally` whatever happened (status ok / failed / interrupted, with the machine
// and job), so a busy-box or failed round stays on record and can be filtered out instead of lost.
// Everything is downloaded and installed before the box lease is taken; Ctrl-C stops the running server cleanly and
// starts no further round (tools/lib/run.ts).
import { parseArgs } from "node:util";
import { existsSync, mkdirSync, rmSync, readFileSync, linkSync, cpSync } from "node:fs";
import { join, basename } from "node:path";
import { ROOT, vanilla, gameJar, jdk, asyncProfiler, javaForMc } from "./lib/fetch.ts";
import { resolvePack, packLaunchInfo, parsePackArg, home } from "./lib/pack.ts";
import { Server, freePort } from "./lib/server.ts";
import { main, causeOf, type Run } from "./lib/run.ts";
import { exec } from "./lib/proc.ts";
import { forceloadCmds, waitLoaded } from "./lib/world.ts";
import type { Needs } from "./lib/machine.ts";

const { values: a } = parseArgs({
  options: {
    server: { type: "string", multiple: true, default: [] },
    chunks: { type: "string", default: "32" },
    rounds: { type: "string", default: "3" },
    seed: { type: "string", default: "12345" },
    heap: { type: "string", default: "4G" }, // vanilla only; a pack uses its own user_jvm_args.txt
    java: { type: "string" }, // a pack's JDK major (default: the one Mojang ships its Minecraft version with)
    "jvm-arg": { type: "string", multiple: true, default: [] }, // extra JVM args for java servers (e.g. the mc-hyper agent)
    name: { type: "string" }, // label suffix for --jvm-arg runs
    "keep-run": { type: "boolean", default: false },
    profile: { type: "boolean", default: false }, // async-profiler (itimer, every thread) over the generation window
    "profile-start": { type: "boolean", default: false }, // async-profiler from JVM start to "Done"
    "memory-max": { type: "string" }, // GB cap for the server's cgroup (default: heap + 6 GB for packs, 16 GB otherwise)
    "no-wait": { type: "boolean", default: false },
  },
});
const N = Number(a.chunks), ROUNDS = Number(a.rounds);
const optJava = a.java ? Number(a.java) : undefined;

interface Launch { label: string; java: string; jvmArgs: string[]; launch: string[]; prepare: (dir: string) => Promise<void>; memoryMaxMb: number; gen: "forceload" | "forge-gen"; levelType: string; packProps: Record<string, string> }

/** What the --server specs need, worked out without downloading anything (tools/lib/machine.ts preflight). */
function needsOf(): Needs {
  if (!a.server!.length) throw new Error("give at least one --server vanilla:<mc> | calcite:<binary>[@mc] | pack:<name or dir>");
  const n: Required<Pick<Needs, "jdks" | "vanilla" | "packs" | "files" | "bins">> = { jdks: [], vanilla: [], packs: [], files: [], bins: [] };
  const problems: string[] = []; // every spec is checked, so one bad --server does not hide the next one's problem
  for (const full of a.server!) try {
    const [spec, variant] = full.split("#");
    const [kind, ...rest] = spec.split(":");
    const arg = rest.join(":");
    const jw = variant?.match(/\bjava:(\d+)\b/);
    if (jw) n.jdks.push(Number(jw[1]));
    if (kind === "vanilla") { n.vanilla.push(arg); n.jdks.push(javaForMc(arg)); }
    else if (kind === "calcite") {
      const [bin, mc = "26.4"] = arg.split("@");
      n.files.push({ path: home(bin), what: "Calcite binary", fix: "build it (cargo build --profile dist, see tools/manifest.toml [cargo]) or download a release" });
      n.vanilla.push(mc); n.bins.push("unzip");
    } else if (kind === "pack") {
      const p = parsePackArg(arg);
      if (p.name) n.packs.push(p.name);
      else n.files.push({ path: home(arg), what: "pack server folder", fix: "install it first, or use a pinned pack:<name> (tools/manifest.toml [packs])" });
      if (optJava) n.jdks.push(optJava);
    } else throw new Error(`unknown server kind in ${spec}; want vanilla:<mc> | calcite:<binary>[@mc] | pack:<name or dir>`);
  } catch (e) { problems.push((e as Error).message); }
  if (a.profile || a["profile-start"]) n.bins.push("tar");
  const packs = n.packs.length || a.server!.some((s) => s.startsWith("pack:"));
  return { ...n, check: () => problems, diskGb: packs ? 4 : 1, memGb: a["memory-max"] ? Number(a["memory-max"]) : packs ? 12 : 4 };
}

/** `<server>#<name>=<jvm args>` runs a JVM variant of a server next to the plain one, e.g.
 * `pack:atm10-8.7#zgc=-XX:-UseG1GC -XX:+UseZGC -XX:+ZGenerational` (later flags win over the pack's own);
 * a `java:<major>` word picks another pinned JDK (`#j25=java:25`). */
async function launchFor(full: string): Promise<Launch> {
  const [spec, variant] = full.split("#");
  const l = await launchBase(spec);
  if (!variant) return l;
  const eq = variant.indexOf("=");
  const name = eq < 0 ? variant : variant.slice(0, eq);
  const words = eq < 0 ? [] : variant.slice(eq + 1).trim().split(/\s+/).filter(Boolean);
  const javaWord = words.find((w) => /^java:\d+$/.test(w));
  const extra = words.filter((w) => w !== javaWord);
  if (l.jvmArgs.length === 0 && words.length) throw new Error(`${spec} is not a JVM; it takes no JVM args`);
  return { ...l, label: `${l.label}-${name}`, jvmArgs: [...l.jvmArgs, ...extra], java: javaWord ? jdk(Number(javaWord.slice(5))) : l.java };
}

async function launchBase(spec: string): Promise<Launch> {
  const [kind, ...rest] = spec.split(":");
  const arg = rest.join(":");
  if (kind === "vanilla") {
    const v = await vanilla(arg);
    return { label: `vanilla-${arg}${a.name ? `-${a.name}` : ""}`, java: jdk(v.javaMajor), jvmArgs: [`-Xmx${a.heap}`, ...a["jvm-arg"]!], launch: ["-jar", v.jar, "nogui"], prepare: async () => {}, memoryMaxMb: 16384, gen: "forceload", levelType: "minecraft:normal", packProps: {} };
  }
  if (kind === "calcite") {
    const [bin, mc = "26.4"] = arg.split("@");
    const exe = home(bin);
    const jar = await gameJar(mc);
    return {
      label: basename(exe).replace(/-linux-x86_64$/, ""), java: exe, jvmArgs: [], launch: ["nogui"], memoryMaxMb: 16384, gen: "forceload", levelType: "minecraft:normal", packProps: {},
      prepare: async (dir) => {
        mkdirSync(join(dir, "versions", mc), { recursive: true });
        const dst = join(dir, "versions", mc, `server-${mc}.jar`);
        try { linkSync(jar, dst); } catch { cpSync(jar, dst); }
        await Bun.write(join(dir, "calcite.properties"), "heartbeat=false\nauto-update=off\nprofile-upload=false\n");
      },
    };
  }
  // pack
  const src = await resolvePack(arg, { java: optJava, heap: a.heap });
  const info = await packLaunchInfo(src, { java: optJava, heap: a.heap });
  return {
    label: `${info.labelBase}${a.name ? `-${a.name}` : ""}`, java: jdk(info.javaMajor), gen: info.gen, levelType: info.levelType, packProps: info.packProps,
    jvmArgs: [...info.jvmArgsBase, ...a["jvm-arg"]!], launch: info.gen === "forceload" ? [`@${info.argsFileRel}`, "nogui"] : ["-jar", info.legacyJar!, "nogui"],
    memoryMaxMb: info.memoryMaxMb, prepare: info.prepare,
  };
}

/** Tweaker-era Forge has no forceload or `execute if loaded`; its own `/forge gen <x> <y> <z> <count> [dimension]`
 * (Forge's ChunkGenWorker) generates `count` chunks in a spiral from the given chunk and logs
 * "Finished generating <new> new chunks (out of <count>) for dimension <d>." when the queue drains. The spiral is
 * centred away from the spawn chunks (already generated at start-up) so the count is new chunks. Returns the
 * worker's own new-chunk count. */
async function forgeGen(s: Server, total: number, timeoutMs = 60 * 60_000) {
  const cx = 32 * 16 + 8, cz = 32 * 16 + 8, t0 = Date.now();
  let result: { genned: number; total: number } | undefined, failure = "", lastLine = t0;
  const done = new Promise<void>((resolve) => {
    s.onLine = (line) => {
      lastLine = Date.now();
      const m = line.match(/Finished generating (\d+) new chunks \(out of (\d+)\) for dimension (\d+)\./);
      if (m) { result = { genned: Number(m[1]), total: Number(m[2]) }; resolve(); }
      if (/Failed to load world for dimension/.test(line)) { failure = line; resolve(); }
    };
  });
  s.console([`forge gen ${cx} 64 ${cz} ${total} 0`]);
  const watchdog = (async () => {
    for (;;) {
      await Bun.sleep(5000); // watch-run: ok (a watchdog over log activity, not a poll for the result itself: the promise above is)
      if (result || failure) return;
      if (Date.now() - lastLine > 5 * 60_000) throw new Error("the server stopped logging during /forge gen");
      if (Date.now() - t0 > timeoutMs) throw new Error(`forge gen still running after ${timeoutMs} ms`);
    }
  })();
  try { await Promise.race([done, watchdog, s.child!.died()]); } finally { s.onLine = null; }
  if (failure) throw new Error(failure);
  if (!result || result.total !== total) throw new Error(`/forge gen finished ${result?.total ?? "?"} chunks, expected ${total}`);
  return result;
}

// Where generation CPU goes, over every thread (generation runs on worker threads, not the main thread). A sample
// belongs to the deepest stage whose frame is on its stack. Names are Mojang's: NeoForge 1.21+ runs with them; an
// obfuscated vanilla jar lands in "other" (its owner table still shows game vs library time).
const GEN_STAGES: [string, RegExp][] = [
  ["chunk system, tickets, scheduling", /\b(ChunkMap|ServerChunkCache|DistanceManager|ChunkHolder|GenerationChunkHolder|ChunkTaskDispatcher|ChunkTaskPriorityQueue)\./],
  ["structure starts + references", /\bChunkGenerator\.(createStructures|createReferences|tryGenerateStructure)|\bStructure\.generate|\bStructureCheck\./],
  ["biomes", /\bChunkGenerator\.createBiomes|NoiseBasedChunkGenerator\.(createBiomes|doCreateBiomes)|\bClimate\$Sampler|\bMultiNoiseBiomeSource\./],
  ["noise: density functions + aquifers", /NoiseBasedChunkGenerator\.(fillFromNoise|doFill)|\bNoiseChunk\.|\bDensityFunctions?\b|\bAquifer/],
  ["surface rules", /NoiseBasedChunkGenerator\.buildSurface|\bSurfaceSystem\.|\bSurfaceRules/],
  ["carvers", /ChunkGenerator\.applyCarvers|\bWorldCarver\.|\bCaveWorldCarver\./],
  ["features: decoration (ores, trees, mod features)", /ChunkGenerator\.applyBiomeDecoration|\bPlacedFeature\.|\bConfiguredFeature\.|\bFeature\.place/],
  ["structure pieces placed", /\bStructureStart\.placeInChunk|\bStructurePiece\.|\bStructureTemplate\.placeInWorld/],
  ["mob spawning at generation", /ChunkGenerator\.spawnOriginalMobs|NaturalSpawner\.spawnMobsForChunkGeneration/],
  ["lighting", /\b(ThreadedLevelLightEngine|LevelLightEngine|LightEngine|BlockLightEngine|SkyLightEngine)\./],
  ["loading to full chunk + block entities", /\bChunkStatusTasks\.(full|postLoadProtoChunk)|\bLevelChunk\.(<init>|runPostLoad|registerAllBlockEntitiesAfterLevelLoad)/],
  ["saving", /\bChunkSerializer\.|\bSerializableChunkData\.|\bRegionFile|\bNbtIo\.|\bIOWorker\./],
  ["JIT compiler threads", /^\[?(C2 CompilerThre|C1 CompilerThre)|\bCompileBroker::/],
  ["GC (G1 threads and pauses)", /^\[?(GC Thread|G1 )|\bG1\w+::|OopOopIterate|\bVM_G1/],
];

// Start-up, from JVM start to "Done": the same deepest-frame rule. Package names cover NeoForge/Forge (FML, ModLauncher,
// Mixin), Fabric and vanilla, by what the code does, not by mod.
const START_STAGES: [string, RegExp][] = [
  ["class loading + bytecode transform (Mixin, loader)", /ClassLoader\.(loadClass|findClass|defineClass)|TransformingClassLoader|ModuleClassLoader|cpw[./]mods[./]modlauncher|org[./]spongepowered[./]asm[./]mixin[./]transformer|ClassTransformer|net[./]fabricmc[./]loader[./]impl[./]launch/],
  ["mod discovery + jar scanning", /moddiscovery|ModFileParser|ModFileScanData|Scanner\.scan|JarContents|UnionFileSystem|net[./]neoforged[./]fml[./]loading/],
  ["mod construction + events", /ModContainer\.|FMLModContainer|constructMod|ModLoader\.|EventBus\.post|IEventBus|ModLoadingContext/],
  ["registries", /RegisterEvent|DeferredRegister|RegistryManager|MappedRegistry\.|BuiltInRegistries|RegistryDataLoader/],
  ["KubeJS scripts", /dev[./]latvian[./]mods[./](kubejs|rhino)/],
  ["datapacks: recipes, tags, loot, advancements", /ReloadableServerResources|SimpleJsonResourceReloadListener|SimplePreparableReloadListener|RecipeManager|TagLoader|TagManager|LootDataManager|ServerAdvancementManager|ReloadableServerRegistries|SimpleReloadInstance/],
  ["world creation + spawn chunks", /MinecraftServer\.(createLevels|prepareLevels|loadLevel)|ServerLevel\.<init>|ChunkMap\.|NoiseBasedChunkGenerator|ChunkGenerator\./],
  ["JIT compiler threads", /^\[?(C2 CompilerThre|C1 CompilerThre)|\bCompileBroker::/],
  ["GC (G1 threads and pauses)", /^\[?(GC Thread|G1 )|\bG1\w+::|OopOopIterate|\bVM_G1/],
];

function summariseProfile(file: string, STAGES: [string, RegExp][]) {
  const stage = new Map<string, number>(), owner = new Map<string, number>();
  let total = 0;
  for (const line of readFileSync(file, "utf8").split("\n")) {
    const sp = line.lastIndexOf(" ");
    if (sp < 0) continue;
    const n = Number(line.slice(sp + 1));
    const frames = line.slice(0, sp).split(";");
    total += n;
    let st = "other";
    for (const [name, re] of STAGES) if (frames.some((f) => re.test(f))) st = name;
    stage.set(st, (stage.get(st) ?? 0) + n);
    // the self frame's owner: first three package parts of the deepest Java frame (mods are named by their package)
    const clean = (f: string) => f.replace(/_\[[a-z0-9]\]$/, "").replace(/^L/, "");
    const self = [...frames].reverse().map(clean).find((f) => /^[a-z][\w]*[./][\w./$]+\.[\w$<>]+/.test(f)) ?? clean(frames.at(-1) ?? "?");
    const pkg = self.split(/[./]/).slice(0, 3).join(".");
    owner.set(pkg, (owner.get(pkg) ?? 0) + n);
  }
  // -i 1ms: one sample is one millisecond of CPU
  const rows = (m: Map<string, number>) => [...m].sort((x, y) => y[1] - x[1]).map(([k, v]) => ({ k, cpuS: +(v / 1000).toFixed(1), pct: +((100 * v) / Math.max(1, total)).toFixed(1) }));
  return { samples: total, stages: rows(stage).map(({ k, ...r }) => ({ stage: k, ...r })), owners: rows(owner).slice(0, 40).map(({ k, ...r }) => ({ owner: k, ...r })) };
}

async function runOnce(run: Run, l: Launch, round: number) {
  const id = `chunks-${Date.now().toString(36)}`;
  const dir = join(ROOT, ".runs", "chunks", `${l.label}-${id}`);
  const row: Record<string, unknown> = { server: l.label, round, chunks: N * N, seed: a.seed, genMethod: l.gen, jvmArgs: l.jvmArgs, launch: l.launch.join(" "), dir };
  let s: Server | undefined;
  let status = "failed";
  try {
    mkdirSync(dir, { recursive: true });
    await l.prepare(dir);
    const port = await freePort();
    s = new Server(run, {
      id, dir, java: l.java, jvmArgs: l.jvmArgs, launch: l.launch, port, rconPort: port + 1,
      properties: { ...l.packProps, "level-seed": a.seed, "level-type": l.levelType, "generate-structures": true, "spawn-protection": 0, "max-tick-time": -1, "pause-when-empty-seconds": 0, "view-distance": 10, "simulation-distance": 10 },
      cpuQuotaPct: run.machine.cores * 100, memoryMaxMb: a["memory-max"] ? Number(a["memory-max"]) * 1024 : l.memoryMaxMb,
    });
    // --profile-start: async-profiler as a JVM agent from the first instruction until "Done", every thread
    const apStart = a["profile-start"] && l.jvmArgs.length ? await asyncProfiler() : null;
    if (apStart) s.spec.jvmArgs = [`-agentpath:${apStart.lib}=start,event=itimer,interval=1ms,sig,threads`, ...s.spec.jvmArgs];
    row.loadBefore = Number(readFileSync("/proc/loadavg", "utf8").split(" ")[0]);
    const t0 = performance.now();
    await s.start();
    const startS = (performance.now() - t0) / 1000;
    row.startS = +startS.toFixed(1);
    run.log(`${l.label} round ${round}: up in ${row.startS} s, generating ${N * N} chunks (${l.gen}); server output ${s.logPath}`);
    if (apStart) {
      const f = join(dir, "startup.collapsed");
      await exec([apStart.bin, "stop", "-o", "collapsed", "-f", f, String(s.pid)]);
      const startup = summariseProfile(f, START_STAGES);
      row.startup = startup;
      run.log(`  start-up, ${startS.toFixed(1)} s wall, ${(startup.samples / 1000).toFixed(1)} sampled CPU s:`);
      for (const st of startup.stages) run.log(`    ${st.stage.padEnd(44)} ${String(st.cpuS).padStart(7)} CPU s  ${String(st.pct).padStart(5)}%`);
      run.log(`    top code by owner (self time): ${startup.owners.slice(0, 12).map((o) => `${o.owner} ${o.pct}%`).join(", ")}`);
    }
    await Promise.race([Bun.sleep(5000), s.child!.died()]); // watch-run: ok (the same 5 s settle Calcite's bench-chunks.sh takes before its clock starts)
    const ap = a.profile && l.jvmArgs.length ? await asyncProfiler() : null; // Calcite is not a JVM
    const profFile = join(dir, "generation.collapsed");
    if (ap) await exec([ap.bin, "start", "-e", "itimer", "-i", "1ms", "--sig", "-t", String(s.pid)]);
    const cpu0 = s.child!.cpuUs(), g0 = performance.now();
    if (l.gen === "forge-gen") {
      row.genned = (await forgeGen(s, N * N)).genned;
    } else {
      const area = { x0: 0, z0: 0, x1: N - 1, z1: N - 1 };
      for (const c of forceloadCmds(area, "add")) await s.rcon!.cmd(c);
      await waitLoaded(s, area, run.log);
    }
    row.genS = +((performance.now() - g0) / 1000).toFixed(2);
    row.cpuS = +((s.child!.cpuUs() - cpu0) / 1e6).toFixed(1);
    row.peakMb = s.child!.memPeakMb();
    if (ap) {
      await exec([ap.bin, "stop", "-o", "collapsed", "-f", profFile, String(s.pid)]);
      const profile = summariseProfile(profFile, GEN_STAGES);
      row.profile = profile;
      for (const st of profile.stages) run.log(`  ${st.stage.padEnd(34)} ${String(st.cpuS).padStart(7)} CPU s  ${String(st.pct).padStart(5)}%`);
      run.log(`  top code by owner (self time): ${profile.owners.slice(0, 12).map((o) => `${o.owner} ${o.pct}%`).join(", ")}`);
    }
    await s.stop();
    status = "ok";
    run.log(`${l.label} round ${round}: start ${row.startS} s, ${N * N} chunks in ${row.genS} s (${l.gen}), ${row.cpuS} s CPU, peak ${row.peakMb} MB`);
    return row;
  } catch (e) {
    status = run.stopping ? "interrupted" : "failed";
    row.cause = causeOf(e);
    throw e;
  } finally {
    await s?.stop().catch(() => {});
    run.row(`chunks-${new Date().toISOString().slice(0, 10)}.jsonl`, { ...row, status, cores: run.machine.cores });
    // every outcome frees the disk (shared, ~90% full); the server's output is in s.logPath, beside run.log
    if (!a["keep-run"]) rmSync(dir, { recursive: true, force: true });
    else if (existsSync(dir)) run.log(`kept ${dir} (--keep-run: delete it when done)`);
  }
}

await main("chunks", needsOf, async (run) => {
  // every download and install happens here, before the lease: a slow fetch never holds the box
  const launches: Launch[] = [];
  for (const spec of a.server!) launches.push(await launchFor(spec));
  await run.lease({ wait: !a["no-wait"] });
  const rows: any[] = [];
  for (let r = 1; r <= ROUNDS; r++) for (const l of launches) { run.check(); rows.push(await runOnce(run, l, r)); }
  console.log(`\n| server | rounds | start s | ${N * N} chunks s | CPU s | peak MB |\n| --- | --- | --- | --- | --- | --- |`);
  const med = (xs: number[]) => { const s = [...xs].sort((x, y) => x - y); return s[Math.floor(s.length / 2)]; };
  for (const l of launches) {
    const rs = rows.filter((x) => x.server === l.label);
    console.log(`| ${l.label} | ${rs.length} | ${med(rs.map((x) => x.startS))} | ${med(rs.map((x) => x.genS))} (${rs.map((x) => x.genS).join(", ")}) | ${med(rs.map((x) => x.cpuS))} | ${med(rs.map((x) => x.peakMb))} |`);
  }
});
