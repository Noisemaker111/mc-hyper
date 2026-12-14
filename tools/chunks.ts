// chunks.ts: how fast a server generates new terrain, measured the way Calcite measures it (tools/bench-chunks.sh in
// github.com/tinuxongit/calcite): brand-new world, seed 12345, normal terrain with structures, `forceload add` over an
// N x N chunk square, timed until every chunk answers `execute if loaded`. Any server goes through the same steps:
//   vanilla:<mc>          Mojang's server jar (any version with /forceload and /execute if loaded: 1.19.4+)
//   calcite:<binary>[@mc] a Calcite release binary (game data from that vanilla version's jar; mc defaults to 26.4)
//   pack:<server dir>     an installed modpack server (e.g. ATM10's ServerFiles with NeoForge installed), run with the
//                         pack's own user_jvm_args.txt and loader args file, exactly as its run.sh does
//   pack:<name>=<url>     the same from a server-files zip URL, downloaded and installed once into ~/.mmt/packs/<name>
//                         (JDKs come from ~/.mmt/jdks, downloaded from Adoptium when missing, so a bare sandbox works)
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
// results/chunks-<date>.jsonl: start-up seconds, generation seconds, CPU seconds, peak memory, box load.
import { parseArgs } from "node:util";
import { existsSync, mkdirSync, cpSync, symlinkSync, rmSync, readFileSync, appendFileSync, readdirSync, statSync } from "node:fs";
import { join, resolve, basename } from "node:path";
import { $ } from "bun";
import { ROOT, CACHE, vanilla, jdk, ensureJdk, asyncProfiler, forgeLatest } from "./lib/fetch.ts";
import { Server, freePort, runCleanups, procTree } from "./lib/server.ts";
import { cgroupOf, waitForQuietBox, releaseBox } from "./lib/launch.ts";
import { cgroupCpuUs, loadavg } from "./lib/stats.ts";
import { forceloadCmds } from "./lib/world.ts";

const log = (m: string) => console.error(`[chunks ${new Date().toLocaleTimeString("en-US", { hour12: false })}] ${m}`);
const { values: a } = parseArgs({
  options: {
    server: { type: "string", multiple: true, default: [] },
    chunks: { type: "string", default: "32" },
    rounds: { type: "string", default: "3" },
    seed: { type: "string", default: "12345" },
    heap: { type: "string", default: "4G" }, // vanilla only; a pack uses its own user_jvm_args.txt
    java: { type: "string" }, // a pack's Java major version (default: 21 for loader-args packs, 8 for legacy tweaker-era Forge)
    "jvm-arg": { type: "string", multiple: true, default: [] }, // extra JVM args for java servers (e.g. the mc-hyper agent)
    name: { type: "string" }, // label suffix for --jvm-arg runs
    "keep-run": { type: "boolean", default: false },
    profile: { type: "boolean", default: false },
    "profile-start": { type: "boolean", default: false }, // async-profiler from JVM start to "Done"
    "memory-max": { type: "string" }, // GB cap for the server's cgroup (default: heap + 6 GB for packs, 16 GB otherwise) // async-profiler (itimer, every thread) over the generation window
    "no-wait": { type: "boolean", default: false },
  },
});
if (!a.server!.length) throw new Error("give at least one --server vanilla:<mc> | calcite:<binary>[@mc] | pack:<dir>");
const N = Number(a.chunks), ROUNDS = Number(a.rounds);
const optJava = a.java ? Number(a.java) : undefined; // explicit --java; packs otherwise pick by loader era (see pack branch)
const home = (p: string) => resolve(p.replace(/^~(?=\/)/, process.env.HOME!));

interface Launch { label: string; java: string; jvmArgs: string[]; launch: string[]; prepare: (dir: string) => Promise<void>; memoryMaxMb: number; links: Record<string, string>; gen: "forceload" | "forge-gen"; levelType: string; packProps: Record<string, string> }

