/**
 * Starts a server and a client, gives the client its inputs tick by tick, and keeps every packet sent and everything held.
 *
 * What vanilla's own client did is written down and used again for as long as nothing it rests on has changed: this file,
 * the client's driver, the step's own inputs, the game's files and the server it played on. So only our client plays
 * again after an edit to it.
 */
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, linkSync, copyFileSync, mkdirSync, readdirSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { basename, dirname, join } from "node:path";
import { gunzipSync, gzipSync } from "node:zlib";
import { rcon } from "./rcon";
import { STEPS } from "./steps";
import { tap, type Packet } from "./wire";

const here = import.meta.dir, root = join(here, "..", "..");
const game = process.env.MC_GAME ?? join(homedir(), ".mmt", "game", "1.21.1");
const cache = join(homedir(), ".cache", "playable");
const NAME = "Steve", PASSWORD = "step";

function must(cmd: string, args: string[], cwd = root) {
  const r = spawnSync(cmd, args, { cwd, encoding: "utf8", maxBuffer: 1 << 26 });
  if (r.status !== 0) throw new Error(`${cmd} ${args.join(" ")} failed:\n${(r.stdout + r.stderr).slice(-3000)}`);
  return r.stdout;
}

/** Builds what is not built yet of the given sources, into a folder named by what they hold. */
function built(what: string, sources: string[], make: (to: string) => void) {
  const hash = createHash("sha256");
  const add = (p: string) => {
    if (p.endsWith("/")) for (const e of readdirSync(p, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name))) {
      if (e.name === ".blood") continue;
      add(join(p, e.name) + (e.isDirectory() ? "/" : ""));
    }
    else hash.update(p.slice(root.length)).update(readFileSync(p));
  };
  sources.forEach(add);
  const to = join(cache, `${what}-${hash.digest("hex").slice(0, 16)}`);
  if (existsSync(to)) return to;
  const part = `${to}.${process.pid}`;
  mkdirSync(part, { recursive: true });
  make(part);
  renameSync(part, to);
  // Builds of what the sources said before are not used again.
  for (const old of readdirSync(cache)) if (old.startsWith(`${what}-`) && join(cache, old) !== to) rmSync(join(cache, old), { recursive: true, force: true });
  return to;
}

export const serverJar = () => {
  const to = join(game, "server.jar");
  if (!existsSync(to)) {
    const version = JSON.parse(must("curl", ["-sSf", "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json"])).versions.find((v: any) => v.id === "1.21.1");
    must("curl", ["-sSf", "-o", to, JSON.parse(must("curl", ["-sSf", version.url])).downloads.server.url]);
  }
  return to;
};

export const vanillaClient = () => built("vanilla", [join(here, "vanilla") + "/"],
  (to) => { must("bash", [join(here, "vanilla/build.sh"), to]); });
const ourClient = () => built("client", [join(root, "blood-client") + "/"], (to) => {
  const cwd = join(root, "blood-client");
  const out = join(to, "client");
  const r = spawnSync("blood", ["build", "voxel_client.main", "-o", out], { cwd, encoding: "utf8", maxBuffer: 1 << 26 });
  if (r.status === 0) return;
  if (/run blood pkg fetch|No such file or directory/i.test(r.stderr || r.stdout)) {
    must("blood", ["pkg", "fetch"], cwd);
    must("blood", ["build", "voxel_client.main", "-o", out], cwd);
    return;
  }
  throw new Error(`blood build voxel_client.main -o ${out} failed:\n${(r.stdout + r.stderr).slice(-3000)}`);
});
/** Says what is missing before every step fails for it: our client opens a graphics device even with nothing shown. */
function canDraw() {
  if (process.platform !== "linux") return;
  const library = process.env.WGPU_NATIVE_LIB ?? join(homedir(), ".cache/wgpu-native/lib/libwgpu_native.so");
  const drivers = ["/usr/share/vulkan/icd.d", "/etc/vulkan/icd.d"].some((d) => existsSync(d) && readdirSync(d).length > 0);
  const missing = [...(existsSync(library) ? [] : [`wgpu-native (${library})`]), ...(drivers || process.env.VK_ICD_FILENAMES || process.env.VK_DRIVER_FILES ? [] : ["a Vulkan driver"])];
  if (missing.length) throw new Error(`our client cannot start on this machine without ${missing.join(" and ")}: run tools/playable/gpu-setup.sh`);
}

