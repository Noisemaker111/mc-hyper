// The machine layer: what this machine is (worked out once, in milliseconds) and a preflight every tool runs before the
// box lease and before any download. Preflight collects every problem it finds and fails with all of them at once,
// each with its fix, so a fresh VM, a bare container or a worker's worktree fails in seconds naming the cause instead of
// an hour in (docs/HISTORY.md Stage 0, root cause 1: each tool used to discover the machine on its own, mid-run).
import { existsSync, readFileSync, statfsSync, mkdirSync, readdirSync } from "node:fs";
import { availableParallelism, homedir, hostname, release, totalmem } from "node:os";
import { createHash } from "node:crypto";
import { join, dirname } from "node:path";
import { BUN_VERSION, NotPinned, jdkPin, vanillaPin, packPin, vanillaUrl } from "./manifest.ts";

export const ROOT = join(import.meta.dir, "..", "..");
/** Shared download cache of every worktree (server jars, loaders, worlds, agents). */
export const CACHE = process.env.MCHYPER_CACHE ?? join(homedir(), ".mmt", "mc-hyper");
/** JDKs live where mmt keeps them (~/Projects/modding-accelerator), so both tools share one download. */
export const JDKS = join(homedir(), ".mmt", "jdks");
/** Installed modpack servers (`pack:<name>`). */
export const PACKS = join(homedir(), ".mmt", "packs");
/** Where result rows go: results/ in the checkout, or MCHYPER_RESULTS (CI and smoke runs keep theirs out of git). */
export const RESULTS = process.env.MCHYPER_RESULTS ?? join(ROOT, "results");

/** A program on PATH as it is now. Bun.which without a PATH reads the PATH the process started with, so a program
 * installed mid-run (rustup's ~/.cargo/bin, added by installMissing) stayed "missing" and agent-ab failed preflight
 * after Rust installed (2026-12-14). Every PATH lookup in tools/ goes through here (tools/lib/lint.test.ts). */
export const which = (bin: string) => Bun.which(bin, { PATH: process.env.PATH ?? "" });

export interface Machine {
  id: string; // hostname + a short hash of /etc/machine-id: two VMs with the same hostname stay apart
  host: string;
  cpu: string;
  cores: number;
  memGb: number;
  kernel: string;
  systemd: boolean; // a systemd user session: servers run in capped `systemd-run --user --scope` units
  container: boolean;
  bun: string;
  job: string | null; // MCHYPER_JOB (tools/job.ts) or compute's COMPUTE_JOB_ID: rows of one job compare with each other only
  place: string | null; // compute's COMPUTE_PLACE
  load1: number;
}

const read = (f: string) => { try { return readFileSync(f, "utf8"); } catch { return ""; } };

let cached: Machine | undefined;
export function machine(): Machine {
  if (cached) return { ...cached, load1: loadavg() };
  const mid = read("/etc/machine-id").trim();
  const cpu = read("/proc/cpuinfo").match(/^model name\s*:\s*(.+)$/m)?.[1]?.trim() ?? "unknown";
  // a container's memory limit is its cgroup's memory.max, not the host's MemTotal
  const cgMax = Number(read(`/sys/fs/cgroup${ownCgroup()}/memory.max`).trim());
  const mem = Number.isFinite(cgMax) && cgMax > 0 ? Math.min(cgMax, totalmem()) : totalmem();
  cached = {
    id: `${hostname()}-${createHash("sha1").update(mid || hostname()).digest("hex").slice(0, 8)}`,
    host: hostname(), cpu, cores: availableParallelism(), memGb: +(mem / 2 ** 30).toFixed(1), kernel: release(),
    systemd: hasUserSystemd(), container: existsSync("/.dockerenv") || existsSync("/run/.containerenv") || /docker|containerd|kubepods/.test(read("/proc/1/cgroup")),
    bun: Bun.version, job: process.env.MCHYPER_JOB ?? process.env.COMPUTE_JOB_ID ?? null, place: process.env.COMPUTE_PLACE ?? null,
    load1: loadavg(),
  };
  return cached;
}

export const loadavg = () => Number(read("/proc/loadavg").split(" ")[0]) || 0;
export const ownCgroup = () => read("/proc/self/cgroup").match(/^0::(.*)$/m)?.[1]?.trim() ?? "";