/** Mojang's bundler jar holds the game jar at META-INF/versions/<mc>/server-<mc>.jar; Calcite reads game data from it. */
async function gameJar(mc: string) {
  const v = await vanilla(mc);
  const out = join(CACHE, "vanilla", mc, `server-${mc}.jar`);
  if (!existsSync(out)) await $`unzip -p ${v.jar} META-INF/versions/${mc}/server-${mc}.jar > ${out}.part && mv ${out}.part ${out}`.quiet();
  return out;
}

/** `<server>#<name>=<jvm args>` runs a JVM variant of a server next to the plain one, e.g.
 * `pack:~/atm10/server#zgc=-XX:-UseG1GC -XX:+UseZGC -XX:+ZGenerational` (later flags win over the pack's own);
 * a `java:<major>` word picks another JDK from ~/.mmt/jdks (`#j25=java:25`). */
async function launchFor(full: string): Promise<Launch> {
  const [spec, variant] = full.split("#");
  const l = await launchBase(spec);
  if (!variant) return l;
  const eq = variant.indexOf("=");
  const name = eq < 0 ? variant : variant.slice(0, eq);
  const words = eq < 0 ? [] : variant.slice(eq + 1).trim().split(/\s+/).filter(Boolean);
  const javaWord = words.find((w) => /^java:\d+$/.test(w)); // java:25 runs this variant on another JDK
  const extra = words.filter((w) => w !== javaWord);
  if (l.jvmArgs.length === 0 && words.length) throw new Error(`${spec} is not a JVM; it takes no JVM args`);
  return { ...l, label: `${l.label}-${name}`, jvmArgs: [...l.jvmArgs, ...extra], java: javaWord ? await ensureJdk(Number(javaWord.slice(5))) : l.java };
}

/** Dotted-version compare: -1/0/1 for a<b, a=b, a>b (missing parts are 0). */
const verCmp = (x: string, y: string) => { const a = x.split(".").map(Number), b = y.split(".").map(Number); for (let i = 0; i < Math.max(a.length, b.length); i++) { const d = (a[i] || 0) - (b[i] || 0); if (d) return Math.sign(d); } return 0; };
/** The tweaker-launcher Forge era (Forge <1.13) runs its installer and its forge-<mc>-<ver>.jar on Java 8; 1.13+ Forge
 * and NeoForge install into libraries/ with a unix_args.txt and run on a modern JDK. */
const isLegacyMc = (mc: string) => verCmp(mc, "1.13") < 0;
const heapMbOf = (args: string) => { const m = args.match(/-Xmx(\d+)([KMG])?/i); return m ? Number(m[1]) * ({ k: 1 / 1024, m: 1, g: 1024, "": 1 / 1048576 }[(m[2] ?? (Number(m[1]) > 65536 ? "M" : "")).toLowerCase()] ?? 1) : undefined; };

/** A pack's own server.properties, generation-relevant keys only (the bench owns port, seed, RCON, online-mode, ...). */
function packServerProps(src: string): Record<string, string> {
  const f = join(src, "server.properties");
  if (!existsSync(f)) return {};
  const keep = new Set(["level-type", "difficulty", "generate-structures", "enable-command-block", "view-distance"]);
  const out: Record<string, string> = {};
  for (const line of readFileSync(f, "utf8").split("\n")) { const m = line.match(/^([a-z0-9-]+)\s*=\s*(.*)$/); if (m && keep.has(m[1])) out[m[1]] = m[2].trim(); }
  return out;
}

/** The launchable tweaker-era jar at a server root (the installer's forge-<mc>-<ver>.jar), newest version first. A
 * -universal/-installer/-src jar is not a launcher: the root jar's manifest is what `java -jar` runs. */
function legacyForgeJar(dir: string): string | undefined {
  if (!existsSync(dir)) return undefined;
  const jars = readdirSync(dir).filter((f) => /^forge-\d+\.\d+.*\.jar$/.test(f) && !/-(installer|universal|src|ch)\.jar$/.test(f));
  return jars.sort((x, y) => verCmp(y.replace(/^forge-([\d.]+)-.*$/, "$1"), x.replace(/^forge-([\d.]+)-.*$/, "$1")))[0];
}

