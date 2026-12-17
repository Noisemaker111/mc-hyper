// Real unmodified client verification harness: launch a stock client jar against a live server
// over the official quick-play multiplayer argument, capture every log line, and only pass on a
// clean join that stays connected. Pure helpers here (arg parsing, version-manifest classpath
// resolution, log verdicts, JVM argv) are unit-tested; the thin CLI in tools/real-client-test.ts
// owns process spawning, the hold timer, and exit codes.
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { join, dirname, resolve as resolvePath } from "node:path";
import { inflateRawSync } from "node:zlib";
import { which } from "./machine.ts";

export class ArgError extends Error {
  readonly exitCode = 2;
  constructor(message: string) { super(message); this.name = "ArgError"; }
}

export type OsName = "linux" | "windows" | "osx";

export interface RealClientConfig {
  clientDir: string;
  version: string;
  librariesDir: string;
  nativesDir: string;
  assetsDir: string;
  java: string | undefined;
  host: string;
  port: number | undefined;
  spawnServer: string | undefined;
  pack: string | undefined;
  world: string | undefined;
  mods: string[];
  serverModJars: string[];
  username: string;
  holdS: number;
  timeoutS: number;
  dryRun: boolean;
  help: boolean;
  platform: OsName;
  headless: boolean;
}

export const USAGE = [
  "usage: bun tools/real-client-test.ts [options]",
  "  --client-dir <dir>     directory containing <version>.json and the client jar",
  "  --version <ver>        client version (default 1.21.1)",
  "  --libraries-dir <dir>  where library jars live / are downloaded",
  "  --natives-dir <dir>    where extracted native libraries live",
  "  --assets-dir <dir>     assets directory",
  "  --java <path>          JDK 21+ binary (auto-detected when omitted)",
  "  --host <host>          server host (default 127.0.0.1)",
  "  --port <port>          server port (required unless --spawn-server is given)",
  "  --spawn-server <bin>   launch the server binary on an ephemeral port, stop it on exit",
  "  --pack <dir>           modpack directory passed through to the spawned server",
  "  --world <dir>          world directory passed through to the spawned server",
  "  --mods <jar[,jar...]>  client mod .jar paths to stage into <gameDir>/mods (repeatable)",
  "  --server-mod-jar <jar[,jar...]>  mod .jar paths passed to spawned server via --mod-jar (repeatable)",
  "  --username <name>      player name (default RealClientTest)",
  "  --hold-s <n>           seconds the client must stay connected in play (default 8)",
  "  --timeout-s <n>        overall timeout in seconds (default 90)",
  "  --dry-run              resolve the manifest classpath and print the launch command, run nothing",
  "  --help                 show this help and exit 0",
].join("\n");

export const hostOsName = (platform: string = process.platform): OsName =>
  platform === "win32" ? "windows" : platform === "darwin" ? "osx" : "linux";

const VALUE_FLAGS = new Set(["--client-dir", "--version", "--libraries-dir", "--natives-dir", "--assets-dir", "--java", "--host", "--port", "--spawn-server", "--pack", "--world", "--mods", "--server-mod-jar", "--username", "--hold-s", "--timeout-s"]);

function parsePositiveInt(flag: string, raw: string): number {
  const n = Number(raw);
  if (!Number.isInteger(n) || n <= 0) throw new ArgError(`${flag} expects a positive integer, got "${raw}"`);
  return n;
}

