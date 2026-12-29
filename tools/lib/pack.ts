// Shared modpack-server handling for chunks.ts, bench.ts and the bot join-check: a pack is an installed server
// folder (its own user_jvm_args.txt and loader unix_args.txt, exactly as its run.sh launches it) or a server-files
// pinned pack name (tools/manifest.toml [packs]) downloaded, checked and installed once into ~/.mmt/packs/<name>.
// Every run gets the whole folder as a hard-linked tree (no extra disk, a fresh world); config/, kubejs/ and scripts/
// are real copies, because mods and scripts write into them. Not symlinks: with mods/ symlinked, NeoForge 21.1 could
// not read a mod mixin config through it and the server stopped at start. The JDK is the one Mojang ships the pack's
// Minecraft version with (tools/manifest.toml), never a per-loader constant.
import { existsSync, mkdirSync, cpSync, rmSync, readFileSync, readdirSync, statSync } from "node:fs";
import { join, resolve, basename } from "node:path";
import { jdk, forgeLatest, download, javaForMc } from "./fetch.ts";
import { packPin, loaderPin, manifest, NotPinned } from "./manifest.ts";
import { PACKS } from "./machine.ts";
import { exec, linkTree } from "./proc.ts";

const log = (m: string) => console.error(`[pack ${new Date().toLocaleTimeString("en-US", { hour12: false })}] ${m}`);
export const home = (p: string) => resolve(p.replace(/^~(?=\/)/, process.env.HOME!));

export interface PackOpts { java?: number; heap?: string }

export interface PackLaunchInfo {
  src: string;
  labelBase: string; // chunks.ts label without a variant suffix: the pack name under packs/, else its parent folder name
  gen: "forceload" | "forge-gen";
  loader: "neoforge" | "forge";
  mc?: string; // Minecraft version (modern: --fml.mcVersion in the loader args file; legacy: the forge jar name)
  javaMajor: number;
  heapMb?: number; // parsed from the pack's user_jvm_args.txt (-Xmx), when it has one
  userJvmArgs?: string; // absolute path of the pack's user_jvm_args.txt (modern packs)
  argsFileRel?: string; // loader args file, relative to the pack folder (modern packs)
  legacyJar?: string; // forge-<mc>-<ver>.jar at the pack root (tweaker-era packs)
  jvmArgsBase: string[]; // the pack's own JVM args (what chunks.ts runs with, before any caller extras)
  levelType: string;
  packProps: Record<string, string>;
  memoryMaxMb: number;
  prepare: (dir: string) => Promise<void>;
}

/** Dotted-version compare: -1/0/1 for a<b, a=b, a>b (missing parts are 0). */
export const verCmp = (x: string, y: string) => { const a = x.split(".").map(Number), b = y.split(".").map(Number); for (let i = 0; i < Math.max(a.length, b.length); i++) { const d = (a[i] || 0) - (b[i] || 0); if (d) return Math.sign(d); } return 0; };
/** The tweaker-launcher Forge era (Forge <1.13) runs its installer and its forge-<mc>-<ver>.jar on Java 8; 1.13+ Forge
 * and NeoForge install into libraries/ with a unix_args.txt and run on a modern JDK. */
export const isLegacyMc = (mc: string) => verCmp(mc, "1.13") < 0;
export const heapMbOf = (args: string) => { const m = args.match(/-Xmx(\d+)([KMG])?/i); return m ? Number(m[1]) * ({ k: 1 / 1024, m: 1, g: 1024, "": 1 / 1048576 }[(m[2] ?? (Number(m[1]) > 65536 ? "M" : "")).toLowerCase()] ?? 1) : undefined; };

/** A pack's own server.properties, generation-relevant keys only (the caller owns port, seed, RCON, online-mode, ...). */
export function packServerProps(src: string): Record<string, string> {
  const f = join(src, "server.properties");
  if (!existsSync(f)) return {};
  const keep = new Set(["level-type", "difficulty", "generate-structures", "enable-command-block", "view-distance"]);
  const out: Record<string, string> = {};
  for (const line of readFileSync(f, "utf8").split("\n")) { const m = line.match(/^([a-z0-9-]+)\s*=\s*(.*)$/); if (m && keep.has(m[1])) out[m[1]] = m[2].trim(); }
  return out;
}

/** The launchable tweaker-era jar at a server root (the installer's forge-<mc>-<ver>.jar), newest version first. A
 * -universal/-installer/-src jar is not a launcher: the root jar's manifest is what `java -jar` runs. */