/** The Minecraft version a pack's mods declare (majority mcversion across mods/*.jar mcmod.info), e.g. "1.12.2". */
async function packMcVersion(server: string): Promise<string> {
  const mods = join(server, "mods");
  const votes = new Map<string, number>();
  if (existsSync(mods)) for (const f of readdirSync(mods).filter((f) => f.endsWith(".jar"))) {
    const p = Bun.spawn(["unzip", "-p", join(mods, f), "mcmod.info"], { stdout: "pipe", stderr: "ignore" });
    const txt = await new Response(p.stdout).text();
    await p.exited;
    for (const m of txt.matchAll(/"mcversion"\s*:\s*"([^"]+)"/g)) { const v = m[1].trim().replace(/^\[/, "").replace(/\]$/, "").trim(); if (/^\d+\.\d+/.test(v)) votes.set(v, (votes.get(v) ?? 0) + 1); }
  }
  const best = [...votes].sort((x, y) => y[1] - x[1])[0];
  if (!best) throw new Error(`${server}: no mcversion declared by any mod in mods/ (mcmod.info); cannot tell which Forge installer it needs`);
  return best[0];
}

/** Downloads (once, into the pack dir) the Forge installer for a tweaker-era pack that ships none: the latest Forge
 * for the Minecraft version its mods declare, from maven.minecraftforge.net, as a host would fetch it. */