export function parseRealClientArgs(argv: string[]): RealClientConfig {
  const cfg: RealClientConfig = {
    clientDir: "", version: "1.21.1", librariesDir: "", nativesDir: "", assetsDir: "", java: undefined,
    host: "127.0.0.1", port: undefined, spawnServer: undefined, pack: undefined, world: undefined, mods: [], serverModJars: [], username: "RealClientTest",
    holdS: 8, timeoutS: 90, dryRun: false, help: false,
    platform: hostOsName(), headless: hostOsName() === "linux" && !process.env.DISPLAY,
  };
  for (let i = 0; i < argv.length; i++) {
    let arg = argv[i];
    let inline: string | undefined;
    const eq = arg.indexOf("=");
    if (eq > 0 && arg.startsWith("--") && VALUE_FLAGS.has(arg.slice(0, eq))) { inline = arg.slice(eq + 1); arg = arg.slice(0, eq); }
    if (arg === "--help" || arg === "-h") { cfg.help = true; continue; }
    if (arg === "--dry-run") { cfg.dryRun = true; continue; }
    if (!VALUE_FLAGS.has(arg)) throw new ArgError(`unknown argument "${argv[i]}"`);
    const value = inline ?? argv[++i];
    if (value === undefined || value.startsWith("--")) throw new ArgError(`${arg} expects a value`);
    switch (arg) {
      case "--client-dir": cfg.clientDir = value; break;
      case "--version": cfg.version = value; break;
      case "--libraries-dir": cfg.librariesDir = value; break;
      case "--natives-dir": cfg.nativesDir = value; break;
      case "--assets-dir": cfg.assetsDir = value; break;
      case "--java": cfg.java = value; break;
      case "--host": cfg.host = value; break;
      case "--port": {
        const p = parsePositiveInt(arg, value);
        if (p > 65535) throw new ArgError(`--port out of range: ${p}`);
        cfg.port = p; break;
      }
      case "--spawn-server": cfg.spawnServer = value; break;
      case "--pack": cfg.pack = value; break;
      case "--world": cfg.world = value; break;
      case "--mods":
        for (const item of value.split(",")) {
          const trimmed = item.trim();
          if (trimmed) cfg.mods.push(trimmed);
        }
        break;
      case "--server-mod-jar":
        for (const item of value.split(",")) {
          const trimmed = item.trim();
          if (trimmed) cfg.serverModJars.push(trimmed);
        }
        break;
      case "--username": cfg.username = value; break;
      case "--hold-s": cfg.holdS = parsePositiveInt(arg, value); break;
      case "--timeout-s": cfg.timeoutS = parsePositiveInt(arg, value); break;
    }
  }
  if (!cfg.help && !cfg.dryRun && cfg.port === undefined && !cfg.spawnServer)
    throw new ArgError("--port is required unless --spawn-server is given");
  return cfg;
}

// ---- version manifest resolution -------------------------------------------------------------

export interface ManifestArtifact { path?: string; url?: string; sha1?: string }
export interface ManifestRule { action: "allow" | "disallow"; os?: { name?: string; arch?: string; version?: string }; features?: Record<string, boolean> }
export interface ManifestLibrary {
  name: string;
  rules?: ManifestRule[];
  downloads?: { artifact?: ManifestArtifact; classifiers?: Record<string, ManifestArtifact> };
  natives?: Record<string, string>;
}
export interface VersionManifest {
  id?: string;
  inheritsFrom?: string;
  mainClass?: string;
  assetIndex?: { id: string } | string;
  assets?: string;
  arguments?: { jvm?: unknown[]; game?: unknown[] };
  libraries?: ManifestLibrary[];
}

export interface MissingJar {
  path: string;
  url?: string;
  sha1?: string;
}

export interface ResolvedClasspath {
  classpath: string[];
  missingJars: MissingJar[];
  mainClass: string;
  assetIndex: string;
  jvmArgs?: string[];
  gameArgs?: string[];
}

const osRuleMatches = (rule: ManifestRule, osName: OsName): boolean => {
  if (!rule.os) return true; // no os constraint: matches every OS (feature-only rules are skipped by the caller)
  const name = rule.os.name;
  if (name === undefined) return true;
  const wanted = name === "osx" || name === "macos" ? "osx" : name;
  return wanted === osName || (osName === "osx" && wanted === "osx");
};

export function libraryAllowed(lib: ManifestLibrary, osName: OsName): boolean {
  if (!lib.rules?.length) return true;
  let allowed = false;
  let matched = false;
  for (const rule of lib.rules) {
    if (rule.os === undefined && rule.features !== undefined) continue;
    if (!osRuleMatches(rule, osName)) continue;
    matched = true;
    allowed = rule.action === "allow";
  }
  return matched ? allowed : false;
}

/** Maven coordinates (group:artifact:version[:classifier]) to the repo-relative jar path. */
export function mavenCoordPath(name: string): { path: string; classifier?: string } {
  const parts = name.split(":");
  const [group, artifact, version, classifier] = parts;
  if (!group || !artifact || !version) throw new ArgError(`invalid library coordinates "${name}"`);
  const file = `${artifact}-${version}${classifier ? `-${classifier}` : ""}.jar`;
  return { path: [group.replaceAll(".", "/"), artifact, version, file].join("/"), classifier };
}

