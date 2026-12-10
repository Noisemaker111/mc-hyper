// Client bench downloads: Mojang version/libraries/assets, Fabric loader, Modrinth mods, Temurin JDK, and the probe agent build (cache: ~/.mmt/client).
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, rmSync, statSync } from "node:fs";
import { homedir, platform } from "node:os";
import { dirname, join } from "node:path";

export const CACHE = process.env.HYPER_CLIENT_CACHE ?? join(homedir(), ".mmt", "client");
export const IS_WIN = platform() === "win32";
/** Windows' own bsdtar: a Git Bash PATH puts GNU tar first, which reads "C:\\..." as a remote host. */
export const WIN_TAR = join(process.env.SystemRoot ?? "C:\\Windows", "System32", "tar.exe");
export const OS_NAME = IS_WIN ? "windows" : platform() === "darwin" ? "osx" : "linux";
const REPO = join(import.meta.dir, "..");

const MANIFEST = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";

export type Lib = { name: string; downloads?: { artifact?: Art; classifiers?: Record<string, Art> }; url?: string; sha1?: string; rules?: Rule[]; natives?: Record<string, string> };
type Art = { path: string; url: string; sha1: string; size: number };
type Rule = { action: "allow" | "disallow"; os?: { name?: string; arch?: string }; features?: Record<string, boolean> };
export type VersionJson = {
  id: string; mainClass: string; assetIndex: { id: string; url: string; sha1: string }; assets: string;
  downloads: { client: Art; server?: Art }; libraries: Lib[]; javaVersion?: { majorVersion: number };
  arguments?: { game: unknown[]; jvm: unknown[] }; minecraftArguments?: string; inheritsFrom?: string;
};

const sha1 = (b: Uint8Array) => createHash("sha1").update(b).digest("hex");

/** Downloads url to path unless a file with the expected sha1 is already there. */
export async function download(url: string, path: string, want?: string): Promise<string> {
  if (existsSync(path)) {
    if (!want || sha1(new Uint8Array(await Bun.file(path).arrayBuffer())) === want) return path;
  }
  mkdirSync(dirname(path), { recursive: true });
  for (let attempt = 1; ; attempt++) {
    const r = await fetch(url);
    if (!r.ok) {
      if (attempt < 3 && r.status >= 500) continue;
      throw new Error(`GET ${url}: ${r.status}`);
    }
    const b = new Uint8Array(await r.arrayBuffer());
    if (want && sha1(b) !== want) {
      if (attempt < 3) continue;
      throw new Error(`sha1 mismatch for ${url}`);
    }
    const tmp = `${path}.part${process.pid}`;
    await Bun.write(tmp, b);
    const { renameSync } = await import("node:fs");
    renameSync(tmp, path);
    return path;
  }
}

async function json<T>(url: string, path: string, want?: string): Promise<T> {
  await download(url, path, want);
  return (await Bun.file(path).json()) as T;
}

async function pool<T>(items: T[], n: number, fn: (t: T) => Promise<unknown>) {
  let i = 0;
  await Promise.all(Array.from({ length: n }, async () => {
    while (i < items.length) await fn(items[i++]);
  }));
}

export function rulesAllow(rules: Rule[] | undefined, features: Record<string, boolean> = {}): boolean {
  if (!rules?.length) return true;
  let ok = false;
  for (const r of rules) {
    let match = true;
    if (r.os?.name && r.os.name !== OS_NAME) match = false;
    if (r.os?.arch && r.os.arch !== (process.arch === "x64" ? "x86_64" : process.arch)) match = false;
    if (r.features) for (const [k, v] of Object.entries(r.features)) if (!!features[k] !== v) match = false;
    if (match) ok = r.action === "allow";
  }
  return ok;
}