const javaOpts = ["--add-opens", "java.base/java.lang=ALL-UNNAMED", "-Xmx2g"];
const classpath = (classes: string) => `${classes}:${game}/client-named.jar:${game}/libs/*`;

/** Our server, built directly from this repo's Blood server sources. */
function ourServer() {
  const to = built("server", [join(root, "blood-server") + "/", join(root, "blood-rules") + "/", join(root, "workspace.blood")], (part) => {
    const out = join(part, "server");
    const r = spawnSync("blood", ["build", "mchyper_blood.main", "-o", out], { cwd: root, encoding: "utf8", maxBuffer: 1 << 26 });
    if (r.status === 0) return;
    if (/run blood pkg fetch|No such file or directory/i.test(r.stderr || r.stdout)) {
      must("blood", ["pkg", "fetch"], root);
      must("blood", ["build", "mchyper_blood.main", "-o", out], root);
      return;
    }
    throw new Error(`blood build mchyper_blood.main -o ${out} failed:\n${(r.stdout + r.stderr).slice(-3000)}`);
  });
  return join(to, "server");
}

/** A server's own jar unpacks what is inside it on its first start; ours reads the same unpacked file. */
function unpacked() {
  const to = join(cache, "stock-unpacked"), jar = join(to, "versions/1.21.1/server-1.21.1.jar");
  if (!existsSync(jar)) {
    mkdirSync(to, { recursive: true });
    must("java", ["-DbundlerMainClass=net.minecraft.data.Main", "-jar", serverJar(), "--help"], to);
  }
  return jar;
}

const freePort = () => new Promise<number>((done) => { const s = require("node:net").createServer(); s.listen(0, "127.0.0.1", () => { const p = s.address().port; s.close(() => done(p)); }); });

export async function startServer(kind: string, dir: string) {
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(join(dir, "versions/1.21.1"), { recursive: true });
  const port = await freePort(), console = await freePort();
  writeFileSync(join(dir, "eula.txt"), "eula=true\n");
  writeFileSync(join(dir, "server.properties"), [
    "online-mode=false", `server-port=${port}`, "level-type=minecraft\\:flat", "level-seed=1", "spawn-protection=0",
    "view-distance=4", "simulation-distance=4", "spawn-monsters=true", "spawn-animals=true", "spawn-npcs=true",
    "generate-structures=false", "enable-rcon=true", `rcon.port=${console}`, `rcon.password=${PASSWORD}`, "difficulty=normal", "",
  ].join("\n"));
  const jarDst = join(dir, "versions/1.21.1/server-1.21.1.jar");
  try { linkSync(unpacked(), jarDst); } catch { copyFileSync(unpacked(), jarDst); }
  const cmd = kind === "stock" ? ["java", "-Xmx2g", "-jar", serverJar(), "nogui"] : [ourServer()];
  const proc = Bun.spawn(cmd, { cwd: dir, stdin: "ignore", stdout: Bun.file(join(dir, "said.txt")), stderr: Bun.file(join(dir, "err.txt")) });
  // Stock opens its console port only after it says it is done.
  const ready = kind === "stock" ? "RCON running on " : "READY ";
  for (const end = Date.now() + 60_000; !readFileSync(join(dir, "said.txt"), "utf8").includes(ready); ) {
    if (Date.now() > end || proc.exitCode !== null) throw new Error(`the ${kind} server did not start: ${readFileSync(join(dir, "said.txt"), "utf8").slice(-600)}`);
    await Bun.sleep(100);
  }
  const remote = await rcon(console, PASSWORD);
  for (const command of ["gamerule spawnRadius 0", "setworldspawn 0 -60 0", "gamerule doDaylightCycle false", "gamerule doWeatherCycle false", "gamerule randomTickSpeed 0",
    // Nothing comes by itself. The server's own switches for mobs would also take away the ones a step puts there.
    "gamerule doMobSpawning false", "gamerule doPatrolSpawning false", "gamerule doTraderSpawning false", "gamerule doInsomnia false", "gamerule doWardenSpawning false"]) await remote.run(command);
  remote.close();
  return { port, console, stop: async () => { proc.kill(9); await proc.exited; } };
}

