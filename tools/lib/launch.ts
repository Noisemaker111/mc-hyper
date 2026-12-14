// Shared by bench.ts and oracle.ts: get a target's server files (and mods), wait for a quiet box, start the server
// with the measuring probe and any extra agent/JVM args, and resolve a unit's cgroup.
import { existsSync, mkdirSync, readdirSync, cpSync, readFileSync, statSync, watch } from "node:fs";
import { join, basename, dirname } from "node:path";
import { $ } from "bun";
import type { Target } from "../targets.ts";
import { ROOT, vanilla, forge, jdk, agentJar, resolveMods, modFiles } from "./fetch.ts";
import { packLaunchInfo } from "./pack.ts";
import { Server, freePort, scopePids } from "./server.ts";
import { boxCpu } from "./stats.ts";
import { acquireBox } from "./lock.ts";
export { releaseBox } from "./lock.ts";

export interface Prepared {
  launch: string[];
  links: Record<string, string>;
  mappings?: string;
  tsrg?: string;
  mods: string[];
  jvmArgs?: string[]; // extra JVM args appended after the probe agent (a pack's own @user_jvm_args.txt)
  prepareDir?: (dir: string) => Promise<void>; // packs only: populate a run/template dir with the pack folder before startServer; the caller owns ordering vs. world copies
  packSrc?: string;
  packProps?: Record<string, string>;
  memoryMaxMb?: number;
}

export async function prepareServer(t: Target): Promise<Prepared> {
  if (t.loader === "vanilla") {
    const v = await vanilla(t.mc);
    return { launch: ["-jar", v.jar, "nogui"], links: {}, mappings: v.mappings, tsrg: undefined, mods: [] };
  }
  if (t.packSrc) {
    // A pack run gets the whole server folder (hard-linked, see tools/lib/pack.ts), so mods and libraries/
    // are already in the run dir when prepareDir has run; nothing is symlinked.
    const info = await packLaunchInfo(t.packSrc, { java: t.java });
    if (info.gen !== "forceload" || !info.argsFileRel) throw new Error(`${t.packSrc}: not a modern loader pack (no unix_args.txt under libraries/); bench targets need one`);
    const modsDir = join(t.packSrc, "mods");
    const mods = existsSync(modsDir) ? readdirSync(modsDir).filter((f) => f.endsWith(".jar")).sort().map((f) => join(modsDir, f)) : [];
    const v = await vanilla(t.mc);
    return {
      launch: [`@${info.argsFileRel}`, "nogui"], links: {}, mappings: v.mappings, tsrg: undefined, mods,
      jvmArgs: info.userJvmArgs ? [`@${info.userJvmArgs}`] : [], prepareDir: info.prepare, packSrc: t.packSrc,
      packProps: info.packProps, memoryMaxMb: info.memoryMaxMb,
    };
  }
  const f = await forge(t.mc, t.forge!);
  const lockFile = join(ROOT, "tools", "targets", t.mods!);
  const lock = await resolveMods(lockFile, t.mc, "forge", (await Bun.file(lockFile).json()).roots);
  const mods = await modFiles(lock);
  const mcp = join(f.dir, "libraries", "de", "oceanlabs", "mcp", "mcp_config");
  const tsrg = readdirSync(mcp).map((d) => join(mcp, d, `mcp_config-${d}-mappings-merged.txt`)).find(existsSync);
  return { launch: [`@${join(f.dir, "user_jvm_args.txt")}`, `@${f.argsFile}`, "nogui"], links: { libraries: join(f.dir, "libraries") }, mappings: f.mappings, tsrg, mods };
}

export const cgroupOf = async (unit: string) => (await $`systemctl --user show -p ControlGroup --value ${unit}.scope`.quiet().nothrow().text()).trim();

/** Waits while another Minecraft server JVM (java ... nogui, e.g. another track's) runs, so runs never stack. */
/** The gate before a measured run: take the box lease (one bench/oracle/netbench run on the box at a time, held until
 * the caller's releaseBox() after its scopes stop), then wait for other server JVMs to end and the box to calm down.
 * skip (--no-wait) stacks deliberately: no lease, no waiting; ports are still reserved per process. */
