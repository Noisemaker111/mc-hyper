// Shared modpack-server handling for chunks.ts, bench.ts and the bot join-check: a pack is an installed server
// folder (its own user_jvm_args.txt and loader unix_args.txt, exactly as its run.sh launches it) or a server-files
// zip URL downloaded and installed once into ~/.mmt/packs/<name>. Every run gets the whole folder as a hard-linked
// tree (no extra disk, a fresh world); config/, kubejs/ and scripts/ are real copies, because mods and scripts
// write into them. Not symlinks: with mods/ symlinked, NeoForge 21.1 could not read a mod mixin config through it
// and the server stopped at start. JDKs come from ~/.mmt/jdks (downloaded from Adoptium when missing).
import { existsSync, mkdirSync, cpSync, rmSync, readFileSync, readdirSync, statSync } from "node:fs";
import { join, resolve, basename } from "node:path";
import { $ } from "bun";
import { ensureJdk, forgeLatest } from "./fetch.ts";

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
  if (!existsSync(join(server, name))) { log(`no Forge installer in the pack files; fetching ${name} for Minecraft ${mc}`); await $`curl -fsSL --limit-rate 60M -o ${join(server, name)} ${`https://maven.minecraftforge.net/net/minecraftforge/forge/${mc}-${forgeVer}/${name}`}`; }
  return name;
}

/** Runs a loader installer in the pack dir, as a host does. Tweaker-era installers take the target path as an argument
 * and run on Java 8; modern ones install into the working directory. */
export async function runPackInstaller(server: string, installer: string, optJava?: number) {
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
export async function packFromUrl(arg: string, opts: PackOpts = {}) {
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
  await runPackInstaller(server, installer, opts.java);
  return server;
}

/** The `pack:` argument spellings chunks.ts accepts: `<name>=<url>` installs/downloads once, anything else is a
 * server folder (`~` expands). Returns the installed server folder. */
export async function resolvePack(arg: string, opts: PackOpts = {}): Promise<string> {
  return /=?https?:\/\//.test(arg) ? await packFromUrl(arg, opts) : home(arg);
}

/** Copies a pack's server folder into a run dir: the whole tree hard-linked, config//kubejs//scripts/ as real
 * copies (mods and scripts write into them), and no world/properties/logs carried over (the caller owns those). */
export function packPrepare(src: string): (dir: string) => Promise<void> {
  return async (dir: string) => {
    await $`cp -al ${src}/. ${dir}/`.quiet();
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
  const argsFile = existsSync(join(src, "libraries")) ? (await $`find ${join(src, "libraries")} -name unix_args.txt`.quiet().text()).split("\n").filter((f) => /neoforge|minecraftforge/.test(f))[0] : undefined;
  if (argsFile) {
    const javaMajor = opts.java ?? 21;
    await ensureJdk(javaMajor);
    const userArgs = join(src, "user_jvm_args.txt");
    const userTextRaw = existsSync(userArgs) ? readFileSync(userArgs, "utf8") : undefined;
    // Strip `#` comments before reading flags: pack files document an example `-Xmx3G` in a comment before the real one.
    const userText = userTextRaw?.split("\n").map((l) => l.replace(/#.*$/, "")).join("\n");
    const heapG = userText?.match(/-Xmx(\d+)G/i);
    const argsText = readFileSync(argsFile, "utf8");
    const loader = /\/neoforged\/neoforge\//.test(argsFile) || /--fml\.neoForgeVersion\b/.test(argsText) ? "neoforge" as const : "forge" as const;
    return {
      src, labelBase, gen: "forceload" as const, loader, mc: packMcFromArgs(argsFile, src), javaMajor,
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
  const javaMajor = opts.java ?? 8;
  await ensureJdk(javaMajor);
  const userJvm = join(src, "user_jvm_args.txt");
  const packArgs = existsSync(userJvm) ? readFileSync(userJvm, "utf8").split("\n").map((l) => l.replace(/#.*$/, "").trim()).filter(Boolean).join(" ").split(/\s+/) : [`-Xmx${heap}`];
  return {
    src, labelBase, gen: "forge-gen" as const, loader: "forge", mc: legacyJar.match(/^forge-(\d+\.\d+(?:\.\d+)?)-/)?.[1], javaMajor,
    heapMb: heapMbOf(packArgs.join(" ")), legacyJar, levelType: packProps["level-type"] ?? "DEFAULT", packProps,
    jvmArgsBase: packArgs, memoryMaxMb: (heapMbOf(packArgs.join(" ")) ?? heapMbOf(heap) ?? 4) * 1024 + 6144, prepare,
  };
}

