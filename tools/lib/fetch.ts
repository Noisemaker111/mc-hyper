// The one fetch step (Calcite's tools/vanilla.sh model): every download is an input pinned in tools/manifest.toml and
// is verified against its checksum before it lands (`.part` then rename, so two processes never see half a file).
// Cached under CACHE (~/.mmt/mc-hyper, shared by every worktree); JDKs under ~/.mmt/jdks (shared with mmt).
//   jdk(major)            the pinned Temurin release for that major (Mojang's javaVersion picks the major)
//   vanilla(mc)           Mojang's server jar + server mappings, by the pinned sha1 (piston-data URLs are content-addressed)
//   gameJar(mc)           the game jar inside Mojang's bundler jar (Calcite and the density harness read game data from it)
//   forge(mc, ver)        a Forge server installed by Forge's own installer into a shared base folder
//   asyncProfiler(), asmJar(), nettyUringJars(), agentJar(), resolveMods()/modFiles() (Modrinth sets pinned by lock file)
import { existsSync, mkdirSync, readdirSync, renameSync, rmSync, createReadStream, readFileSync } from "node:fs";
import { join, dirname } from "node:path";
import { createHash } from "node:crypto";
import { ROOT, CACHE, JDKS, findPinnedJdk } from "./machine.ts";
import { jdkPin, vanillaPin, javaForMc, loaderPin, filePin, vanillaUrl } from "./manifest.ts";
import { exec, execSync } from "./proc.ts";
import { unzip } from "../../truth-pack/server/files.ts";

export { ROOT, CACHE, javaForMc };
const UA = { "User-Agent": "mc-hyper-tools/0.2" };

/** The `java` binary of the pinned Temurin release for `major`, downloaded from Adoptium (sha256-checked) when this
 * machine lacks it. Synchronous so every caller, sync or not (agent/build.ts), gets a JDK on a bare machine; unpacked
 * beside the target and renamed into place. */
export function jdk(major: number): string {
  const found = findPinnedJdk(major);
  if (found) return found;
  const pin = jdkPin(major);
  const dir = join(JDKS, pin.release);
  const part = `${dir}.part-${process.pid}`;
  const tgz = `${part}.tar.gz`;
  rmSync(part, { recursive: true, force: true });
  mkdirSync(part, { recursive: true });
  try {
    console.error(`[fetch] JDK ${major}: downloading ${pin.release}`);
    execSync(["curl", "-fsSL", "--retry", "3", "--retry-all-errors", "--limit-rate", "60M", "-A", UA["User-Agent"], "-o", tgz, pin.url]);
    const sum = createHash("sha256").update(readFileSync(tgz)).digest("hex");
    if (sum !== pin.sha256) throw new Error(`${pin.url}: sha256 ${sum} != pinned ${pin.sha256}`);
    if (pin.url.endsWith(".zip")) unzip(readFileSync(tgz), part, (name) => name.slice(name.indexOf("/") + 1));
    else execSync(["tar", "-xzf", tgz, "-C", part, "--strip-components=1"]);
    if (!findPinnedJdk(major)) { rmSync(dir, { recursive: true, force: true }); renameSync(part, dir); }
  } finally {
    rmSync(tgz, { force: true });
    rmSync(part, { recursive: true, force: true });
  }
  const got = findPinnedJdk(major);
  if (!got) throw new Error(`JDK ${major}: installed ${pin.release} into ${dir} but its release file does not match`);
  return got;
}

/** The JDK tool next to a java binary (javac, jar). */
export const jdkTool = (java: string, tool: string) => join(dirname(java), tool);

async function hashFile(path: string, algo: "sha1" | "sha256") {
  const h = createHash(algo);
  for await (const chunk of createReadStream(path)) h.update(chunk as Buffer);
  return h.digest("hex");
}

/** Downloads url to dest once, verified against the pinned sha1/sha256 (required: every input is pinned). */
export async function download(url: string, dest: string, pin: { sha1?: string; sha256?: string }, o: { rateLimit?: boolean } = {}) {
  if (!pin.sha1 && !pin.sha256) throw new Error(`refusing to download ${url}: no checksum pinned`);
  const [algo, want] = pin.sha256 ? ["sha256", pin.sha256] as const : ["sha1", pin.sha1!] as const;
  if (existsSync(dest)) {
    const cached = await hashFile(dest, algo);
    if (cached === want) return dest;
    rmSync(dest, { force: true });
  }
  mkdirSync(dirname(dest), { recursive: true });
  const part = `${dest}.part-${process.pid}`;
  try {
    // curl, not fetch: --limit-rate keeps a 1 GB pack download from starving the live ARK servers on the shared box
    await exec(["curl", "-fsSL", "--retry", "6", "--retry-all-errors", ...(o.rateLimit === false ? [] : ["--limit-rate", "60M"]), "-A", UA["User-Agent"], "-o", part, url]);
    const got = await hashFile(part, algo);
    if (got !== want) throw new Error(`${url}: ${algo} ${got} != pinned ${want}`);
    renameSync(part, dest);
  } finally { rmSync(part, { force: true }); }
  return dest;
}

