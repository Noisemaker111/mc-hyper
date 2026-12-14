// Downloads and caches everything a bench run needs under .runs/cache: vanilla server jars + Mojang mappings, Forge servers
// (installed by Forge's own installer), Modrinth mod sets pinned by a committed lock file, async-profiler, and the probe agent jar.
// JDKs come from ~/.mmt/jdks (mmt's) or are downloaded there by jdk().
import { existsSync, mkdirSync, readdirSync, renameSync, rmSync } from "node:fs";
import { join, dirname } from "node:path";
import { createHash } from "node:crypto";
import { $ } from "bun";

export const ROOT = join(import.meta.dir, "..", "..");
export const CACHE = process.env.MCHYPER_CACHE ?? join(process.env.HOME!, ".mmt", "mc-hyper"); // shared by every worktree
const UA = { "User-Agent": "mc-hyper-bench/0.1 (github.com/Noisemaker111/mc-hyper)" };

/** The `java` binary of Temurin JDK `major`: ~/.mmt/jdks (mmt's layout, nested or flat), else downloaded from Adoptium
 *  (sha256-checked) into the same place. Synchronous so every caller, sync or not, gets a JDK on a bare sandbox; the
 *  archive is unpacked beside the target and renamed into place, so two processes installing at once never see half a JDK. */
export function jdk(major: number): string {
  const found = findJdk(major);
  if (found) return found;
  installJdk(major);
  const got = findJdk(major);
  if (!got) throw new Error(`JDK ${major}: installed but no bin/java under ${jdkDir(major)}`);
  return got;
}

/** Kept for callers that await it; jdk() already downloads. */
export async function ensureJdk(major: number): Promise<string> {
  return jdk(major);
}

const jdkDir = (major: number) => join(process.env.HOME!, ".mmt", "jdks", `temurin-${major}-linux-x64`);

function findJdk(major: number): string | undefined {
  const dir = jdkDir(major);
  for (const cand of [join(dir, "bin", "java"), ...(existsSync(dir) ? readdirSync(dir).map((d) => join(dir, d, "bin", "java")) : [])])
    if (existsSync(cand)) return cand;
}

function run(cmd: string[]): string {
  const r = Bun.spawnSync(cmd, { stdout: "pipe", stderr: "pipe" });
  if (r.exitCode !== 0) throw new Error(`${cmd.join(" ")}: exit ${r.exitCode}: ${r.stderr.toString().trim().slice(-400)}`);
  return r.stdout.toString();
}

function installJdk(major: number) {
  const dir = jdkDir(major);
  const api = `https://api.adoptium.net/v3/assets/latest/${major}/hotspot?architecture=x64&image_type=jdk&os=linux&vendor=eclipse`;
  const [asset] = JSON.parse(run(["curl", "-fsSL", "-A", UA["User-Agent"], api]));
  if (!asset) throw new Error(`Adoptium has no JDK ${major} for linux x64`);
  const pkg = asset.binary.package;
  const part = `${dir}.part-${process.pid}`;
  rmSync(part, { recursive: true, force: true });
  mkdirSync(part, { recursive: true });
  const tgz = `${part}.tar.gz`;
  try {
    run(["curl", "-fsSL", "--limit-rate", "60M", "-o", tgz, pkg.link]);
    const sum = run(["sha256sum", tgz]).split(" ")[0];
    if (sum !== pkg.checksum) throw new Error(`${pkg.link}: sha256 ${sum} != ${pkg.checksum}`);
    run(["tar", "-xzf", tgz, "-C", part, "--strip-components=1"]);
    if (!findJdk(major)) {
      rmSync(dir, { recursive: true, force: true }); // an empty or broken leftover, never a working JDK (findJdk checked)
      renameSync(part, dir);
    }
  } finally {
    rmSync(tgz, { force: true });
    rmSync(part, { recursive: true, force: true });
  }
}

async function download(url: string, dest: string, sha1?: string) {
  if (existsSync(dest)) return dest;
  mkdirSync(dirname(dest), { recursive: true });
  const res = await fetch(url, { headers: UA });
  if (!res.ok) throw new Error(`GET ${url}: ${res.status}`);
  const buf = Buffer.from(await res.arrayBuffer());
  if (sha1) {
    const got = createHash("sha1").update(buf).digest("hex");
    if (got !== sha1) throw new Error(`${url}: sha1 ${got} != ${sha1}`);
  }
  await Bun.write(dest + ".part", buf);
  await $`mv ${dest + ".part"} ${dest}`.quiet();
  return dest;
}

async function json(url: string) {
  const res = await fetch(url, { headers: UA });
  if (!res.ok) throw new Error(`GET ${url}: ${res.status}`);
  return res.json() as Promise<any>;
}

export async function mojangVersion(mc: string) {
  const manifest = await json("https://piston-meta.mojang.com/mc/game/version_manifest_v2.json");
  const v = manifest.versions.find((x: any) => x.id === mc);
  if (!v) throw new Error(`Mojang has no version ${mc}`);
  return json(v.url);
}