function hasUserSystemd(): boolean {
  if (process.env.MCHYPER_NO_SYSTEMD) return false; // lets the build host rehearse the VM/container path
  if (!which("systemd-run") || !which("systemctl")) return false;
  try { return Bun.spawnSync(["systemctl", "--user", "show-environment"], { stdout: "ignore", stderr: "ignore" }).exitCode === 0; } catch { return false; }
}

export const describeMachine = (m: Machine) =>
  `${m.id}: ${m.cores}x ${m.cpu}, ${m.memGb} GB, ${m.systemd ? "systemd scopes" : m.container ? "container, process groups" : "process groups"}, load ${m.load1}, bun ${m.bun}${m.job ? `, job ${m.job}` : ""}`;

/**
 * Whether this process may create an io_uring, asked the only reliable way: one io_uring_setup(2) through libc, then
 * close. Kernel config, kernel.io_uring_disabled and a seccomp filter (Docker's default profile answers EPERM; so did
 * the bare-container CI rehearsal, 2026-12-14) all look the same from outside, so the reason is worked out after.
 */
export function ioUring(): { ok: true } | { ok: false; why: string } {
  const nr = process.arch === "x64" || process.arch === "arm64" ? 425 : 0; // io_uring_setup, same number on both since 5.1
  if (!nr) return { ok: false, why: `io_uring probe not written for ${process.arch}` };
  const { dlopen, FFIType, ptr, read: mem } = require("bun:ffi") as typeof import("bun:ffi");
  const libc = dlopen(process.platform === "linux" ? "libc.so.6" : "libc.dylib", {
    syscall: { args: [FFIType.i64, FFIType.i64, FFIType.ptr], returns: FFIType.i64 },
    close: { args: [FFIType.i32], returns: FFIType.i32 },
    __errno_location: { args: [], returns: FFIType.ptr },
  });
  try {
    const params = new Uint8Array(120); // struct io_uring_params, zeroed
    const fd = Number(libc.symbols.syscall(nr, 1, ptr(params)));
    if (fd >= 0) { libc.symbols.close(fd); return { ok: true }; }
    const errno = mem.i32(libc.symbols.__errno_location()!, 0);
    const disabled = read("/proc/sys/kernel/io_uring_disabled").trim();
    const seccomp = read("/proc/self/status").match(/^Seccomp:\s*(\d)/m)?.[1];
    const why = errno === 38 ? "the kernel has no io_uring (ENOSYS)"
      : disabled === "2" ? "kernel.io_uring_disabled = 2"
      : disabled === "1" ? "kernel.io_uring_disabled = 1 and this user is not in kernel.io_uring_group"
      : seccomp === "2" ? "a seccomp filter blocks it (Docker's default profile does; start the container with --security-opt seccomp=unconfined)"
      : `io_uring_setup failed with errno ${errno}`;
    return { ok: false, why };
  } finally { libc.close(); }
}

/** Free GB on the filesystem holding `path` (its nearest existing parent). */
export function freeGb(path: string): number {
  let p = path;
  while (!existsSync(p) && dirname(p) !== p) p = dirname(p);
  const s = statfsSync(p);
  return (s.bavail * s.bsize) / 1e9;
}

/** The release name of a JDK directory (`jdk-21.0.13.1+2`, `jdk8u514-b01`), from its `release` file. */
export function jdkReleaseOf(dir: string): string | undefined {
  const rel = read(join(dir, "release"));
  const rt = rel.match(/^JAVA_RUNTIME_VERSION="([^"]+)"/m)?.[1];
  if (rt) return `jdk-${rt.replace(/-LTS$/, "")}`;
  const full = rel.match(/^FULL_VERSION="1\.8\.0_(\d+)-(b\d+)"/m);
  return full ? `jdk8u${full[1]}-${full[2]}` : undefined;
}

/** The java binary of the pinned JDK release for `major` if this machine has it (mmt's layout, flat or nested). */
export function findPinnedJdk(major: number): string | undefined {
  const want = jdkPin(major).release, java = process.platform === "win32" ? "java.exe" : "java";
  if (!existsSync(JDKS)) return undefined;
  for (const d of readdirSync(JDKS)) {
    if (d.includes(".part-")) continue; // an install in progress (fetch.ts unpacks beside the target, then renames)
    const dir = join(JDKS, d);
    for (const home of [dir, ...(existsSync(dir) ? (() => { try { return readdirSync(dir).map((x) => join(dir, x)); } catch { return []; } })() : [])])
      if (jdkReleaseOf(home) === want && existsSync(join(home, "bin", java))) return join(home, "bin", java);
  }
  return undefined;
}