async function json(url: string) {
  const res = await fetch(url, { headers: UA });
  if (!res.ok) throw new Error(`GET ${url}: ${res.status}`);
  return res.json() as Promise<any>;
}

/** Vanilla server jar and its Mojang server mappings (ProGuard txt, used to name profile frames), by pinned sha1. */
export async function vanilla(mc: string) {
  const pin = vanillaPin(mc);
  const dir = join(CACHE, "vanilla", mc);
  const jar = join(dir, "server.jar"), map = join(dir, "server_mappings.txt");
  await download(vanillaUrl(pin.server_sha1, "server.jar"), jar, { sha1: pin.server_sha1 });
  if (pin.mappings_sha1) await download(vanillaUrl(pin.mappings_sha1, "server.txt"), map, { sha1: pin.mappings_sha1 });
  return { jar, mappings: pin.mappings_sha1 ? map : undefined, javaMajor: pin.java };
}

/** Mojang's bundler jar (1.18+) holds the game jar at META-INF/versions/<mc>/server-<mc>.jar. */
export async function gameJar(mc: string) {
  const v = await vanilla(mc);
  const out = join(CACHE, "vanilla", mc, `server-${mc}.jar`);
  if (!existsSync(out)) {
    await exec(["unzip", "-p", v.jar, `META-INF/versions/${mc}/server-${mc}.jar`], { stdout: `${out}.part` });
    renameSync(`${out}.part`, out);
  }
  return out;
}

/** Forge server installed by Forge's installer (pinned) into a shared base folder; runs get a hard-linked copy. */
export async function forge(mc: string, forgeVersion: string) {
  const id = `${mc}-${forgeVersion}`;
  const dir = join(CACHE, "forge", id);
  const args = join(dir, "libraries", "net", "minecraftforge", "forge", id, "unix_args.txt");
  const map = await vanilla(mc); // mappings for naming; vanilla jar unused
  if (!existsSync(args)) {
    const pin = loaderPin(`forge-${id}`);
    const inst = await download(pin.url, join(CACHE, "forge", `forge-${id}-installer.jar`), pin);
    mkdirSync(dir, { recursive: true });
    await exec([jdk(javaForMc(mc)), "-jar", inst, "--installServer", dir], { cwd: dir });
    if (!existsSync(args)) throw new Error(`forge installer ran but wrote no ${args}`);
  }
  return { dir, argsFile: args, mappings: map.mappings, javaMajor: javaForMc(mc) };
}

export async function forgeLatest(mc: string) {
  const p = await json("https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json");
  return p.promos[`${mc}-recommended`] ?? p.promos[`${mc}-latest`];
}

export interface ModLock { mc: string; loader: string; roots: string[]; files: { project: string; slug: string; version: string; file: string; url: string; sha1: string; size: number }[] }

/** Resolves root Modrinth projects plus required dependencies for one loader/version; pins the result in the lock file. */
export async function resolveMods(lockPath: string, mc: string, loader: string, roots: string[]): Promise<ModLock> {
  if (existsSync(lockPath)) {
    const lock: ModLock = await Bun.file(lockPath).json();
    if (lock.mc === mc && lock.loader === loader && JSON.stringify(lock.roots) === JSON.stringify(roots)) return lock;
  }
  const files: ModLock["files"] = [];
  const seen = new Set<string>();
  const queue = [...roots];
  while (queue.length) {
    const ref = queue.shift()!;
    if (seen.has(ref)) continue;
    seen.add(ref);
    const project = await json(`https://api.modrinth.com/v2/project/${ref}`);
    if (seen.has(project.id) && ref !== project.id) continue;
    seen.add(project.id); seen.add(project.slug);
    if (project.server_side === "unsupported") { console.error(`mods: skip ${project.slug} (client only)`); continue; }
    const versions = await json(`https://api.modrinth.com/v2/project/${project.id}/version?loaders=${encodeURIComponent(JSON.stringify([loader]))}&game_versions=${encodeURIComponent(JSON.stringify([mc]))}`);
    const v = versions.find((x: any) => x.version_type === "release") ?? versions[0];
    if (!v) { console.error(`mods: ${project.slug} has no ${loader} ${mc} build, skipped`); continue; }
    const f = v.files.find((x: any) => x.primary) ?? v.files[0];
    files.push({ project: project.id, slug: project.slug, version: v.version_number, file: f.filename, url: f.url, sha1: f.hashes.sha1, size: f.size });
    for (const d of v.dependencies ?? []) if (d.dependency_type === "required" && d.project_id && !seen.has(d.project_id)) queue.push(d.project_id);
  }
  files.sort((a, b) => a.slug.localeCompare(b.slug));
  const lock: ModLock = { mc, loader, roots, files };
  await Bun.write(lockPath, JSON.stringify(lock, null, 1) + "\n");
  return lock;
}