export async function versionJson(id: string): Promise<VersionJson> {
  const path = join(CACHE, "versions", `${id}.json`);
  if (existsSync(path)) return Bun.file(path).json();
  const m = await (await fetch(MANIFEST)).json() as { versions: { id: string; url: string; sha1: string }[] };
  const v = m.versions.find((x) => x.id === id);
  if (!v) throw new Error(`unknown Minecraft version ${id}`);
  return json(v.url, path, v.sha1);
}

function mavenPath(name: string): string {
  const [g, a, v, c] = name.split(":");
  return `${g.replaceAll(".", "/")}/${a}/${v}/${a}-${v}${c ? `-${c}` : ""}.jar`;
}

/** Client jar, every library this OS needs, the asset index and objects. Returns the classpath (game jar last). */
export async function fetchClient(v: VersionJson): Promise<{ classpath: string[]; natives: string; clientJar: string }> {
  const libDir = join(CACHE, "libraries");
  const cp: string[] = [];
  const nativeJars: string[] = [];
  const jobs: { url: string; path: string; sha1?: string }[] = [];
  for (const lib of v.libraries) {
    if (!rulesAllow(lib.rules)) continue;
    const art = lib.downloads?.artifact;
    if (art) {
      const p = join(libDir, art.path);
      jobs.push({ url: art.url, path: p, sha1: art.sha1 });
      if (/:natives-/.test(lib.name)) nativeJars.push(p);
      cp.push(p); // LWJGL 3 extracts its natives from class path jars
    } else if (lib.url) {
      const rel = mavenPath(lib.name);
      const p = join(libDir, rel);
      jobs.push({ url: lib.url.replace(/\/?$/, "/") + rel, path: p, sha1: lib.sha1 });
      cp.push(p);
    }
    const nat = lib.natives?.[OS_NAME]?.replace("${arch}", "64");
    const cls = nat && lib.downloads?.classifiers?.[nat];
    if (cls) {
      const p = join(libDir, cls.path);
      jobs.push({ url: cls.url, path: p, sha1: cls.sha1 });
      nativeJars.push(p);
    }
  }
  const clientJar = join(CACHE, "jars", `${v.id}-client.jar`);
  jobs.push({ url: v.downloads.client.url, path: clientJar, sha1: v.downloads.client.sha1 });
  await pool(jobs, 16, (j) => download(j.url, j.path, j.sha1));

  // Natives: LWJGL 3 extracts from classpath jars itself, but older versions need them unpacked.
  const natives = join(CACHE, "natives", v.id);
  if (!existsSync(natives)) {
    mkdirSync(natives, { recursive: true });
    for (const j of nativeJars) await unzip(j, natives, (n) => /\.(so|dll|dylib|jnilib)$/.test(n));
  }
  await fetchAssets(v);
  return { classpath: [...cp, clientJar], natives, clientJar };
}

async function fetchAssets(v: VersionJson) {
  const dir = join(CACHE, "assets");
  const idx = await json<{ objects: Record<string, { hash: string; size: number }> }>(
    v.assetIndex.url, join(dir, "indexes", `${v.assetIndex.id}.json`), v.assetIndex.sha1);
  const objs = Object.values(idx.objects).filter((o) => !existsSync(join(dir, "objects", o.hash.slice(0, 2), o.hash)));
  await pool(objs, 24, (o) => download(`https://resources.download.minecraft.net/${o.hash.slice(0, 2)}/${o.hash}`,
    join(dir, "objects", o.hash.slice(0, 2), o.hash), o.hash));
}

export async function fetchServer(v: VersionJson): Promise<string> {
  if (!v.downloads.server) throw new Error(`${v.id} has no server jar`);
  return download(v.downloads.server.url, join(CACHE, "jars", `${v.id}-server.jar`), v.downloads.server.sha1);
}