const classifierKeysFor = (osName: OsName): string[] =>
  osName === "linux" ? ["natives-linux", "natives-linux-x86_64", "natives-linux-arm64"]
  : osName === "windows" ? ["natives-windows", "natives-windows-x86_64", "natives-windows-arm64"]
  : ["natives-osx", "natives-osx-arm64", "natives-osx-x86_64"];

function stringArgs(raw?: unknown[]): string[] {
  return (raw ?? []).filter((entry): entry is string => typeof entry === "string");
}

function libIdentity(lib: ManifestLibrary): string {
  const parts = (lib.name ?? "").split(":");
  if (parts.length >= 2) return `${parts[0]}:${parts[1]}:${parts[3] ?? ""}`;
  return lib.downloads?.artifact?.path ?? lib.name ?? "";
}

/** Merge a loader manifest (e.g. NeoForge `inheritsFrom: "1.21.1"`) with its parent vanilla manifest. */
export function mergeInheritedManifest(child: VersionManifest, parent: VersionManifest): VersionManifest {
  const seen = new Set<string>();
  const libraries: ManifestLibrary[] = [];
  for (const lib of [...(child.libraries ?? []), ...(parent.libraries ?? [])]) {
    const key = libIdentity(lib);
    if (key && seen.has(key)) continue;
    if (key) seen.add(key);
    libraries.push(lib);
  }
  return {
    ...parent,
    ...child,
    mainClass: child.mainClass ?? parent.mainClass,
    assetIndex: child.assetIndex ?? parent.assetIndex,
    assets: child.assets ?? parent.assets,
    arguments: {
      jvm: stringArgs(child.arguments?.jvm),
      game: stringArgs(child.arguments?.game),
    },
    libraries,
  };
}

export function resolveManifestClasspath(manifest: VersionManifest, clientJar: string, libsDir: string, osName: OsName): ResolvedClasspath {
  const classpath: string[] = [];
  const seen = new Set<string>();
  const missingJars: MissingJar[] = [];
  const isBootstrapLauncher = (manifest.mainClass ?? "").includes("BootstrapLauncher");
  if (clientJar && !isBootstrapLauncher) {
    classpath.push(clientJar);
    seen.add(clientJar);
  }
  const add = (relPath: string, meta?: { url?: string; sha1?: string }) => {
    const abs = join(libsDir, ...relPath.split("/"));
    if (seen.has(abs)) return;
    seen.add(abs);
    classpath.push(abs);
    if (!existsSync(abs)) missingJars.push({ path: abs, url: meta?.url, sha1: meta?.sha1 });
  };
  for (const lib of manifest.libraries ?? []) {
    if (!libraryAllowed(lib, osName)) continue;
    const artifact = lib.downloads?.artifact;
    if (artifact?.path) add(artifact.path, { url: artifact.url, sha1: artifact.sha1 });
    else if (artifact || lib.name) {
      try { const c = mavenCoordPath(lib.name); add(c.path, { url: artifact?.url, sha1: artifact?.sha1 }); } catch { /* nameless entry: nothing to resolve */ }
    }
    const classifiers = lib.downloads?.classifiers;
    if (classifiers) {
      for (const key of classifierKeysFor(osName)) {
        const c = classifiers[key];
        if (!c) continue;
        if (c.path) add(c.path, { url: c.url, sha1: c.sha1 });
        else { const derived = `${c.url ?? ""}`; void derived; }
        break; // first matching natives classifier only
      }
    }
  }
  const assetIndex = typeof manifest.assetIndex === "string" ? manifest.assetIndex : manifest.assetIndex?.id ?? manifest.assets ?? manifest.id ?? "";
  const isLoaderManifest = Boolean(manifest.inheritsFrom);
  return {
    classpath,
    missingJars,
    mainClass: manifest.mainClass ?? "",
    assetIndex,
    jvmArgs: isLoaderManifest ? stringArgs(manifest.arguments?.jvm) : [],
    gameArgs: isLoaderManifest ? stringArgs(manifest.arguments?.game) : [],
  };
}

// ---- downloading missing libraries + native extraction ---------------------------------------