async function fetchLegacyInstaller(server: string): Promise<string> {
  const mc = await packMcVersion(server);
  if (!isLegacyMc(mc)) throw new Error(`${server}: no loader installer or launch jar in the pack files, and Minecraft ${mc} is not a tweaker-era (pre-1.13) Forge pack`);
  const forgeVer = await forgeLatest(mc);
  if (!forgeVer) throw new Error(`${server}: Forge has no build for Minecraft ${mc}`);
  const name = `forge-${mc}-${forgeVer}-installer.jar`;
  if (!existsSync(join(server, name))) { log(`no Forge installer in the pack files; fetching ${name} for Minecraft ${mc}`); await $`curl -fsSL --limit-rate 60M -o ${join(server, name)} ${`https://maven.minecraftforge.net/net/minecraftforge/forge/${mc}-${forgeVer}/${name}`}`; }
  return name;
}

/** Runs a loader installer in the pack dir, as a host does. Tweaker-era installers take the target path as an argument
 * and run on Java 8; modern ones install into the working directory. */
async function runPackInstaller(server: string, installer: string) {
  const mc = installer.match(/^forge-(\d+\.\d+(?:\.\d+)?)-/)?.[1];
  const legacy = mc !== undefined && isLegacyMc(mc);
  const javaMajor = optJava ?? (legacy ? 8 : 21);
  log(`installing ${installer} on Java ${javaMajor}`);
  const install = Bun.spawn([await ensureJdk(javaMajor), "-jar", installer, "--installServer", ...(legacy ? [server] : [])], { cwd: server, stdout: Bun.file(join(server, "install.log")), stderr: "inherit" });
  if ((await install.exited) !== 0) throw new Error(`${installer} --installServer failed; see ${join(server, "install.log")}`);
}

/** `pack:<name>=<url of a server-files zip>` (e.g. `atm10-8.7=https://edge.forgecdn.net/files/10130/202/ServerFiles-8.7.zip`):
 * downloads and unpacks it to ~/.mmt/packs/<name>/server once and runs the loader installer it ships (or names), as a
 * host does; the zip is deleted afterwards. A pack zipped inside one top folder is used from that folder. */
async function packFromUrl(arg: string) {
  const eq = arg.indexOf("=");
  const url = arg.slice(eq + 1);
  const name = eq > 0 ? arg.slice(0, eq) : basename(new URL(url).pathname).replace(/\.zip$/i, "");
  const base = join(process.env.HOME!, ".mmt", "packs", name);
  let server = join(base, "server");
  const top = () => { const d = readdirSync(server); return d.length === 1 && statSync(join(server, d[0])).isDirectory() ? join(server, d[0]) : server; };
  // Already installed once: a modern pack has its loader unix_args.txt, a tweaker-era pack its forge-<mc>-<ver>.jar.
  const installed = (d: string) => existsSync(join(d, "libraries")) && ((Bun.spawnSync(["find", join(d, "libraries"), "-name", "unix_args.txt"]).stdout.toString().split("\n").some((f) => /neoforge|minecraftforge/.test(f))) || legacyForgeJar(d) !== undefined);
  if (existsSync(server) && installed(top())) return top();
  rmSync(server, { recursive: true, force: true });
  mkdirSync(server, { recursive: true });
  const zip = join(base, "server-files.zip");
  log(`downloading ${url}`);
  await $`curl -fsSL --limit-rate 60M -o ${zip} ${url}`;
  await $`unzip -q -o ${zip} -d ${server} && rm ${zip}`;
  server = top();
  if (legacyForgeJar(server) && existsSync(join(server, "libraries"))) return server; // the pack ships a ready-to-run tweaker-era install
  // The installer the pack ships, or (tweaker-era packs often ship none) the one for the Minecraft version its mods declare.
  const installer = readdirSync(server).find((f) => /(neoforge|forge)-.*-installer\.jar$/.test(f)) ?? await fetchLegacyInstaller(server);
  await runPackInstaller(server, installer);
  return server;
}

async function launchBase(spec: string): Promise<Launch> {
  const [kind, ...rest] = spec.split(":");
  const arg = rest.join(":");
  if (kind === "vanilla") {
    const v = await vanilla(arg);
    return { label: `vanilla-${arg}${a.name ? `-${a.name}` : ""}`, java: await ensureJdk(v.javaMajor), jvmArgs: [`-Xmx${a.heap}`, ...a["jvm-arg"]!], launch: ["-jar", v.jar, "nogui"], prepare: async () => {}, memoryMaxMb: 16384, links: {}, gen: "forceload", levelType: "minecraft:normal", packProps: {} };
  }
  if (kind === "calcite") {
    const [bin, mc = "26.4"] = arg.split("@");
    const exe = home(bin);
    if (!existsSync(exe)) throw new Error(`no Calcite binary at ${exe}`);
    const jar = await gameJar(mc);
    return {
      label: basename(exe).replace(/-linux-x86_64$/, ""), java: exe, jvmArgs: [], launch: ["nogui"], memoryMaxMb: 16384, links: {}, gen: "forceload", levelType: "minecraft:normal", packProps: {},
      prepare: async (dir) => {
        mkdirSync(join(dir, "versions", mc), { recursive: true });
        symlinkSync(jar, join(dir, "versions", mc, `server-${mc}.jar`));
        await Bun.write(join(dir, "calcite.properties"), "heartbeat=false\nauto-update=off\nprofile-upload=false\n");
      },
    };
  }
  if (kind === "pack") {
    const src = /=?https?:\/\//.test(arg) ? await packFromUrl(arg) : home(arg);
    const packProps = packServerProps(src);
    const label = `${src.match(/\/packs\/([^/]+)\//)?.[1] ?? basename(resolve(src, ".."))}${a.name ? `-${a.name}` : ""}`;
    // Each run gets the whole server folder as a hard-linked tree (no extra disk, a fresh world). Not symlinks: with
    // mods/ symlinked, NeoForge 21.1 could not read crash_assistant.mixins.json from its jar and ATM10 stopped at start.
    // config/, kubejs/ and scripts/ are real copies, because mods and scripts write into them.
    const prepare = async (dir: string) => {
      await $`cp -al ${src}/. ${dir}/`.quiet();
      for (const d of ["config", "kubejs", "scripts"]) if (existsSync(join(src, d))) { rmSync(join(dir, d), { recursive: true }); cpSync(join(src, d), join(dir, d), { recursive: true }); }
      for (const f of ["world", "server.properties", "eula.txt", "logs", "crash-reports"]) rmSync(join(dir, f), { recursive: true, force: true });
    };
    const argsFile = existsSync(join(src, "libraries")) ? (await $`find ${join(src, "libraries")} -name unix_args.txt`.quiet().text()).split("\n").filter((f) => /neoforge|minecraftforge/.test(f))[0] : undefined;
    if (argsFile) {
      const javaMajor = optJava ?? 21;
      await ensureJdk(javaMajor);
      const userArgs = join(src, "user_jvm_args.txt");
      const heap = existsSync(userArgs) ? readFileSync(userArgs, "utf8").match(/-Xmx(\d+)G/i) : null;
      return {
        label, java: jdk(javaMajor), gen: "forceload" as const, levelType: packProps["level-type"] ?? "minecraft:normal", packProps,
        jvmArgs: [existsSync(userArgs) ? `@${userArgs}` : `-Xmx${a.heap}`, ...a["jvm-arg"]!], launch: [`@${argsFile.slice(src.length + 1)}`, "nogui"],
        memoryMaxMb: (heap ? Number(heap[1]) : 8) * 1024 + 6144, links: {}, prepare,
      };
    }
    // Tweaker-era Forge (pre-1.13): no unix_args.txt; the pack's own forge-<mc>-<ver>.jar is the launcher, on Java 8.
    // Java 8 has no @argfile expansion, so a shipped user_jvm_args.txt is read into plain flags; without one the
    // bench heap applies, as it does for vanilla.
    const legacyJar = legacyForgeJar(src);
    if (!legacyJar) throw new Error(`${src}: no loader unix_args.txt under libraries/ and no legacy Forge launch jar (forge-<mc>-<ver>.jar) at its root (run the pack's installer with --installServer first; pack:<name>=<url> does this)`);
    const javaMajor = optJava ?? 8;
    await ensureJdk(javaMajor);
    const userJvm = join(src, "user_jvm_args.txt");
    const packArgs = existsSync(userJvm) ? readFileSync(userJvm, "utf8").split("\n").map((l) => l.replace(/#.*$/, "").trim()).filter(Boolean).join(" ").split(/\s+/) : [`-Xmx${a.heap}`];
    return {
      label, java: jdk(javaMajor), gen: "forge-gen" as const, levelType: packProps["level-type"] ?? "DEFAULT", packProps,
      jvmArgs: [...packArgs, ...a["jvm-arg"]!], launch: ["-jar", legacyJar, "nogui"],
      memoryMaxMb: (heapMbOf(packArgs.join(" ")) ?? heapMbOf(a.heap) ?? 4) * 1024 + 6144, links: {}, prepare,
    };
  }
  throw new Error(`unknown server kind in ${spec}`);
}

/** Types `execute if loaded` for every chunk still pending on the console at once, every 250 ms, and reads the answers
 * from the log in order, as Calcite's bench-chunks.sh does. Asking over RCON one command at a time measures RCON, not
 * generation: Calcite answers one RCON command per tick (1,024 checks took 51 s of a 56 s run). */
async function waitAllLoaded(s: Server, ar: { x0: number; z0: number; x1: number; z1: number }, timeoutMs: number) {
  let pending: [number, number][] = [];
  for (let x = ar.x0; x <= ar.x1; x++) for (let z = ar.z0; z <= ar.z1; z++) pending.push([x, z]);
  const t0 = Date.now();
  let lastLog = t0;
  while (pending.length) {
    const answers: boolean[] = [];
    const all = new Promise<void>((done) => {
      s.onLine = (line) => { const m = line.match(/Test (passed|failed)/); if (m && answers.push(m[1] === "passed") >= pending.length) done(); };
    });
    s.console(pending.map(([x, z]) => `execute if loaded ${x * 16 + 8} 64 ${z * 16 + 8}`));
    let timer: Timer | undefined;
    const silent = new Promise<never>((_, fail) => { timer = setTimeout(() => fail(new Error(`the server stopped answering execute if loaded (${answers.length}/${pending.length})`)), 5 * 60_000); });
    try { await Promise.race([all, silent]); } finally { clearTimeout(timer); s.onLine = null; }
    pending = pending.filter((_, i) => !answers[i]);
    if (!pending.length) return;
    if (Date.now() - t0 > timeoutMs) throw new Error(`${pending.length} chunks still not loaded after ${timeoutMs} ms`);
    if (Date.now() - lastLog > 30_000) { log(`  ${pending.length} chunks still loading`); lastLog = Date.now(); }
    await Bun.sleep(250); // watch-run: ok (the poll interval of Calcite's bench-chunks.sh; the server has no load event)
  }
}

/** Tweaker-era Forge has no forceload or `execute if loaded`; its own `/forge gen <x> <y> <z> <count> [dimension]`
 * (Forge's ChunkGenWorker) generates `count` chunks in a spiral from the given chunk and logs
 * "Finished generating <new> new chunks (out of <count>) for dimension <d>." when the queue drains. The spiral is
 * centred away from the spawn chunks (already generated at start-up) so the count is new chunks. Returns the
 * worker's own new-chunk count. */
async function forgeGen(s: Server, total: number, timeoutMs: number) {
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
  try { await Promise.race([done, watchdog]); } finally { s.onLine = null; }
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

// With a systemd scope (dev-box) CPU and peak memory come from the server's cgroup; without one (sandboxes) from /proc:
// utime + stime of the process tree, and the sum of VmHWM (peak resident) over it.
const HZ = Number(Bun.spawnSync(["getconf", "CLK_TCK"]).stdout.toString().trim()) || 100;
const cpuUs = (s: Server, cg: string) => {
  if (cg) return cgroupCpuUs(cg);
  let ticks = 0;
  for (const p of procTree(s.pid)) { try { const f = readFileSync(`/proc/${p}/stat`, "utf8").split(") ")[1].split(" "); ticks += Number(f[11]) + Number(f[12]); } catch {} }
  return (ticks / HZ) * 1e6;
};
const memPeakMb = (s: Server, cg: string) => {
  if (cg) {
    for (const f of ["memory.peak", "memory.current"]) { const p = `/sys/fs/cgroup${cg}/${f}`; if (existsSync(p)) return Math.round(Number(readFileSync(p, "utf8")) / 1e6); }
    return NaN;
  }
  let kb = 0;
  for (const p of procTree(s.pid)) { try { kb += Number(readFileSync(`/proc/${p}/status`, "utf8").match(/VmHWM:\s+(\d+)/)?.[1] ?? 0); } catch {} }
  return Math.round((kb * 1024) / 1e6);
};

async function runOnce(l: Launch, round: number) {
  const id = `chunks-${Date.now().toString(36)}`;
  const dir = join(ROOT, ".runs", "chunks", `${l.label}-${id}`);
  mkdirSync(dir, { recursive: true });
  await l.prepare(dir);
  const port = await freePort();
  const s = new Server({
    id, dir, java: l.java, jvmArgs: l.jvmArgs, launch: l.launch, port, rconPort: port + 1, links: l.links, console: true,
    properties: { ...l.packProps, "level-seed": a.seed, "level-type": l.levelType, "generate-structures": true, "spawn-protection": 0, "max-tick-time": -1, "pause-when-empty-seconds": 0, "view-distance": 10, "simulation-distance": 10 },
    cpuQuotaPct: navigator.hardwareConcurrency * 100, memoryMaxMb: a["memory-max"] ? Number(a["memory-max"]) * 1024 : l.memoryMaxMb,
  });
  // --profile-start: async-profiler as a JVM agent from the first instruction until "Done", every thread
  const apStart = a["profile-start"] && l.jvmArgs.length ? await asyncProfiler() : null;
  if (apStart) s.spec.jvmArgs = [`-agentpath:${apStart.lib}=start,event=itimer,interval=1ms,sig,threads`, ...s.spec.jvmArgs];
  const load0 = loadavg();
  const t0 = performance.now();
  await s.start(40 * 60_000);
  const startS = (performance.now() - t0) / 1000;
  let startup: ReturnType<typeof summariseProfile> | undefined;
  if (apStart) {
    const f = join(dir, "startup.collapsed");
    await $`${apStart.bin} stop -o collapsed -f ${f} ${s.pid}`.quiet();
    startup = summariseProfile(f, START_STAGES);
    log(`  start-up, ${startS.toFixed(1)} s wall, ${(startup.samples / 1000).toFixed(1)} sampled CPU s:`);
    for (const st of startup.stages) log(`    ${st.stage.padEnd(44)} ${String(st.cpuS).padStart(7)} CPU s  ${String(st.pct).padStart(5)}%`);
    log(`    top code by owner (self time): ${startup.owners.slice(0, 12).map((o) => `${o.owner} ${o.pct}%`).join(", ")}`);
  }
  const cg = await cgroupOf(s.unit);
  await Bun.sleep(5000); // watch-run: ok (the same 5 s settle Calcite's bench-chunks.sh takes before its clock starts)
  const ap = a.profile && l.jvmArgs.length ? await asyncProfiler() : null; // Calcite is not a JVM
  const profFile = join(dir, "generation.collapsed");
  if (ap) await $`${ap.bin} start -e itimer -i 1ms --sig -t ${s.pid}`.quiet();
  const cpu0 = cpuUs(s, cg), g0 = performance.now();
  let genned: number | undefined;
  if (l.gen === "forge-gen") {
    genned = (await forgeGen(s, N * N, 60 * 60_000)).genned;
  } else {
    const area = { x0: 0, z0: 0, x1: N - 1, z1: N - 1 };
    for (const c of forceloadCmds(area, "add")) await s.rcon!.cmd(c);
    await waitAllLoaded(s, area, 60 * 60_000);
  }
  const genS = (performance.now() - g0) / 1000, cpuS = (cpuUs(s, cg) - cpu0) / 1e6, peakMb = memPeakMb(s, cg);
  let profile: ReturnType<typeof summariseProfile> | undefined;
  if (ap) {
    await $`${ap.bin} stop -o collapsed -f ${profFile} ${s.pid}`.quiet();
    profile = summariseProfile(profFile, GEN_STAGES);
    for (const st of profile.stages) log(`  ${st.stage.padEnd(34)} ${String(st.cpuS).padStart(7)} CPU s  ${String(st.pct).padStart(5)}%`);
    log(`  top code by owner (self time): ${profile.owners.slice(0, 12).map((o) => `${o.owner} ${o.pct}%`).join(", ")}`);
  }
  await s.stop();
  const row = { at: new Date().toISOString(), server: l.label, round, chunks: N * N, seed: a.seed, genMethod: l.gen, ...(genned !== undefined ? { genned } : {}), startS: +startS.toFixed(1), genS: +genS.toFixed(2), cpuS: +cpuS.toFixed(1), peakMb, loadBefore: load0, cores: navigator.hardwareConcurrency, jvmArgs: l.jvmArgs, launch: l.launch.join(" "), ...(profile ? { profile } : {}), ...(startup ? { startup } : {}) };
  appendFileSync(join(ROOT, "results", `chunks-${new Date().toISOString().slice(0, 10)}.jsonl`), JSON.stringify(row) + "\n");
  log(`${l.label} round ${round}: start ${row.startS} s, ${N * N} chunks in ${row.genS} s (${l.gen}), ${row.cpuS} s CPU, peak ${peakMb} MB`);
  if (!a["keep-run"]) rmSync(dir, { recursive: true, force: true });
  return row;
}

try {
  const launches = [];
  for (const spec of a.server!) launches.push(await launchFor(spec));
  await waitForQuietBox(log, !!a["no-wait"]);
  const rows = [];
  for (let r = 1; r <= ROUNDS; r++) for (const l of launches) rows.push(await runOnce(l, r));
  console.log(`\n| server | rounds | start s | ${N * N} chunks s | CPU s | peak MB |\n| --- | --- | --- | --- | --- | --- |`);
  const med = (xs: number[]) => { const s = [...xs].sort((x, y) => x - y); return s[Math.floor(s.length / 2)]; };
  for (const l of launches) {
    const rs = rows.filter((x) => x.server === l.label);
    console.log(`| ${l.label} | ${rs.length} | ${med(rs.map((x) => x.startS))} | ${med(rs.map((x) => x.genS))} (${rs.map((x) => x.genS).join(", ")}) | ${med(rs.map((x) => x.cpuS))} | ${med(rs.map((x) => x.peakMb))} |`);
  }
} finally {
  await runCleanups();
  releaseBox();
}