export async function waitForQuietBox(log: (m: string) => void, skip = false) {
  if (skip) return;
  await acquireBox(log, `${process.argv.slice(1).join(" ").slice(0, 160)}`);
  for (let i = 0; ; i++) {
    const others = (await $`pgrep -a java`.quiet().nothrow().text()).split("\n").filter((l) => /^\d+ \S*\/java /.test(l) && / nogui\b/.test(l));
    if (!others.length) break;
    if (i === 0) log(`waiting for other Minecraft server JVMs to finish:\n  ${others.map((l) => l.slice(0, 160)).join("\n  ")}`);
    if (i > 360) throw new Error("other server JVMs still running after 60 min; rerun with --no-wait to stack anyway");
    await Bun.sleep(10_000);
  }
  // then for the box itself to be calm: the live ARK servers alone use ~1.5 cores, so wait (up to 20 min) while
  // everything else on the box together uses more than `maxBusyCores` over a 5 s sample
  const maxBusyCores = Number(process.env.MCHYPER_MAX_BUSY ?? 2.5);
  for (let i = 0; ; i++) {
    const a0 = boxCpu();
    await Bun.sleep(5000);
    const a1 = boxCpu();
    const cores = ((a1.busy - a0.busy) / (a1.total - a0.total)) * navigator.hardwareConcurrency;
    if (cores <= maxBusyCores) { if (i) log(`box calm (${cores.toFixed(1)} cores busy)`); return; }
    if (i === 0) log(`box busy (${cores.toFixed(1)} cores > ${maxBusyCores}); waiting for it to calm down`);
    if (i > 240) { log(`box still busy after 20 min (${cores.toFixed(1)} cores); running anyway, the run records it`); return; }
  }
}

export interface StartOpts { id: string; t: Target; prep: Prepared; dir: string; extraJvm: string[]; probeOut: string; properties: Record<string, string | number | boolean>; cpus: number; strace?: string }

/** Ends a --strace run's tracing before the server stops: SIGINT makes strace detach and write its -c table, and the
 * JVM then saves and stops untraced (traced, vanilla's save outran the 90 s stop and the scope kill lost the table). */
export async function detachStrace(unit: string, file: string, log: (m: string) => void) {
  const pid = (await scopePids(unit)).find((p) => { try { return readFileSync(`/proc/${p}/comm`, "utf8").trim() === "strace"; } catch { return false; } });
  if (!pid) return log("strace: no strace process in the scope");
  process.kill(pid, "SIGINT");
  const has = () => existsSync(file) && statSync(file).size > 0;
  for (let i = 0; i < 30 && !has(); i++) {
    await new Promise<void>((res) => { const w = watch(dirname(file), () => { w.close(); clearTimeout(t); res(); }); const t = setTimeout(() => { w.close(); res(); }, 1000); }); // watch-run: ok (strace writes its table once, on detach)
  }
  log(has() ? `strace detached, table in ${file}` : "strace: no table after 30 s");
}

export async function startServer(o: StartOpts) {
  const port = await freePort();
  const probe = await agentJar("probe", "mchyper.probe.Probe");
  if (o.prep.mods.length) {
    mkdirSync(join(o.dir, "mods"), { recursive: true });
    for (const m of o.prep.mods) { const d = join(o.dir, "mods", basename(m)); if (!existsSync(d)) cpSync(m, d); }
  }
  const s = new Server({
    // --strace (diagnostic only): ptrace_scope=1 lets strace trace only its descendants, so it launches the JVM; seccomp-bpf
    // stops only on the listed socket/epoll calls, and -c writes per-syscall totals for the whole run to o.strace
    id: o.id, dir: o.dir, java: o.strace ? "/usr/bin/strace" : jdk(o.t.java),
    jvmArgs: [...(o.strace ? ["-f", "--seccomp-bpf", "-c", "-o", o.strace, "-e", "trace=read,write,readv,writev,recvfrom,sendto,recvmsg,sendmsg,epoll_wait,epoll_pwait,io_uring_enter", jdk(o.t.java)] : []),
      `-Xms${o.t.heapMb}M`, `-Xmx${o.t.heapMb}M`, `-javaagent:${probe}=out=${o.probeOut}`, ...(o.prep.jvmArgs ?? []), ...o.extraJvm],
    launch: o.prep.launch, port, rconPort: port + 1,
    properties: { "level-seed": o.t.seed, "max-players": 500, "spawn-protection": 0, "enforce-secure-profile": false, "max-tick-time": -1, ...o.properties },
    cpuQuotaPct: Math.round(o.cpus * 100), memoryMaxMb: o.prep.memoryMaxMb ?? o.t.heapMb + 3072, links: o.prep.links,
  });
  await s.start();
  return s;
}