/** Lines out of a process, one at a time, with a limit on how long one is waited for. */
function lines(stream: ReadableStream<Uint8Array>) {
  const reader = stream.getReader(), decode = new TextDecoder();
  let buf = "", ended = false;
  return async (mark: string, ms: number): Promise<string | null> => {
    const end = Date.now() + ms;
    for (;;) {
      for (let at; (at = buf.indexOf("\n")) >= 0; ) {
        const line = buf.slice(0, at); buf = buf.slice(at + 1);
        if (line.startsWith(mark)) return line.slice(mark.length);
      }
      if (ended || Date.now() > end) return null;
      const got = await Promise.race([reader.read(), Bun.sleep(end - Date.now()).then(() => null)]);
      if (got === null) return null;
      if (got.done) ended = true; else buf += decode.decode(got.value, { stream: true });
    }
  };
}

/** `began` is the wall clock's milliseconds when it sat down. */
export type Run = { began: number; packets: Packet[]; held: string[]; stopped?: string; from: number; then?: Run; kept?: string[] };

/** One client, with settings of its own that last as long as the step, started and joined to a server through a tap on what goes between them. */
async function sit(who: "vanilla" | "ours", port: number, dir: string) {
  const wire = await tap(port), settings = join(dir, `${who}-settings`);
  mkdirSync(settings, { recursive: true });
  const client = who === "vanilla"
    ? ["java", ...javaOpts, "-cp", classpath(vanillaClient()), "Drive", "127.0.0.1", String(wire.port), NAME, settings]
    : [join(ourClient(), "client"), "--puppet", "--connect", `127.0.0.1:${wire.port}`, "--user", NAME, "--assets", join(game, "client.jar"), "--width", "854", "--height", "480"];
  const proc = Bun.spawn(client, { cwd: dir, stdin: "pipe", stdout: "pipe", stderr: Bun.file(join(dir, "client-err.txt")), env: { ...process.env, APPDATA: settings } });
  const next = lines(proc.stdout as ReadableStream<Uint8Array>), mark = who === "vanilla" ? "" : "@";
  const run: Run = { began: Date.now(), packets: wire.packets, held: [], from: 0 };
  let tick = 0;
  const beat = async (press: string) => {
    const began = Date.now();
    wire.clock.tick = tick++;
    proc.stdin.write(`${press}\n`); proc.stdin.flush();
    let said = await next(mark, 30_000);
    while (said !== null && !said.startsWith("{")) said = await next(mark, 30_000);
    if (said === null) throw new Error(`stopped answering on tick ${tick}`);
    await Bun.sleep(Math.max(0, 50 - (Date.now() - began)));
    return said;
  };
  return {
    run, beat, at: () => tick,
    /** Ticks until the player stands in the world. */
    async stand() {
      if (who === "vanilla" && (await next('{"ready"', 60_000)) === null) throw new Error("did not start");
      const moved = () => wire.packets.some((p) => p.to === "server" && p.state === "play" && (p.id === 0x1a || p.id === 0x1b || p.id === 0x1c));
      for (let i = 0; i < 600 && !moved(); i++) await beat("");
      if (!moved()) throw new Error("never stood in the world");
    },
    async leave() { proc.kill(9); await proc.exited; wire.close(); },
  };
}

