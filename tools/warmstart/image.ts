// What a warm-start checkpoint is and when it may be restored. A checkpoint is three things, all under one folder:
//   lower/    the pack's server folder as the server first saw it (hard-linked, read-only under the overlay)
//   fs/       every file the server wrote up to the checkpoint (the overlay's upper dir: world, logs, configs it rewrote)
//   ctl/      the console log and the server's /tmp (files the JVM or a mod keeps open there)
//   criu/     the process image (memory, threads, fds, the time namespace)
//   manifest.json  what it was made from, checked before every restore
// A restore is refused, with every reason named, when anything the image depends on changed: the pack's files (a mod,
// config, datapack or script edited since), the JDK, the container image (its libc is mapped into the JVM), or a CPU
// that lacks a feature the old one had (the JIT emitted code for those features: AVX-512 code on a CPU without it would
// crash, not just run slower). The kernel and core count may differ (CRIU handles the first; the second only sizes
// thread pools); both are reported.
import { existsSync, readdirSync, readFileSync, lstatSync, readlinkSync } from "node:fs";
import { join, relative } from "node:path";
import { createHash } from "node:crypto";
import { release, availableParallelism } from "node:os";
import { IMAGE } from "./box.ts";

const read = (f: string) => { try { return readFileSync(f, "utf8"); } catch { return ""; } };

export interface Manifest {
  version: 1;
  createdAt: string;
  name: string;
  pack: { src: string; label: string; files: number; fingerprint: string };
  jdk: { dir: string; release: string; fingerprint: string };
  containerImage: string;
  criu: string;
  kernel: string;
  cpu: { model: string; flags: string[]; cores: number };
  memoryMb: number;
  argv: string[];
  mc: string; // Minecraft version (the bots' protocol)
  port: number;
  seed: string;
  warm: Record<string, unknown>;
  dump: Record<string, unknown>;
  fds: FdReport;
  channels?: unknown; // NeoForge channel set the bots declare (tools/bot), when the pack has one
}

/** Paths that are the run's own state, not the pack's: never part of the pack fingerprint. */
const RUNTIME = new Set(["world", "logs", "crash-reports", "server.properties", "eula.txt", "usercache.json", "ops.json", "whitelist.json", "banned-ips.json", "banned-players.json"]);

/** A stat fingerprint of a tree (relative path, size, mtime, mode of every file and symlink): milliseconds for a pack's
 * ~10k files, and any edit, replacement, addition or removal changes it. */
export function treeFingerprint(root: string, skipTop = RUNTIME): { files: number; fingerprint: string } {
  const h = createHash("sha1");
  let files = 0;
  const walk = (d: string) => {
    for (const name of readdirSync(d).sort()) {
      const p = join(d, name);
      const rel = relative(root, p);
      if (d === root && skipTop.has(name)) continue;
      const st = lstatSync(p);
      if (st.isDirectory()) { walk(p); continue; }
      files++;
      h.update(`${rel}\0${st.size}\0${Math.floor(st.mtimeMs)}\0${st.mode}\0${st.isSymbolicLink() ? readlinkSync(p) : ""}\n`);
    }
  };
  walk(root);
  return { files, fingerprint: h.digest("hex") };
}

export function cpuFacts() {
  const info = read("/proc/cpuinfo");
  return {
    model: info.match(/^model name\s*:\s*(.+)$/m)?.[1]?.trim() ?? "unknown",
    flags: (info.match(/^flags\s*:\s*(.+)$/m)?.[1] ?? "").trim().split(/\s+/).sort(),
    cores: availableParallelism(),
  };
}

export function containerImageId(): string {
  const r = Bun.spawnSync(["docker", "image", "inspect", "-f", "{{.Id}}", IMAGE], { stdout: "pipe", stderr: "ignore" });
  return r.stdout.toString().trim();
}

export function criuVersion(): string {
  const r = Bun.spawnSync(["docker", "run", "--rm", IMAGE, "criu", "--version"], { stdout: "pipe", stderr: "ignore" });
  return r.stdout.toString().match(/Version:\s*(\S+)/)?.[1] ?? "";
}

/** Reasons this machine and pack may not restore the image (empty: it may), and notes that do not block. */
export function restoreChecks(m: Manifest, packSrc: string): { refuse: string[]; notes: string[] } {
  const refuse: string[] = [], notes: string[] = [];
  const pack = treeFingerprint(packSrc);
  if (pack.fingerprint !== m.pack.fingerprint)
    refuse.push(`the pack's files changed since the checkpoint (${m.pack.files} -> ${pack.files} files, fingerprint ${m.pack.fingerprint.slice(0, 10)} -> ${pack.fingerprint.slice(0, 10)}): its registries, configs and recipes in memory would not match a fresh boot; boot cold and take a new checkpoint`);
  if (!existsSync(m.jdk.dir)) refuse.push(`the JDK the image runs on is gone (${m.jdk.dir})`);
  else if (treeFingerprint(m.jdk.dir, new Set()).fingerprint !== m.jdk.fingerprint) refuse.push(`the JDK at ${m.jdk.dir} changed since the checkpoint`);
  const img = containerImageId();
  if (img !== m.containerImage) refuse.push(`container image ${IMAGE} is ${img.slice(7, 19) || "missing"}, the checkpoint ran in ${m.containerImage.slice(7, 19)} (its libc and loader are mapped into the JVM)`);
  const cpu = cpuFacts();
  const have = new Set(cpu.flags);
  const lacking = m.cpu.flags.filter((f) => !have.has(f));
  if (lacking.length) refuse.push(`this CPU lacks ${lacking.length} feature(s) the checkpoint's CPU had (${lacking.slice(0, 8).join(" ")}${lacking.length > 8 ? " ..." : ""}): code the JIT compiled for them would fault`);
  if (cpu.model !== m.cpu.model) notes.push(`CPU differs (${m.cpu.model} -> ${cpu.model}); its features are a superset`);
  if (cpu.cores !== m.cpu.cores) notes.push(`${m.cpu.cores} cores at the checkpoint, ${cpu.cores} here: the JVM keeps the thread pools it sized for ${m.cpu.cores}`);
  if (release() !== m.kernel) notes.push(`kernel ${m.kernel} -> ${release()}`);
  return { refuse, notes };
}

