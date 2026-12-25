// Shared by bench.ts and oracle.ts: get a target's server files (and mods) and start the server with the measuring
// probe and any extra agent/JVM args. Every target's run dir gets its files the same way, as a hard-linked tree
// (tools/lib/proc.ts linkTree), never a symlink.
import { existsSync, mkdirSync, readdirSync, readFileSync, statSync, watch, linkSync, cpSync } from "node:fs";
import { join, basename, dirname } from "node:path";
import type { Target } from "../targets.ts";
import { ROOT, vanilla, forge, jdk, agentJar, resolveMods, modFiles } from "./fetch.ts";
import { packLaunchInfo } from "./pack.ts";
import { Server, freePort } from "./server.ts";
import { linkTree } from "./proc.ts";
import type { Run } from "./run.ts";

export interface Prepared {
  launch: string[];
  mappings?: string;
  tsrg?: string;
  mods: string[];
  jvmArgs?: string[]; // extra JVM args appended after the probe agent (a pack's own @user_jvm_args.txt)
  prepareDir?: (dir: string) => Promise<void>; // fills a run/template dir with the server's files before startServer
  packSrc?: string;
  packProps?: Record<string, string>;
  memoryMaxMb?: number;
}

export async function prepareServer(t: Target): Promise<Prepared> {
  if (t.loader === "vanilla") {
    const v = await vanilla(t.mc);
    return { launch: ["-jar", v.jar, "nogui"], mappings: v.mappings, tsrg: undefined, mods: [] };
  }
  if (t.packSrc) {
    // A pack run gets the whole server folder (hard-linked, see tools/lib/pack.ts), so mods and libraries/
    // are already in the run dir when prepareDir has run.
    const info = await packLaunchInfo(t.packSrc, { java: t.java });
    if (info.gen !== "forceload" || !info.argsFileRel) throw new Error(`${t.packSrc}: not a modern loader pack (no unix_args.txt under libraries/); bench targets need one`);
    const modsDir = join(t.packSrc, "mods");
    const mods = existsSync(modsDir) ? readdirSync(modsDir).filter((f) => f.endsWith(".jar")).sort().map((f) => join(modsDir, f)) : [];
    const v = await vanilla(t.mc);
    return {
      launch: [`@${info.argsFileRel}`, "nogui"], mappings: v.mappings, tsrg: undefined, mods,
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
  // libraries/ comes in as a hard-linked tree like a pack's (it was a symlink: the class of bug pack.ts fixed for mods/)
  return { launch: [`@${join(f.dir, "user_jvm_args.txt")}`, `@${f.argsFile}`, "nogui"], mappings: f.mappings, tsrg, mods, prepareDir: async (dir) => linkTree(join(f.dir, "libraries"), join(dir, "libraries")) };
}

export interface StartOpts { id: string; t: Target; prep: Prepared; dir: string; extraJvm: string[]; probeOut: string; properties: Record<string, string | number | boolean>; cpus: number; strace?: string }

/** Ends a --strace run's tracing before the server stops: SIGINT makes strace detach and write its -c table, and the
 * JVM then saves and stops untraced (traced, vanilla's save outran the 90 s stop and the scope kill lost the table). */
export async function detachStrace(s: Server, file: string, log: (m: string) => void) {
  const pid = (s.child?.pids() ?? []).find((p) => { try { return readFileSync(`/proc/${p}/comm`, "utf8").trim() === "strace"; } catch { return false; } });
  if (!pid) return log("strace: no strace process in the server's group");
  process.kill(pid, "SIGINT");
  const has = () => existsSync(file) && statSync(file).size > 0;
  for (let i = 0; i < 30 && !has(); i++) {
    await new Promise<void>((res) => { const w = watch(dirname(file), () => { w.close(); clearTimeout(t); res(); }); const t = setTimeout(() => { w.close(); res(); }, 1000); }); // watch-run: ok (strace writes its table once, on detach)
  }
  log(has() ? `strace detached, table in ${file}` : "strace: no table after 30 s");
}

export async function startServer(run: Run, o: StartOpts) {
  const port = await freePort();
  const probe = await agentJar("server-probe", "mchyper.probe.Probe");
  if (o.prep.mods.length) {
    mkdirSync(join(o.dir, "mods"), { recursive: true });
    for (const m of o.prep.mods) { const d = join(o.dir, "mods", basename(m)); if (!existsSync(d)) { try { linkSync(m, d); } catch { cpSync(m, d); } } }
  }
  const java = jdk(o.t.java);
  const s = new Server(run, {
    // --strace (diagnostic only): ptrace_scope=1 lets strace trace only its descendants, so it launches the JVM; seccomp-bpf
    // stops only on the listed socket/epoll calls, and -c writes per-syscall totals for the whole run to o.strace
    id: o.id, dir: o.dir, java: o.strace ? "/usr/bin/strace" : java,
    jvmArgs: [...(o.strace ? ["-f", "--seccomp-bpf", "-c", "-o", o.strace, "-e", "trace=read,write,readv,writev,recvfrom,sendto,recvmsg,sendmsg,epoll_wait,epoll_pwait,io_uring_enter", java] : []),
      `-Xms${o.t.heapMb}M`, `-Xmx${o.t.heapMb}M`, `-javaagent:${probe}=out=${o.probeOut}`, ...(o.prep.jvmArgs ?? []), ...o.extraJvm],
    launch: o.prep.launch, port, rconPort: port + 1,
    properties: { "level-seed": o.t.seed, "max-players": 500, "spawn-protection": 0, "enforce-secure-profile": false, "max-tick-time": -1, ...o.properties },
    cpuQuotaPct: Math.round(o.cpus * 100), memoryMaxMb: o.prep.memoryMaxMb ?? o.t.heapMb + 3072,
  });
  await s.start();
  return s;
}