export async function modFiles(lock: ModLock) {
  const out: string[] = [];
  for (const f of lock.files) out.push(await download(f.url, join(CACHE, "mods", f.sha1, f.file), { sha1: f.sha1 }));
  return out;
}

/** A pinned file from [files] in the manifest, cached under CACHE/lib. */
export async function pinnedFile(name: string) {
  const pin = filePin(name);
  return download(pin.url, join(CACHE, "lib", name), pin);
}

export async function asyncProfiler() {
  const name = "async-profiler-4.6-linux-x64";
  const dir = join(CACHE, name);
  const bin = join(dir, "bin", "asprof");
  if (!existsSync(bin)) {
    const tgz = await pinnedFile(`${name}.tar.gz`);
    await exec(["tar", "-xzf", tgz, "-C", CACHE]);
    if (!existsSync(bin)) throw new Error(`async-profiler unpack missing ${bin}`);
  }
  return { bin, lib: join(dir, "lib", "libasyncProfiler.so") };
}

/** Builds a measurement/test agent jar from tools/<name>/*.java with JDK 17 (bytecode for Java 8+). */
export async function agentJar(name: string, mainClass: string, libs: string[] = []) {
  const src = join(ROOT, "tools", name);
  const srcs = readdirSync(src).filter((f) => f.endsWith(".java")).map((f) => join(src, f));
  const hash = createHash("sha1");
  for (const s of srcs) hash.update(await Bun.file(s).text());
  for (const l of libs) hash.update(l);
  const out = join(CACHE, "agents", `${name}-${hash.digest("hex").slice(0, 12)}.jar`);
  if (existsSync(out)) return out;
  const cls = join(CACHE, "agents", `${name}-classes-${process.pid}`);
  rmSync(cls, { recursive: true, force: true });
  mkdirSync(cls, { recursive: true });
  const java = jdk(17);
  try {
    await exec([jdkTool(java, "javac"), "--release", "8", "-nowarn", ...(libs.length ? ["-cp", libs.join(":")] : []), "-d", cls, ...srcs]);
    // shade libraries (test-only agents; no relocation needed)
    for (const l of libs) { await exec([jdkTool(java, "jar"), "xf", l], { cwd: cls }); rmSync(join(cls, "META-INF"), { recursive: true, force: true }); }
    const mf = join(cls, "MANIFEST.MF");
    await Bun.write(mf, `Premain-Class: ${mainClass}\nAgent-Class: ${mainClass}\nCan-Retransform-Classes: true\nCan-Redefine-Classes: true\n`);
    await exec([jdkTool(java, "jar"), "cfm", `${out}.part`, mf, "-C", cls, "."]);
    renameSync(`${out}.part`, out);
  } finally { rmSync(cls, { recursive: true, force: true }); }
  return out;
}

export const asmJar = () => pinnedFile("asm-9.7.1.jar");

/** Netty's io_uring transport releases and the Netty each was built on (parent pom's netty.version on Maven Central);
 * the agent picks the newest one not newer than the server's own Netty. Classes + x86_64 native per release. */
const URING_BUILDS: Record<string, string> = { "0.0.15.Final": "4.1.81", "0.0.22.Final": "4.1.97" };
export async function nettyUringJars(rel: string) {
  return [await pinnedFile(`netty-uring-classes-${rel}.jar`), await pinnedFile(`netty-uring-native-${rel}.jar`)];
}

/** `-javaagent` value for the io_uring A/B: tools/netswap (Netty's server socket on io_uring, everything else unchanged). */
export async function netswapAgent() {
  const builds: string[] = [];
  for (const [rel, netty] of Object.entries(URING_BUILDS)) builds.push(`${netty}=${(await nettyUringJars(rel)).join(":")}`);
  return `${await agentJar("netswap", "mchyper.netswap.NetSwap", [await asmJar()])}=${builds.join(",")}`;
}