/** Fabric loader profile (newest stable loader for this version unless pinned) and its libraries. */
export async function fetchFabric(mc: string, loader?: string): Promise<{ mainClass: string; classpath: string[]; jvm: string[]; loader: string }> {
  if (!loader) {
    const list = await (await fetch(`https://meta.fabricmc.net/v2/versions/loader/${mc}`)).json() as { loader: { version: string; stable: boolean } }[];
    loader = (list.find((l) => l.loader.stable) ?? list[0]).loader.version;
  }
  const prof = await json<VersionJson & { arguments: { jvm: string[] } }>(
    `https://meta.fabricmc.net/v2/versions/loader/${mc}/${loader}/profile/json`, join(CACHE, "fabric", `${loader}-${mc}.json`));
  const cp: string[] = [];
  await pool(prof.libraries, 8, async (l) => {
    const rel = mavenPath(l.name);
    const p = join(CACHE, "libraries", rel);
    await download((l.url ?? "https://maven.fabricmc.net/").replace(/\/?$/, "/") + rel, p, l.sha1);
  });
  for (const l of prof.libraries) cp.push(join(CACHE, "libraries", mavenPath(l.name)));
  return { mainClass: prof.mainClass, classpath: cp, jvm: (prof.arguments?.jvm ?? []).filter((a) => typeof a === "string"), loader };
}

/** A Modrinth version by its id (pinned in client-bench's mod table). */
export async function fetchModrinth(versionId: string): Promise<{ path: string; version: string; file: string }> {
  const meta = await json<{ version_number: string; files: { url: string; filename: string; primary: boolean; hashes: { sha1: string } }[] }>(
    `https://api.modrinth.com/v2/version/${versionId}`, join(CACHE, "mods", `${versionId}.json`));
  const f = meta.files.find((x) => x.primary) ?? meta.files[0];
  const path = await download(f.url, join(CACHE, "mods", f.filename), f.hashes.sha1);
  return { path, version: meta.version_number, file: f.filename };
}

/** A JDK of the given major: $JAVA_HOME_<N>, ~/.mmt/jdks (shared with mmt), else Temurin from Adoptium into the cache. */
export async function fetchJdk(major: number): Promise<string> {
  const exe = IS_WIN ? "java.exe" : "java";
  const env = process.env[`JAVA_HOME_${major}`];
  if (env && existsSync(join(env, "bin", exe))) return join(env, "bin", exe);
  const plat = IS_WIN ? "windows" : "linux";
  for (const base of [join(homedir(), ".mmt", "jdks"), join(CACHE, "jdks")]) {
    const d = join(base, `temurin-${major}-${plat}-x64`);
    if (existsSync(join(d, "bin", exe))) return join(d, "bin", exe);
  }
  const target = join(CACHE, "jdks", `temurin-${major}-${plat}-x64`);
  const url = `https://api.adoptium.net/v3/binary/latest/${major}/ga/${plat}/x64/jdk/hotspot/normal/eclipse`;
  const archive = join(CACHE, "jdks", `temurin-${major}-${plat}.${IS_WIN ? "zip" : "tar.gz"}`);
  await download(url, archive);
  const tmp = `${target}.unpack`;
  rmSync(tmp, { recursive: true, force: true });
  mkdirSync(tmp, { recursive: true });
  const cmd = IS_WIN ? [WIN_TAR, "-xf", archive, "-C", tmp] : ["tar", "-xzf", archive, "-C", tmp];
  if (Bun.spawnSync(cmd).exitCode !== 0) throw new Error(`could not unpack ${archive}`);
  const inner = readdirSync(tmp)[0];
  const { renameSync } = await import("node:fs");
  renameSync(join(tmp, inner), target);
  rmSync(tmp, { recursive: true, force: true });
  rmSync(archive, { force: true });
  return join(target, "bin", exe);
}

/** Extracts entries matching keep() flat into dir (system unzip on Linux, bsdtar on Windows). */
async function unzip(jar: string, dir: string, keep: (name: string) => boolean) {
  const tmp = `${dir}.unzip${process.pid}`;
  mkdirSync(tmp, { recursive: true });
  const r = Bun.spawnSync(IS_WIN ? [WIN_TAR, "-xf", jar, "-C", tmp] : ["unzip", "-oq", jar, "-d", tmp]);
  if (r.exitCode !== 0) throw new Error(`could not unpack ${jar}`);
  for (const f of walk(tmp)) {
    const rel = f.slice(tmp.length + 1).replaceAll("\\", "/");
    if (keep(rel)) await Bun.write(join(dir, rel.split("/").pop()!), Bun.file(f));
  }
  rmSync(tmp, { recursive: true, force: true });
}