function extractZipEntries(buf: Buffer, destDir: string): string[] {
  // minimal central-directory reader: stored (0) and deflate (8) entries only
  let eocd = -1;
  for (let i = buf.length - 22; i >= Math.max(0, buf.length - 65557); i--) if (buf.readUInt32LE(i) === 0x06054b50) { eocd = i; break; }
  if (eocd < 0) throw new Error("not a zip/jar file (no end-of-central-directory)");
  const count = buf.readUInt16LE(eocd + 10);
  let off = buf.readUInt32LE(eocd + 16);
  const written: string[] = [];
  for (let n = 0; n < count; n++) {
    if (buf.readUInt32LE(off) !== 0x02014b50) break;
    const method = buf.readUInt16LE(off + 10);
    const compSize = buf.readUInt32LE(off + 20);
    const nameLen = buf.readUInt16LE(off + 28);
    const extraLen = buf.readUInt16LE(off + 30);
    const commentLen = buf.readUInt16LE(off + 32);
    const localOff = buf.readUInt32LE(off + 42);
    const name = buf.subarray(off + 46, off + 46 + nameLen).toString("utf8");
    off += 46 + nameLen + extraLen + commentLen;
    if (name.endsWith("/")) continue;
    if (!/\.(so|dll|dylib|jnilib)$/i.test(name)) continue;
    const lName = buf.readUInt16LE(localOff + 26), lExtra = buf.readUInt16LE(localOff + 28);
    const dataStart = localOff + 30 + lName + lExtra;
    const raw = buf.subarray(dataStart, dataStart + compSize);
    const data = method === 8 ? inflateRawSync(raw) : method === 0 ? Buffer.from(raw) : null;
    if (!data) continue;
    const safe = name.replaceAll("\\", "/").split("/").filter((p) => p && p !== "..").join("/");
    const dest = join(destDir, safe);
    mkdirSync(dirname(dest), { recursive: true });
    writeFileSync(dest, data);
    written.push(dest);
  }
  return written;
}

export function sha1Hex(buf: Uint8Array): string {
  return createHash("sha1").update(buf).digest("hex");
}

export async function ensureMissingLibraries(
  missingJars: MissingJar[],
  libsDir: string,
  nativesDir?: string,
  concurrency = 4,
): Promise<string[]> {
  void libsDir;
  const todo = missingJars.filter((m) => !existsSync(m.path));
  const noUrl = todo.filter((m) => !m.url);
  if (noUrl.length) throw new Error(`missing library jars with no download url: ${noUrl.map((m) => m.path).join(", ")}`);
  const downloaded: string[] = new Array(todo.length);
  let next = 0;
  const worker = async () => {
    while (next < todo.length) {
      const i = next++;
      const m = todo[i];
      mkdirSync(dirname(m.path), { recursive: true });
      const res = await fetch(m.url!);
      if (!res.ok) throw new Error(`download ${m.url}: HTTP ${res.status}`);
      const buf = Buffer.from(await res.arrayBuffer());
      if (m.sha1) {
        const expected = m.sha1.trim().toLowerCase();
        const actual = sha1Hex(buf);
        if (actual !== expected) {
          throw new Error(`sha1 mismatch for ${m.path}: expected ${expected}, got ${actual} (from ${m.url})`);
        }
      }
      const part = `${m.path}.part-${process.pid}`;
      writeFileSync(part, buf);
      const { renameSync } = await import("node:fs");
      renameSync(part, m.path);
      downloaded[i] = m.path;
      if (nativesDir && /(^|[/\\])[^/\\]*natives[^/\\]*\.jar$/i.test(m.path)) {
        mkdirSync(nativesDir, { recursive: true });
        extractZipEntries(buf, nativesDir);
      }
    }
  };
  await Promise.all(Array.from({ length: Math.max(1, Math.min(concurrency, todo.length || 1)) }, worker));
  return downloaded.filter(Boolean);
}

// ---- client log verdict ----------------------------------------------------------------------

export interface RealClientLogVerdict {
  connecting: boolean;
  joinedPlay: boolean;
  disconnected: boolean;
  disconnectReason: string | null;
  exceptions: string[];
  ok: boolean;
}

const DISCONNECT_RE = /Disconnected|Connection lost|DecoderException|EncoderException|Failed to handle packet|disconnect/i;
const EXCEPTION_RE = /Exception|Caused by:|Failed to handle packet/;
const BENIGN_STARTUP_RE = /OpenAL|SoundSystem|audio_open_alsa|ALSA lib|icons\/icon_/i;
const JOINED_RE = /\[CHAT\].*joined the game|joined the game|Logged in|Loading terrain|Entered the (world|game)|Joined (the )?(world|multiplayer)|Respawning|Changing dimension|Loaded .*chunk|Loaded .* advancements/i;