export class PreflightError extends Error {
  constructor(public tool: string, public problems: string[], public missing: string[] = []) {
    super(`${tool} cannot run on this machine:\n${problems.map((p) => `  - ${p}`).join("\n")}`);
  }
}

/** What a tool needs before it may start. Everything is checked without downloading anything. */
export interface Needs {
  bins?: string[]; // executables on PATH
  diskGb?: number; // free space for run folders (.runs) and downloads (the cache), beyond the downloads counted below
  memGb?: number; // RAM the run needs (a server's MemoryMax)
  jdks?: number[]; // JDK majors: present at the pinned release, or downloadable (curl + tar, ~0.2 GB each)
  vanilla?: string[]; // Minecraft versions whose jars it fetches (must be pinned)
  packs?: string[]; // `pack:` names (pinned) it installs when missing
  files?: { path: string; what: string; fix: string }[]; // inputs that must already exist
  cargo?: boolean; // builds Rust
  check?: () => string[] | Promise<string[]>; // tool-specific checks, each returned string a problem with its fix
}

/** The host a download comes from, taken from the very URL fetch.ts downloads (the first Colab run checked
 * api.adoptium.net and piston-meta while JDKs come from github.com and jars from piston-data). */
const hostOf = (url: string) => new URL(url).origin + "/";

/** Seconds-long checks before the lease or any download. Throws PreflightError listing every problem with its fix. */
export async function preflight(tool: string, needs: Needs = {}): Promise<Machine> {
  const m = machine();
  const problems: string[] = [];
  if (Bun.version !== BUN_VERSION)
    problems.push(`bun ${Bun.version} runs this, tools/manifest.toml pins ${BUN_VERSION}: curl -fsSL https://bun.sh/install | bash -s bun-v${BUN_VERSION}`);
  const bins = new Set(needs.bins ?? []);
  let downloadGb = 0;
  const hosts = new Set<string>();
  for (const major of needs.jdks ?? []) {
    try {
      if (!findPinnedJdk(major)) { bins.add("curl").add("tar"); downloadGb += 0.6; hosts.add(hostOf(jdkPin(major).url)); }
    } catch (e) { problems.push((e as Error).message); }
  }
  for (const mc of needs.vanilla ?? []) {
    try {
      vanillaPin(mc);
      if (!existsSync(join(CACHE, "vanilla", mc, "server.jar"))) { downloadGb += 0.1; hosts.add(hostOf(vanillaUrl("0", "server.jar"))); }
    } catch (e) { problems.push((e as Error).message); }
  }
  for (const name of needs.packs ?? []) {
    try {
      const p = packPin(name);
      if (!existsSync(join(PACKS, name, "server"))) { bins.add("curl").add("unzip"); downloadGb += ((p.size ?? 2e9) / 1e9) * 4; hosts.add(hostOf(p.url)); }
    } catch (e) { problems.push((e as Error).message); }
  }
  if (needs.cargo) bins.add("cargo").add("cc"); // rustc links through the system C compiler: a bare image has cargo from rustup but no cc
  const missing = [...bins].filter((b) => !which(b));
  for (const b of missing) problems.push(`\`${b}\` is not on PATH${INSTALL[b] ? `: ${installHint(b)}` : ""}`);
  for (const f of needs.files ?? []) if (!existsSync(f.path)) problems.push(`${f.what} not found at ${f.path}: ${f.fix}`);
  const wantGb = (needs.diskGb ?? 1) + downloadGb;
  for (const [what, dir] of [["run folders", join(ROOT, ".runs")], ["the download cache", CACHE]] as const) {
    const free = freeGb(dir);
    if (free < wantGb) problems.push(`${free.toFixed(1)} GB free for ${what} (${dir}), this run needs ~${wantGb.toFixed(1)} GB: delete kept run folders (.runs/) or old caches`);
  }
  if (needs.memGb && m.memGb < needs.memGb) problems.push(`${m.memGb} GB RAM here, this run needs ${needs.memGb} GB: run it with compute --need quiet,cpu:${Math.ceil(needs.memGb)}g`);
  try { mkdirSync(join(ROOT, ".runs"), { recursive: true }); mkdirSync(CACHE, { recursive: true }); }
  catch (e) { problems.push(`cannot create ${join(ROOT, ".runs")} or ${CACHE}: ${(e as Error).message}`); }
  if (needs.check) problems.push(...(await needs.check()));
  // network last, and only when something has to be downloaded: one HEAD per host, in parallel
  if (hosts.size && !problems.length) {
    // a definite failure (no DNS answer, refused, TLS) stops the run; a slow answer is not proof of anything (a cold
    // Colab VM's first connection), so it is named and the download itself decides
    const res = await Promise.all([...hosts].map(async (h) => {
      try { await fetch(h, { method: "HEAD", signal: AbortSignal.timeout(8000) }); return ""; }
      catch (e) {
        const err = e as Error;
        if (err.name === "TimeoutError" || err.name === "AbortError") { process.stderr.write(`[preflight] note: ${h} did not answer a HEAD within 8 s; continuing, the download will tell\n`); return ""; }
        return `${h} is unreachable (${err.message}) and this run has to download from it`;
      }
    }));
    problems.push(...res.filter(Boolean));
  }
  if (problems.length) throw new PreflightError(tool, [...new Set(problems)], missing); // a pin a tool and preflight both read is one problem
  return m;
}