/** Builds probe-boot.jar and probe.jar from client/probe with the JDK's javac; cached by source hash. */
export async function buildProbe(javaExe: string): Promise<{ agent: string; boot: string }> {
  const src = join(REPO, "client", "probe");
  const files = walk(src).filter((f) => f.endsWith(".java")).sort();
  const h = createHash("sha1");
  for (const f of files) h.update(f.slice(src.length)).update(await Bun.file(f).text());
  const asm = ["asm", "asm-tree", "asm-commons"].map((a) => `org/ow2/asm/${a}/9.10.1/${a}-9.10.1.jar`);
  const asmJars = await Promise.all(asm.map((rel) => download(`https://repo1.maven.org/maven2/${rel}`, join(CACHE, "libraries", rel))));
  const out = join(CACHE, "probe", h.digest("hex").slice(0, 12));
  const agent = join(out, "probe.jar");
  const boot = join(out, "probe-boot.jar");
  if (existsSync(agent) && existsSync(boot)) return { agent, boot };
  const bin = dirname(javaExe);
  const javac = join(bin, IS_WIN ? "javac.exe" : "javac");
  const jar = join(bin, IS_WIN ? "jar.exe" : "jar");
  rmSync(out, { recursive: true, force: true });
  const sep = IS_WIN ? ";" : ":";
  const run = (cmd: string[]) => {
    const r = Bun.spawnSync(cmd, { stdout: "pipe", stderr: "pipe" });
    if (r.exitCode !== 0) throw new Error(`${cmd.slice(0, 2).join(" ")} failed:\n${r.stderr.toString()}${r.stdout.toString()}`);
  };
  const inDir = (f: string, d: string) => f.includes(join("probe", d) + (IS_WIN ? "\\" : "/"));
  const bootSrc = files.filter((f) => inDir(f, "boot"));
  const buildSrc = files.filter((f) => inDir(f, "relocate"));
  const agentSrc = files.filter((f) => !bootSrc.includes(f) && !buildSrc.includes(f));
  const [asmCore, asmTree] = asmJars;
  run([javac, "--release", "8", "-nowarn", "-Xlint:-options", "-d", join(out, "boot"), ...bootSrc]);
  run([javac, "--release", "8", "-nowarn", "-Xlint:-options", "-cp", [join(out, "boot"), asmCore, asmTree].join(sep), "-d", join(out, "agent"), ...agentSrc]);
  run([javac, "-nowarn", "-cp", asmJars.join(sep), "-d", join(out, "reloc"), ...buildSrc]);
  // ASM is relocated into hyperprobe/shaded/asm, with the agent's references, so it never clashes with a loader's own ASM (Fabric refuses duplicates).
  run([javaExe, "-cp", [join(out, "reloc"), ...asmJars].join(sep), "Relocate", join(out, "shaded"), join(out, "agent"), asmCore, asmTree]);
  const manifest = join(out, "MANIFEST.MF");
  await Bun.write(manifest, "Premain-Class: hyperprobe.Agent\nCan-Retransform-Classes: true\nCan-Set-Native-Method-Prefix: true\n");
  run([jar, "cf", boot, "-C", join(out, "boot"), "."]);
  run([jar, "cfm", agent, manifest, "-C", join(out, "shaded"), "."]);
  for (const d of ["boot", "agent", "reloc", "shaded"]) rmSync(join(out, d), { recursive: true, force: true });
  return { agent, boot };
}

function walk(d: string): string[] {
  return readdirSync(d).flatMap((n) => {
    const p = join(d, n);
    return statSync(p).isDirectory() ? walk(p) : [p];
  });
}