/** Vanilla server jar and its Mojang server mappings (ProGuard txt, used to name profile frames). */
export async function vanilla(mc: string) {
  const dir = join(CACHE, "vanilla", mc);
  const jar = join(dir, "server.jar"), map = join(dir, "server_mappings.txt");
  // Mojang publishes mappings from 1.14.4 on; older versions profile with obfuscated names
  if (existsSync(jar) && existsSync(join(dir, "java.txt"))) return { jar, mappings: existsSync(map) ? map : undefined, javaMajor: await javaMajorFor(mc) };
  const v = await mojangVersion(mc);
  await download(v.downloads.server.url, jar, v.downloads.server.sha1);
  if (v.downloads.server_mappings) await download(v.downloads.server_mappings.url, map, v.downloads.server_mappings.sha1);
  await Bun.write(join(dir, "java.txt"), String(v.javaVersion?.majorVersion ?? 8));
  return { jar, mappings: existsSync(map) ? map : undefined, javaMajor: v.javaVersion?.majorVersion ?? 8 };
}

async function javaMajorFor(mc: string) {
  const f = join(CACHE, "vanilla", mc, "java.txt");
  return existsSync(f) ? Number(await Bun.file(f).text()) : 21;
}

/** Forge server installed by Forge's installer into a shared base folder; runs reference its libraries/ by symlink. */
export async function forge(mc: string, forgeVersion: string) {
  const id = `${mc}-${forgeVersion}`;
  const dir = join(CACHE, "forge", id);
  const args = join(dir, "libraries", "net", "minecraftforge", "forge", id, "unix_args.txt");
  const map = await vanilla(mc); // mappings for naming; vanilla jar unused
  if (!existsSync(args)) {
    const inst = await download(`https://maven.minecraftforge.net/net/minecraftforge/forge/${id}/forge-${id}-installer.jar`, join(CACHE, "forge", `forge-${id}-installer.jar`));
    mkdirSync(dir, { recursive: true });
    const p = Bun.spawn([jdk(17), "-jar", inst, "--installServer", dir], { cwd: dir, stdout: "pipe", stderr: "pipe" });
    const code = await p.exited;
    if (code !== 0 || !existsSync(args)) throw new Error(`forge installer failed (${code}): ${(await new Response(p.stdout).text()).slice(-2000)}`);
  }
  return { dir, argsFile: args, mappings: map.mappings, javaMajor: 17 };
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
  for (const f of lock.files) out.push(await download(f.url, join(CACHE, "mods", f.sha1, f.file), f.sha1));
  return out;
}

const ASPROF = "4.6";
export async function asyncProfiler() {
  const dir = join(CACHE, `async-profiler-${ASPROF}-linux-x64`);
  const bin = join(dir, "bin", "asprof");
  if (existsSync(bin)) return { bin, lib: join(dir, "lib", "libasyncProfiler.so") };
  const tgz = await download(`https://github.com/async-profiler/async-profiler/releases/download/v${ASPROF}/async-profiler-${ASPROF}-linux-x64.tar.gz`, join(CACHE, `async-profiler-${ASPROF}.tgz`));
  await $`tar -xzf ${tgz} -C ${CACHE}`.quiet();
  if (!existsSync(bin)) throw new Error(`async-profiler unpack missing ${bin}`);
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
  const cls = join(CACHE, "agents", `${name}-classes`);
  await $`rm -rf ${cls}`.quiet();
  mkdirSync(cls, { recursive: true });
  const javac = jdk(17).replace(/java$/, "javac");
  const jar = jdk(17).replace(/java$/, "jar");
  const cp = libs.length ? ["-cp", libs.join(":")] : [];
  await $`${javac} --release 8 -nowarn ${cp} -d ${cls} ${srcs}`.quiet();
  // shade libraries (test-only agents; no relocation needed)
  for (const l of libs) await $`cd ${cls} && ${jar} xf ${l} && rm -rf META-INF`.quiet();
  const mf = join(cls, "MANIFEST.MF");
  await Bun.write(mf, `Premain-Class: ${mainClass}\nAgent-Class: ${mainClass}\nCan-Retransform-Classes: true\nCan-Redefine-Classes: true\n`);
  await $`${jar} cfm ${out} ${mf} -C ${cls} .`.quiet();
  return out;
}

export const asmJar = () => download("https://repo1.maven.org/maven2/org/ow2/asm/asm/9.7.1/asm-9.7.1.jar", join(CACHE, "lib", "asm-9.7.1.jar"));

/** Netty's io_uring transport releases and the Netty each was built on (parent pom's netty.version on Maven Central);
 * the agent picks the newest one not newer than the server's own Netty. Classes + x86_64 native per release. */
const URING_BUILDS: Record<string, string> = { "0.0.15.Final": "4.1.81", "0.0.22.Final": "4.1.97" };
export async function nettyUringJars(rel: string) {
  const base = `https://repo1.maven.org/maven2/io/netty/incubator`;
  return [
    await download(`${base}/netty-incubator-transport-classes-io_uring/${rel}/netty-incubator-transport-classes-io_uring-${rel}.jar`, join(CACHE, "lib", `netty-uring-classes-${rel}.jar`)),
    await download(`${base}/netty-incubator-transport-native-io_uring/${rel}/netty-incubator-transport-native-io_uring-${rel}-linux-x86_64.jar`, join(CACHE, "lib", `netty-uring-native-${rel}.jar`)),
  ];
}

/** `-javaagent` value for the io_uring A/B: tools/netswap (Netty's server socket on io_uring, everything else unchanged). */
export async function netswapAgent() {
  const builds: string[] = [];
  for (const [rel, netty] of Object.entries(URING_BUILDS)) builds.push(`${netty}=${(await nettyUringJars(rel)).join(":")}`);
  return `${await agentJar("netswap", "mchyper.netswap.NetSwap", [await asmJar()])}=${builds.join(",")}`;
}