// ---------------- what the server holds open at the checkpoint ----------------

export interface FdReport {
  total: number;
  byKind: Record<string, number>;
  blockers: string[]; // anything a restore could not reopen: the checkpoint is refused
  notes: string[]; // handled classes worth knowing (connections that come back closed, inotify watches, deleted files)
}

/** Every fd and file mapping of the server process and what each class needs on restore. Paths are as the container
 * sees them: /mc (the overlay: its state is fs/ + lower/), /ws (ctl/), /tmp (ctl/tmp), the JDK and the container's own
 * system files (the same image on restore). Anything else would be missing on restore and is a blocker. */
export function scanFds(hostPid: number, jdkDir: string): FdReport {
  const byKind: Record<string, number> = {};
  const blockers: string[] = [], notes: string[] = [];
  const bump = (k: string) => { byKind[k] = (byKind[k] ?? 0) + 1; };
  const okPath = (p: string) => p.startsWith("/mc/") || p.startsWith("/ws/") || p.startsWith("/tmp/") || p.startsWith(jdkDir + "/") || /^\/(usr|lib|lib64|etc)\//.test(p) || /^\/dev\/(null|zero|u?random|full|tty)$/.test(p);
  // sockets by inode, from the process's own network namespace view
  const tcp = new Map<string, string>(); // inode -> state
  for (const f of ["tcp", "tcp6"]) for (const line of read(`/proc/${hostPid}/net/${f}`).split("\n").slice(1)) {
    const c = line.trim().split(/\s+/);
    if (c.length > 9) tcp.set(c[9], c[3] === "0A" ? "listen" : c[3] === "01" ? `established ${c[2]}` : `state ${c[3]}`);
  }
  const udp = new Set<string>();
  for (const f of ["udp", "udp6"]) for (const line of read(`/proc/${hostPid}/net/${f}`).split("\n").slice(1)) { const c = line.trim().split(/\s+/); if (c.length > 9) udp.add(c[9]); }
  const fdDir = `/proc/${hostPid}/fd`;
  let total = 0;
  for (const fd of readdirSync(fdDir)) {
    let target: string;
    try { target = readlinkSync(join(fdDir, fd)); } catch { continue; }
    total++;
    const sock = target.match(/^socket:\[(\d+)\]$/)?.[1];
    if (sock) {
      const st = tcp.get(sock);
      if (st === "listen") bump("tcp listen");
      else if (st?.startsWith("established")) { bump("tcp established"); notes.push(`fd ${fd}: TCP connection open (${st}); it comes back closed, like a dropped connection`); }
      else if (st) bump(`tcp ${st}`);
      else if (udp.has(sock)) bump("udp");
      else bump("unix or netlink socket");
      continue;
    }
    if (target.startsWith("pipe:")) { bump("pipe"); continue; }
    if (target.startsWith("anon_inode:")) {
      const k = target.slice("anon_inode:".length).replace(/[[\]]/g, "");
      bump(k);
      if (k === "inotify") notes.push(`fd ${fd}: inotify (a file watcher); CRIU re-adds its watches by file handle`);
      continue;
    }
    if (target.endsWith(" (deleted)")) { bump("deleted file"); notes.push(`fd ${fd}: ${target}: kept in the image (CRIU ghost file)`); continue; }
    if (!target.startsWith("/")) { bump(target.replace(/:.*$/, "")); continue; }
    bump(target.startsWith("/mc/") ? "server folder file" : target.startsWith("/ws/") ? "console" : target.startsWith("/tmp/") ? "tmp file" : target.startsWith(jdkDir) ? "JDK file" : "system file");
    if (!okPath(target)) blockers.push(`fd ${fd}: ${target} lives outside the server folder, /tmp and the JDK, so a restore could not reopen it`);
  }
  for (const line of read(`/proc/${hostPid}/maps`).split("\n")) {
    const path = line.trim().split(/\s+/).slice(5).join(" ");
    if (!path.startsWith("/") || okPath(path.replace(/ \(deleted\)$/, ""))) continue;
    blockers.push(`mapping ${path} lives outside the server folder, /tmp and the JDK`);
  }
  return { total, byKind, blockers: [...new Set(blockers)], notes: [...new Set(notes)] };
}