export async function play(who: "vanilla" | "ours", server: string, name: string): Promise<Run> {
  const step = STEPS[name]!, dir = join(cache, "run", `${process.pid}-${server}-${name}-${who}`);
  const srv = await startServer(server, dir);
  let seat = await sit(who, srv.port, dir);
  const run = seat.run;
  try {
    await seat.stand();
    if (step.from !== "join") {
      for (let i = 0; i < 40; i++) await seat.beat("");
      const remote = await rcon(srv.console, PASSWORD);
      for (const command of step.setup ?? []) await remote.run(command.replaceAll("{u}", NAME));
      for (let i = 0; i < 20; i++) await seat.beat("");
      run.from = seat.at();
      for (let t = 0; t < step.ticks; t++) {
        for (const [at, command] of step.during ?? []) if (at === t) await remote.run(command.replaceAll("{u}", NAME));
        run.held.push(await seat.beat((step.press ?? []).filter(([at]) => at === t).map(([, what]) => what).join(" ")));
      }
      remote.close();
      if (step.again) {
        await seat.leave();
        // The server sees them gone before they come back.
        await Bun.sleep(1000);
        seat = await sit(who, srv.port, dir);
        run.then = seat.run;
        await seat.stand();
        for (let i = 0; i < 40; i++) await seat.beat("");
        for (let i = 0; i < 20; i++) run.then.held.push(await seat.beat(""));
      }
    } else for (let i = 0; i < 20; i++) await seat.beat("");
  } catch (error) {
    run.stopped = `${(error as Error).message}; ${readFileSync(join(dir, "client-err.txt"), "utf8").trim().split("\n").filter((l, i, all) => /Exception|Caused by/.test(l) || i >= all.length - 3).slice(0, 6).join(" | ")}`;
  } finally {
    await seat.leave();
    await srv.stop();
    // Each client's own file of what the player set.
    const file = ["options.txt", ".hyper-mc/options.txt"].map((f) => join(dir, `${who}-settings`, f)).find(existsSync);
    if (step.keeps) run.kept = file ? readFileSync(file, "utf8").trim().split(/\r?\n/).map((l) => `keeps ${l}`) : [];
    // A world is tens of megabytes and no run reads another's.
    if (!process.env.STEP_KEEP) rmSync(dir, { recursive: true, force: true });
  }
  return run;
}

/** Vanilla's own names for what a client sends, by stage and number: asked once of each build. */
export function names(): Record<string, string> {
  const classes = vanillaClient(), kept = join(classes, "names.json");
  if (!existsSync(kept)) writeFileSync(kept, must("java", [...javaOpts, "-cp", classpath(classes), "Drive", "names"]).trim().split("\n").at(-1)!);
  return JSON.parse(readFileSync(kept, "utf8"));
}

/** Everything every step shares, built once before steps run side by side. */
export function build() { canDraw(); mkdirSync(cache, { recursive: true }); vanillaClient(); ourClient(); ourServer(); unpacked(); }

/** Where vanilla's runs of a step are kept, named by all they rest on. */
function recordings(server: string, name: string) {
  const { setup, press, during, ticks, from, again, keeps } = STEPS[name]!;
  const played = server === "ours" ? basename(dirname(ourServer())) : `${statSync(serverJar()).size}`;
  const on = createHash("sha256").update(JSON.stringify([setup, press, during, ticks, from, again, keeps, played, basename(vanillaClient())]));
  for (const file of ["play.ts", "wire.ts", "rcon.ts"]) on.update(readFileSync(join(here, file)));
  return join(cache, "recorded", `${server}-${name}`, on.digest("hex").slice(0, 16));
}

/** Vanilla's runs of this step that still hold, oldest first. */
export function recorded(server: string, name: string): Run[] {
  const dir = recordings(server, name);
  if (process.env.STEP_FRESH || !existsSync(dir)) return [];
  const body = (key: string, value: unknown) => (key === "body" ? Buffer.from(value as string, "base64") : value);
  return readdirSync(dir).filter((f) => f.endsWith(".gz")).sort().map((f) => JSON.parse(gunzipSync(readFileSync(join(dir, f))).toString(), body));
}

/** Writes down one more run of vanilla's. Runs of what the step said before are not used again. */
export function record(server: string, name: string, run: Run) {
  const dir = recordings(server, name), all = dirname(dir);
  mkdirSync(dir, { recursive: true });
  for (const old of readdirSync(all)) if (join(all, old) !== dir) rmSync(join(all, old), { recursive: true, force: true });
  const plain = (r: Run): unknown => ({ ...r, packets: r.packets.map((p) => ({ ...p, body: p.body.toString("base64") })), then: r.then && plain(r.then) });
  const to = join(dir, `${Date.now()}.gz`);
  writeFileSync(`${to}.part`, gzipSync(JSON.stringify(plain(run))));
  renameSync(`${to}.part`, to);
}