/** How each program a tool may need gets onto an Ubuntu machine (the CI container, compute's GCP image). */
const INSTALL: Record<string, { apt?: string[]; rustup?: true; why?: string }> = {
  curl: { apt: ["curl", "ca-certificates"] }, tar: { apt: ["tar"] }, unzip: { apt: ["unzip"] }, git: { apt: ["git"] },
  jq: { apt: ["jq"] }, bash: { apt: ["bash"] }, cargo: { rustup: true }, cc: { apt: ["gcc", "libc6-dev"], why: "cargo links Rust binaries with it" },
};
const installHint = (b: string) => {
  const i = INSTALL[b];
  return `${i.apt ? `apt-get install -y ${i.apt.join(" ")}` : "curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal"}${i.why ? ` (${i.why})` : ""}`;
};

/**
 * Installs missing programs, only where that is the machine's purpose: a container, a compute job's own VM or CI (never
 * the shared build host, whose packages are Jon's), as root or with passwordless sudo. Returns what it could not install.
 * The same apt and rustup lines modding-accelerator's .github/workflows/portable.yml runs on its bare runners.
 */
export function installMissing(bins: string[], log: (m: string) => void): string[] {
  const m = machine();
  const disposable = m.container || !!m.place || !!process.env.CI;
  const sudo = process.getuid?.() === 0 ? [] : Bun.spawnSync(["sudo", "-n", "true"], { stderr: "ignore" }).exitCode === 0 ? ["sudo", "-n"] : null;
  if (!disposable || !sudo || !which("apt-get")) {
    log(`not installing ${bins.join(", ")} here (${!disposable ? "a shared machine: install them yourself" : !sudo ? "no root or passwordless sudo" : "no apt-get"})`);
    return bins;
  }
  const apt = [...new Set(bins.flatMap((b) => INSTALL[b]?.apt ?? []))];
  if (bins.includes("cargo") && !which("curl")) apt.push("curl", "ca-certificates");
  if (bins.includes("cargo") && !bins.includes("cc") && !which("cc")) apt.push("gcc", "libc6-dev");
  const env = { ...process.env, DEBIAN_FRONTEND: "noninteractive" };
  if (apt.length) {
    log(`installing ${apt.join(" ")} (apt)`);
    for (const argv of [["apt-get", "update", "-qq"], ["apt-get", "install", "-y", "-qq", "--no-install-recommends", ...apt]])
      if (Bun.spawnSync([...sudo, ...argv], { env, stdout: "ignore", stderr: "inherit" }).exitCode !== 0) return bins;
  }
  if (bins.includes("cargo")) {
    log("installing Rust (rustup, minimal profile)");
    const r = Bun.spawnSync(["sh", "-c", "curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal"], { env, stdout: "ignore", stderr: "inherit" });
    if (r.exitCode !== 0) return bins;
    process.env.PATH = `${join(process.env.HOME ?? "/root", ".cargo", "bin")}:${process.env.PATH}`;
  }
  return bins.filter((b) => !which(b));
}

export { NotPinned };