export function parseRealClientLog(lines: string[]): RealClientLogVerdict {
  let connecting = false, joinedPlay = false, disconnected = false;
  let disconnectReason: string | null = null;
  const exceptions: string[] = [];
  for (const raw of lines) {
    const line = raw.trim();
    if (!line) continue;
    if (/Connecting to /.test(line)) connecting = true;
    if (JOINED_RE.test(line)) joinedPlay = true;
    if (EXCEPTION_RE.test(line) && !BENIGN_STARTUP_RE.test(line) && !exceptions.includes(line) && exceptions.length < 5) exceptions.push(line);
    if (DISCONNECT_RE.test(line) && !BENIGN_STARTUP_RE.test(line)) {
      disconnected = true;
      if (disconnectReason === null) disconnectReason = line;
    }
  }
  // an exception line is also a failure even when it carries no disconnect wording
  if (exceptions.length && /DecoderException|EncoderException|Failed to handle packet|OutOfMemoryError/.test(exceptions.join("\n"))) disconnected = true;
  return { connecting, joinedPlay, disconnected, disconnectReason, exceptions, ok: connecting && joinedPlay && !disconnected && exceptions.length === 0 };
}

// ---- server wire trace -----------------------------------------------------------------------
export type RealClientVerdict = RealClientLogVerdict;

export interface ServerTraceSummary {
  handshakes: number;
  loginSuccess: number;
  knownPacks: number;
  finishConfig: number;
  playJoins: number;
  teleportsConfirmed: number;
  chunkBatchesAcked: number;
  keepAlivesAcked: number;
  posSamples: number;
  onGroundCount: number;
  lastPos: string | null;
  disconnects: number;
  lastLine: string;
  sawPlayAck: boolean;
}

export function parseServerTraceLog(lines: string[]): ServerTraceSummary {
  const summary: ServerTraceSummary = {
    handshakes: 0, loginSuccess: 0, knownPacks: 0, finishConfig: 0, playJoins: 0,
    teleportsConfirmed: 0, chunkBatchesAcked: 0, keepAlivesAcked: 0,
    posSamples: 0, onGroundCount: 0, lastPos: null,
    disconnects: 0, lastLine: "", sawPlayAck: false,
  };
  let lastNonEmpty = "";
  for (const raw of lines) {
    const line = raw.trim();
    if (!line) continue;
    lastNonEmpty = line;
    if (/\[wire\]/i.test(line)) summary.lastLine = line;
    if (/\[wire\].*(?:handshake|phase Handshaking -> Login)/i.test(line)) summary.handshakes++;
    if (/\[wire\].*(?:login_success|LoginSuccess|phase Login -> AwaitKnownPacks)/i.test(line)) summary.loginSuccess++;
    if (/\[wire\].*(?:known_packs|SelectKnownPacks)/i.test(line)) summary.knownPacks++;
    if (/\[wire\].*(?:finish_config|FinishConfiguration|phase AwaitKnownPacks -> AwaitFinishAck)/i.test(line)) summary.finishConfig++;
    if (/\[wire\].*(?:play_join|enter_play|phase AwaitFinishAck -> Play)/i.test(line)) summary.playJoins++;
    if (/\[wire\].*(?:confirm_teleport|ConfirmTeleportation)/i.test(line)) summary.teleportsConfirmed++;
    if (/\[wire\].*(?:chunk_batch_ack|ChunkBatchReceived)/i.test(line)) summary.chunkBatchesAcked++;
    if (/\[wire\].*(?:keep_alive_ack|PlayKeepAlive|\bKeepAlive\b)/i.test(line)) summary.keepAlivesAcked++;
    const posMatch = line.match(/\[wire\]\s+pos\s+(x=[^\s]+\s+y=[^\s]+\s+z=[^\s]+)\s+on_ground=(true|false)/i);
    if (posMatch) {
      summary.posSamples++;
      if (posMatch[2].toLowerCase() === "true") summary.onGroundCount++;
      summary.lastPos = `${posMatch[1]} on_ground=${posMatch[2]}`;
    }
    if (/\[wire\].*disconnect/i.test(line)) summary.disconnects++;
  }
  if (!summary.lastLine) summary.lastLine = lastNonEmpty;
  summary.sawPlayAck = summary.playJoins > 0 && summary.teleportsConfirmed > 0 && summary.chunkBatchesAcked > 0;
  return summary;
}