export function legacyForgeJar(dir: string): string | undefined {
  if (!existsSync(dir)) return undefined;
  const jars = readdirSync(dir).filter((f) => /^forge-\d+\.\d+.*\.jar$/.test(f) && !/-(installer|universal|src|ch)\.jar$/.test(f));
  return jars.sort((x, y) => verCmp(y.replace(/^forge-([\d.]+)-.*$/, "$1"), x.replace(/^forge-([\d.]+)-.*$/, "$1")))[0];
}

/** The Minecraft version a pack's mods declare (majority mcversion across mods/*.jar mcmod.info), e.g. "1.12.2". */
export async function packMcVersion(server: string): Promise<string> {
  const mods = join(server, "mods");
  const votes = new Map<string, number>();
  if (existsSync(mods)) for (const f of readdirSync(mods).filter((f) => f.endsWith(".jar"))) {
    const p = Bun.spawn(["unzip", "-p", join(mods, f), "mcmod.info"], { stdout: "pipe", stderr: "ignore" });
    const txt = await new Response(p.stdout).text();
    await p.exited;
    for (const m of txt.matchAll(/"mcversion"\s*:\s*"([^"]+)"/g)) { const v = m[1].trim().replace(/^\[/, "").replace(/\]$/, "").trim(); if (/^\d+\.\d/.test(v)) votes.set(v, (votes.get(v) ?? 0) + 1); }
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
  const url = `https://maven.minecraftforge.net/net/minecraftforge/forge/${mc}-${forgeVer}/${name}`;
  let pin;
  try { pin = loaderPin(`forge-${mc}-${forgeVer}`); }
  catch { throw new NotPinned(`loader installer forge-${mc}-${forgeVer} (the pack ships none)`, `pin it with: bun tools/pin.ts loader forge-${mc}-${forgeVer} ${url}`); }
  if (!existsSync(join(server, name))) { log(`no Forge installer in the pack files; fetching ${name} for Minecraft ${mc}`); await download(pin.url, join(server, name), pin); }
  return name;
}

/** Runs a loader installer in the pack dir, as a host does. Tweaker-era installers take the target path as an argument
 * and run on Java 8; modern ones install into the working directory. */
export async function runPackInstaller(server: string, installer: string, optJava?: number) {
  const mc = installerMc(installer);
  const legacy = mc !== undefined && isLegacyMc(mc);
  // the installer runs on the JDK of the Minecraft version it installs; an installer whose version cannot be read
  // from its name runs on the newest pinned JDK (modern installers run on any newer JDK)
  const javaMajor = optJava ?? (mc ? javaForMc(mc) : Math.max(...Object.keys(manifest.jdk).map(Number)));
  log(`installing ${installer} on Java ${javaMajor}`);
  const install = Bun.spawn([jdk(javaMajor), "-jar", installer, "--installServer", ...(legacy ? [server] : [])], { cwd: server, stdout: Bun.file(join(server, "install.log")), stderr: "inherit" });
  if ((await install.exited) !== 0) throw new Error(`${installer} --installServer failed (exit ${install.exitCode}); see ${join(server, "install.log")}`);
}

/** The Minecraft version an installer installs: forge-<mc>-<ver>-installer.jar, or NeoForge's <minor>.<patch>.<build>
 * (neoforge-21.1.268 is Minecraft 1.21.1). */
export function installerMc(installer: string): string | undefined {
  const f = installer.match(/^forge-(\d+\.\d+(?:\.\d+)?)-/)?.[1];
  if (f) return f;
  const n = installer.match(/^neoforge-(\d+)\.(\d+)\.\d+/);
  if (n) return Number(n[2]) ? `1.${n[1]}.${n[2]}` : `1.${n[1]}`;
  return undefined;
}

/** Whether a folder is an installed pack server: a modern loader's unix_args.txt, or a tweaker-era forge-<mc>-<ver>.jar. */
const installed = (d: string) => existsSync(join(d, "libraries")) && (loaderArgsFile(d) !== undefined || legacyForgeJar(d) !== undefined);
const topOf = (server: string) => { const d = readdirSync(server); return d.length === 1 && statSync(join(server, d[0])).isDirectory() ? join(server, d[0]) : server; };

/** A pinned pack (tools/manifest.toml [packs]): its server-files zip is downloaded and sha256-checked once, unpacked to
 * ~/.mmt/packs/<name>/server, and the loader installer it ships (or names) is run there, as a host does. A pack zipped
 * inside one top folder is used from that folder. */
export async function packFromPin(name: string, opts: PackOpts = {}) {
  const pin = packPin(name);
  const base = join(PACKS, name);
  let server = join(base, "server");
  if (existsSync(server) && installed(topOf(server))) return topOf(server);
  rmSync(server, { recursive: true, force: true });
  mkdirSync(server, { recursive: true });
  const zip = join(base, "server-files.zip");
  log(`downloading ${pin.url}`);
  await download(pin.url, zip, pin);
  await exec(["unzip", "-q", "-o", zip, "-d", server]);
  rmSync(zip, { force: true });
  server = topOf(server);
  if (legacyForgeJar(server) && existsSync(join(server, "libraries"))) return server; // the pack ships a ready-to-run tweaker-era install
  // The installer the pack ships, or a pinned Forge/NeoForge installer when the pack ships a download script instead.
  let installer = readdirSync(server).find((f) => /(neoforge|forge)-.*-installer\.jar$/.test(f));
  if (!installer) {
    const hints = ["startserver.sh", "variables.txt", "run.sh"].filter((f) => existsSync(join(server, f))).map((f) => readFileSync(join(server, f), "utf8")).join("\n");
    if (/1\.20\.1/.test(hints) && /forge/i.test(hints)) {
      const pin = loaderPin("forge-1.20.1-47.4.28");
      installer = "forge-1.20.1-47.4.28-installer.jar";
      if (!existsSync(join(server, installer))) await download(pin.url, join(server, installer), pin);
    } else if (/21\.1\./.test(hints) && /neoforge/i.test(hints)) {
      const pin = loaderPin("neoforge-21.1.268");
      installer = "neoforge-21.1.268-installer.jar";
      if (!existsSync(join(server, installer))) await download(pin.url, join(server, installer), pin);
    } else {
      installer = await fetchLegacyInstaller(server);
    }
  }
  await runPackInstaller(server, installer, opts.java);
  return server;
}

/** The `pack:` spellings: `<name>` (pinned in tools/manifest.toml), `<name>=<url>` (the same, the URL must match the
 * pin), or a server folder (`~` expands). Returns the installed server folder. */
export async function resolvePack(arg: string, opts: PackOpts = {}): Promise<string> {
  const { name, url } = parsePackArg(arg);
  if (name === undefined) return home(arg);
  const pin = packPin(name);
  if (url && url !== pin.url) throw new Error(`pack:${arg}: tools/manifest.toml pins ${name} to ${pin.url}, not ${url}; pin another name with: bun tools/pin.ts pack <name> ${url}`);
  return packFromPin(name, opts);
}

/** `<name>` or `<name>=<url>` -> the pinned name; a path (has a /, starts with ~ or .) -> no name. */
export function parsePackArg(arg: string): { name?: string; url?: string } {
  const eq = arg.indexOf("=");
  if (eq > 0 && /^https?:\/\//.test(arg.slice(eq + 1))) return { name: arg.slice(0, eq), url: arg.slice(eq + 1) };
  if (/^https?:\/\//.test(arg)) throw new Error(`pack:${arg}: give the pack a name (pack:<name>, pinned with bun tools/pin.ts pack <name> <url>)`);
  if (arg.includes("/") || arg.startsWith("~") || arg.startsWith(".")) return {};
  return { name: arg };
}

/** The loader's unix_args.txt under libraries/ (NeoForge or Forge 1.17+), absolute, if installed. */
export function loaderArgsFile(src: string): string | undefined {
  const walk = (d: string, depth: number): string | undefined => {
    if (depth > 8) return undefined;
    let ents; try { ents = readdirSync(d, { withFileTypes: true }); } catch { return undefined; }
    for (const e of ents) {
      const p = join(d, e.name);
      if (e.isDirectory()) { const hit = walk(p, depth + 1); if (hit) return hit; }
      else if (e.name === "unix_args.txt" && /neoforge|minecraftforge/.test(p)) return p;
    }
    return undefined;
  };
  for (const sub of [["net", "neoforged"], ["net", "minecraftforge"]]) { const hit = walk(join(src, "libraries", ...sub), 0); if (hit) return hit; }
  return undefined;
}

/** Copies a pack's server folder into a run dir: the whole tree hard-linked, config//kubejs//scripts/ as real
 * copies (mods and scripts write into them), and no world/properties/logs carried over (the caller owns those). */
export function packPrepare(src: string): (dir: string) => Promise<void> {
  return async (dir: string) => {
    linkTree(src, dir);
    for (const d of ["config", "kubejs", "scripts"]) if (existsSync(join(src, d))) { rmSync(join(dir, d), { recursive: true }); cpSync(join(src, d), join(dir, d), { recursive: true }); }
    for (const f of ["world", "server.properties", "eula.txt", "logs", "crash-reports"]) rmSync(join(dir, f), { recursive: true, force: true });
  };
}

/** The Minecraft version a modern pack runs, from its loader args file (`--fml.mcVersion`), falling back to the
 * installed minecraft server jar folder under libraries/. */
export function packMcFromArgs(argsFileAbs: string, src: string): string | undefined {
  try {
    const m = readFileSync(argsFileAbs, "utf8").match(/--fml\.mcVersion\s+(\d+\.\d+(?:\.\d+)?)/);
    if (m) return m[1];
  } catch {}
  const mcDir = join(src, "libraries", "net", "minecraft", "server");
  if (existsSync(mcDir)) for (const d of readdirSync(mcDir)) { const m = d.match(/^(\d+\.\d+(?:\.\d+)?)(?:-|$)/); if (m) return m[1]; }
  return undefined;
}

export async function packLaunchInfo(srcIn: string, opts: PackOpts = {}): Promise<PackLaunchInfo> {
  const src = resolve(srcIn);
  const packProps = packServerProps(src);
  const labelBase = `${src.match(/\/packs\/([^/]+)\//)?.[1] ?? basename(resolve(src, ".."))}`;
  const prepare = packPrepare(src);
  const heap = opts.heap ?? "4G";
  const argsFile = loaderArgsFile(src);
  if (argsFile) {
    const mc = packMcFromArgs(argsFile, src);
    if (!mc && !opts.java) throw new Error(`${src}: cannot tell its Minecraft version (no --fml.mcVersion in ${argsFile}, no minecraft server jar under libraries/), so not its JDK; pass --java <major>`);
    const javaMajor = opts.java ?? javaForMc(mc!);
    const userArgs = join(src, "user_jvm_args.txt");
    const userTextRaw = existsSync(userArgs) ? readFileSync(userArgs, "utf8") : undefined;
    // Strip `#` comments before reading flags: pack files document an example `-Xmx3G` in a comment before the real one.
    const userText = userTextRaw?.split("\n").map((l) => l.replace(/#.*$/, "")).join("\n");
    const heapG = userText?.match(/-Xmx(\d+)G/i);
    const argsText = readFileSync(argsFile, "utf8");
    const loader = /\/neoforged\/neoforge\//.test(argsFile) || /--fml\.neoForgeVersion\b/.test(argsText) ? "neoforge" as const : "forge" as const;
    return {
      src, labelBase, gen: "forceload" as const, loader, mc, javaMajor,
      heapMb: userText ? heapMbOf(userText) : undefined, userJvmArgs: userText ? userArgs : undefined,
      argsFileRel: argsFile.slice(src.length + 1), levelType: packProps["level-type"] ?? "minecraft:normal", packProps,
      jvmArgsBase: [existsSync(userArgs) ? `@${userArgs}` : `-Xmx${heap}`],
      memoryMaxMb: (heapG ? Number(heapG[1]) : 8) * 1024 + 6144, prepare,
    };
  }
  // Tweaker-era Forge (pre-1.13): no unix_args.txt; the pack's own forge-<mc>-<ver>.jar is the launcher, on Java 8.
  // Java 8 has no @argfile expansion, so a shipped user_jvm_args.txt is read into plain flags; without one the
  // caller's heap applies, as it does for vanilla.
  const legacyJar = legacyForgeJar(src);
  if (!legacyJar) throw new Error(`${src}: no loader unix_args.txt under libraries/ and no legacy Forge launch jar (forge-<mc>-<ver>.jar) at its root (run the pack's installer with --installServer first; pack:<name>=<url> does this)`);
  const legacyMc = legacyJar.match(/^forge-(\d+\.\d+(?:\.\d+)?)-/)?.[1];
  const javaMajor = opts.java ?? javaForMc(legacyMc ?? "1.12.2");
  const userJvm = join(src, "user_jvm_args.txt");
  const packArgs = existsSync(userJvm) ? readFileSync(userJvm, "utf8").split("\n").map((l) => l.replace(/#.*$/, "").trim()).filter(Boolean).join(" ").split(/\s+/) : [`-Xmx${heap}`];
  return {
    src, labelBase, gen: "forge-gen" as const, loader: "forge", mc: legacyMc, javaMajor,
    heapMb: heapMbOf(packArgs.join(" ")), legacyJar, levelType: packProps["level-type"] ?? "DEFAULT", packProps,
    jvmArgsBase: packArgs, memoryMaxMb: (heapMbOf(packArgs.join(" ")) ?? heapMbOf(heap) ?? 4) * 1024 + 6144, prepare,
  };
}