export function evaluateCombinedVerdict(
  client: RealClientVerdict,
  server: ServerTraceSummary | null,
  heldMs: number,
  holdS: number,
): { ok: boolean; joinedPlay: boolean; reason: string } {
  // Fail closed: a client stuck before play never passes, even if the server saw play acks.
  const joinedPlay = client.joinedPlay;
  if (client.disconnected)
    return { ok: false, joinedPlay, reason: `disconnected: ${client.disconnectReason ?? "disconnected"}` };
  if ((client.exceptions?.length ?? 0) > 0)
    return { ok: false, joinedPlay, reason: `exception: ${client.exceptions?.[0] ?? ""}` };
  if (!joinedPlay)
    return { ok: false, joinedPlay, reason: `client never entered play (server last: ${server?.lastLine || "(no server trace)"})` };
  if (heldMs < holdS * 1000)
    return { ok: false, joinedPlay, reason: `insufficient hold: held ${Math.round(heldMs)}ms < required ${holdS * 1000}ms` };
  return { ok: true, joinedPlay, reason: "ok" };
}

// ---- JVM argv ---------------------------------------------------------------------------------

export function resolveJavaBinary(explicit?: string): string {
  if (explicit) return explicit;
  if (process.env.JAVA_HOME) {
    const cand = join(process.env.JAVA_HOME, "bin", hostOsName() === "windows" ? "java.exe" : "java");
    if (existsSync(cand)) return cand;
  }
  return which("java") ?? "java";
}

export function clientEnv(cfg: Pick<RealClientConfig, "platform" | "headless">): Record<string, string> {
  return cfg.platform === "linux" && cfg.headless ? { LIBGL_ALWAYS_SOFTWARE: "1", ALSOFT_DRIVERS: "null" } : {};
}

export function buildClientJvmArgs(cfg: RealClientConfig, resolved: ResolvedClasspath, gameDirOverride?: string): string[] {
  const sep = cfg.platform === "windows" ? ";" : ":";
  const libsDir = cfg.librariesDir || join(cfg.clientDir, "libraries");
  const nativesDir = cfg.nativesDir || join(cfg.clientDir, "natives");
  const assetsDir = cfg.assetsDir || join(cfg.clientDir, "assets");
  const gameDir = gameDirOverride || cfg.clientDir;
  const java = cfg.java ?? "java";
  const expand = (arg: string) =>
    arg
      .replaceAll("${library_directory}", libsDir)
      .replaceAll("${classpath_separator}", sep)
      .replaceAll("${version_name}", cfg.version)
      .replaceAll("${natives_directory}", nativesDir);
  const extraJvm = (resolved.jvmArgs ?? []).map(expand);
  const extraGame = (resolved.gameArgs ?? []).map(expand);
  const args = [
    `-Djava.library.path=${nativesDir}`,
    "-Dorg.lwjgl.util.Debug=false",
    "-Xmx2G",
    ...extraJvm,
    "-cp", resolved.classpath.join(sep),
    resolved.mainClass,
    ...extraGame,
    "--version", cfg.version,
    "--gameDir", gameDir,
    "--assetsDir", assetsDir,
    "--assetIndex", resolved.assetIndex,
    "--uuid", "00000000-0000-0000-0000-000000000001",
    "--accessToken", "0",
    "--userType", "legacy",
    "--username", cfg.username,
    "--width", "854", "--height", "480",
    "--quickPlayMultiplayer", `${cfg.host}:${cfg.port ?? 0}`,
  ];
  if (cfg.platform === "linux" && cfg.headless)
    return ["xvfb-run", "-a", "-s", "-screen 0 854x480x24", java, ...args];
  return [java, ...args];
}

export const manifestPathFor = (cfg: Pick<RealClientConfig, "clientDir" | "version">) => {
  const flat = join(cfg.clientDir, `${cfg.version}.json`);
  if (existsSync(flat)) return flat;
  const nested = join(cfg.clientDir, "versions", cfg.version, `${cfg.version}.json`);
  return existsSync(nested) ? nested : flat;
};
export const clientJarFor = (cfg: Pick<RealClientConfig, "clientDir" | "version">, inheritsFrom?: string) => {
  const flat = join(cfg.clientDir, "client.jar");
  if (existsSync(flat)) return flat;
  for (const ver of [cfg.version, inheritsFrom].filter((v): v is string => Boolean(v))) {
    const nested = join(cfg.clientDir, "versions", ver, `${ver}.jar`);
    if (existsSync(nested)) return nested;
  }
  return flat;
};
export const absPath = (p: string) => resolvePath(p);
