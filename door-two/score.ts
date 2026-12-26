// Door two's score: how much of a real modpack works when its mods run on the Blood server (`blood-server`). Each pack's
// session, recorded on real Java, is replayed, and every answer, block and saved value is compared.
//   bun door-two/score.ts                  every pack: N of M recorded features match
//   bun door-two/score.ts <pack>           one pack, with what differs
//   bun door-two/score.ts --json [--fresh] one line for tools; kept by the hash of everything it depends on
//   bun door-two/score.ts --fallback       the same sessions on the fallback, Mojang's own server run by `blood-jvm`: not door two
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { gunzipSync } from "node:zlib";
import { jdk } from "../tools/lib/fetch.ts";
import { linkTree } from "../tools/lib/proc.ts";
import { Rcon } from "../tools/lib/server.ts";
import { CACHE, freePorts, HERE, packs, RCON_PASSWORD, recordingOf, serverFolder, type Pack, type Ports, type Recorded } from "./pack.ts";
import { saved } from "./saved.ts";
import { compare, facts, kind, play, up, type Seen } from "./session.ts";

const ROOT = join(HERE, "..");
/** A pack that takes longer than this to install, or to start and play its session, fails what it did not reach. */
const LIMIT_S = 280;
/** The machine code a host has to keep per pack. */
const IMAGE_LIMIT = 200 * 1024 * 1024;

type Feature = { id: string; pass: boolean; why: string[] };
/** What ran the session: CPU seconds from the opened port to the stop, and how many of them went into Mojang's compiled classes
 * and the mods in the compatibility layer. The rest is the Blood engine. Starting the pack runs in the layer entirely. */
type Engines = { startSeconds: number; playSeconds: number; layerSeconds: number; layerCalls: number; bloodShare: number };
type Scored = { pack: string; features: Feature[]; seconds: number; engines: Engines | null };

const sha = (b: string | Uint8Array) => createHash("sha256").update(b).digest("hex").slice(0, 16);
const sources = (...paths: string[]) => sha(Bun.spawnSync(["git", "ls-files", "-co", "--exclude-standard", "--", ...paths], { cwd: ROOT }).stdout.toString().split("\n")
  .filter((f) => f && !f.endsWith(".md") && existsSync(join(ROOT, f))).sort().map((f) => `${f} ${sha(readFileSync(join(ROOT, f)))}`).join("\n"));

/** The Blood server from this checkout, or `blood-jvm`. */
async function program(fallback: boolean): Promise<string> {
  const [folder, entry] = fallback ? ["blood-jvm-cli", "jvm_cli.main"] : ["blood-server/app", "mchyper_blood.main"];
  const out = join(CACHE, "programs", sources("blood-*", "workspace.blood", "package.lock") + (fallback ? "-jvm" : ""));
  if (existsSync(out)) return out;
  mkdirSync(dirname(out), { recursive: true });
  const blood = Bun.which("blood", { PATH: `${process.env.HOME}/.blood/bin:${process.env.PATH}` });
  if (!blood) throw new Error("no `blood` on this machine");
  const build = Bun.spawn([blood, "build", entry, "--release", "--opt", "1", "-o", out], { cwd: join(ROOT, folder), stdout: "pipe", stderr: "pipe" });
  const [text, errors] = await Promise.all([new Response(build.stdout).text(), new Response(build.stderr).text()]);
  if ((await build.exited) !== 0) throw new Error(`${entry} does not build:\n${(text + errors).slice(-3000)}`);
  return out;
}

const cpu = (pid: number) => { try { const f = readFileSync(`/proc/${pid}/stat`, "utf8").split(") ")[1].split(" "); return (Number(f[11]) + Number(f[12])) / 100; } catch { return Infinity; } };

/** A score that is cut short leaves no server behind. */
const running = new Set<Bun.Subprocess>();
for (const signal of ["SIGTERM", "SIGINT", "SIGHUP"] as const) process.on(signal, () => { for (const child of running) child.kill("SIGKILL"); process.exit(1); });

type Installed = { dir: string; aot: string; ok: boolean; log: string };
const start = (dir: string, name: string, command: string[], env: Record<string, string> = {}) => {
  const log = join(dir, name);
  const child = Bun.spawn(command, { cwd: dir, env: { ...process.env, ...env }, stdin: "ignore", stdout: Bun.file(log), stderr: Bun.file(log), timeout: LIMIT_S * 1000 });
  running.add(child);
  void child.exited.then(() => running.delete(child));
  return { child, text: () => (existsSync(log) ? readFileSync(log, "utf8") : "") };
};

const runPack = (program: string, dir: string, aot: string, ...extra: string[]) =>
  start(dir, extra.length ? "install.log" : "blood.log", [program, "run-pack", "--pack", dir, "--jmods", join(dirname(dirname(jdk(21))), "jmods"), "--aot-cache", aot, ...extra]);

/** The pack as a host has it after installing: once for each program and pack, so a score that was cut short goes on from here. */
async function install(program: string, pack: Pack, fresh: boolean): Promise<Installed> {
  const home = join(CACHE, "installed", pack.name), kept = join(home, "installed.json"), key = sha(basename(program) + JSON.stringify(pack));
  if (!fresh && existsSync(kept)) {
    const was = JSON.parse(readFileSync(kept, "utf8"));
    if (was.key === key) return was;
  }
  rmSync(home, { recursive: true, force: true });
  mkdirSync(home, { recursive: true });
  // Installing leaves the pack folder ready too (Fabric renames the game there), so it is this folder that is then played.
  const dir = await serverFolder(pack, "install", await freePorts(), false), aot = join(home, "images");
  const run = start(program, dir, aot, ["--install"]);
  await run.child.exited;
  const done = { key, dir, aot, ok: run.child.exitCode === 0, log: run.text() };
  if (run.child.signalCode === null) writeFileSync(kept, JSON.stringify(done));
  return done;
}

/** The fallback: one start of the installed pack, like any later start, played and stopped. */
async function onFallback(program: string, pack: Pack, recorded: Recorded, fresh: boolean) {
  const installed = await install(program, pack, fresh), ports = await freePorts(), dir = await serverFolder(pack, "blood", ports, true, installed.dir);
  const played = await playOn(runPack(program, dir, installed.aot), ports, recorded, pack);
  return { ...played, dir, aot: installed.aot, installed: installed.ok, installLog: installed.log, mods: "" };
}

/** Door two: the Blood server started on the pack's folder, as a host would. What installing leaves (the image, and the
 * game Fabric renamed) is kept, also when the start itself is cut short. */
async function onServer(program: string, pack: Pack, recorded: Recorded, fresh: boolean) {
  const aot = join(CACHE, "installed", `${pack.name}-server`), renamed = join(aot, ".fabric"), before = join(CACHE, "runs", `${pack.name}-server`, ".fabric");
  if (fresh) rmSync(aot, { recursive: true, force: true });
  else if (!existsSync(renamed) && existsSync(before) && new Bun.Glob("images/*/*/*/native.idx").scanSync(aot).next().value) linkTree(before, renamed);
  const ports = await freePorts(), dir = await serverFolder(pack, "server", ports, true);
  if (existsSync(renamed)) linkTree(renamed, join(dir, ".fabric"));
  // The weaver and the compiler decide what is in an image, not the rest of the server.
  const env = { JAVA_HOME: dirname(dirname(jdk(21))), BLOOD_JVM_IMAGE_KEY: sources("blood-jvm", "blood-mixin", "package.lock") };
  const server = start(dir, "blood.log", [program, "--pack", dir, "--host", "127.0.0.1", "--write-world", "--aot-cache", aot], env);
  const played = await playOn(server, ports, recorded, pack, ["mods"]), text = server.text();
  return { ...played, dir, aot, installed: /^READY /m.test(text), installLog: text, mods: played.asked.join("\n") };
}

/** From the server's own count of the time spent in the layer, against the CPU time the system counted for the whole process.
 * The layer's count is wall time, so it can only make our share look smaller. */
function engines(startCpu: number, endCpu: number, last: string): Engines | null {
  const [, calls, ms] = last.match(/layer_calls=(\d+) layer_ms=(\d+)/) ?? [];
  if (!ms || !Number.isFinite(startCpu) || !Number.isFinite(endCpu)) return null;
  const playSeconds = endCpu - startCpu, layerSeconds = Number(ms) / 1000;
  return { startSeconds: startCpu, playSeconds, layerSeconds, layerCalls: Number(calls), bloodShare: playSeconds > 0 ? Math.max(0, 1 - layerSeconds / playSeconds) : 0 };
}

/** Plays the session on a server that is starting, and stops it. `ask`: what to ask it once it is up. */
async function playOn(server: ReturnType<typeof start>, ports: Ports, recorded: Recorded, pack: Pack, ask: string[] = []) {
  const asked: string[] = [], last: string[] = [];
  let endCpu = NaN, startCpu = Infinity, java = ["the server never opened its port"];
  const watching = up(ports.rcon).then(async () => {
    startCpu = cpu(server.child.pid);
    const maps = readFileSync(`/proc/${server.child.pid}/maps`, "utf8");
    const children = Bun.spawnSync(["pgrep", "-P", String(server.child.pid)]).stdout.toString().trim();
    java = [...(/libjvm|\/lib\/lib(java|nio|net|zip)\.so/.test(maps) ? ["it maps Java's own libraries"] : []), ...(children ? [`it started processes: ${children}`] : [])];
    if (ask.length) { const r = await Rcon.connect(ports.rcon, RCON_PASSWORD); for (const a of ask) asked.push(await r.cmd(a)); }
  }).catch(() => {});
  // A NeoForge pack's client is known to be one before the server says so: what it answers is in the recording.
  const session = await Promise.race([
    play(ports.game, ports.rcon, recorded.plan, true, pack.loader === "neoforge" ? new Map() : undefined, () => {}),
    server.child.exited.then(() => Bun.sleep(500)).then(() => ({ steps: [], failed: "the server ended" })),
  ]);
  if (server.child.exitCode === null) await Rcon.connect(ports.rcon, RCON_PASSWORD).then(async (r) => {
    for (const a of ask) last.push(await r.cmd(a));
    endCpu = cpu(server.child.pid);
    await r.cmd("stop");
  }).catch(() => {});
  await server.child.exited;
  void watching;
  return { log: server.text(), exit: server.child.exitCode, session, startCpu, endCpu, java, asked, last };
}

const group = (fact: string) => {
  const k = kind(fact);
  if (k === "block" || k.startsWith("tile_entity_data") || k === "update_light" || k === "unload_chunk") return "blocks";
  if (k.startsWith("configuration") || k === "login" || k === "tags" || k === "declare_recipes" || k === "declare_commands") return "joining";
  if (k === "system_chat") return "answers";
  if (k.startsWith("custom_payload")) return "mod-packets";
  if (/^(spawn_|entity_|rel_entity|animation|damage|hurt|collect|set_passengers|remove_entity)/.test(k)) return "entities";
  return "player";
};

async function score(bin: string, pack: Pack, fresh: boolean, fallback: boolean): Promise<Scored> {
  const t0 = performance.now(), features: Feature[] = [];
  const add = (id: string, pass: boolean, why: string[] = []) => features.push({ id: `${pack.name}.${id}`, pass, why: pass ? [] : why });
  const recorded: Recorded = JSON.parse(gunzipSync(readFileSync(join(recordingOf(pack.name), "session.json.gz"))).toString());
  const r = await (fallback ? onFallback : onServer)(bin, pack, recorded, fresh);
  const line = (tag: string, log = r.log) => log.split("\n").filter((l) => l.startsWith(tag));
  const stopped = line("PACK_BLOCKER", r.installLog + r.log).concat(line("PACK_SERVER_ERROR")).slice(0, 3).map((l) => l.slice(0, 400));

  add("installs", r.installed, stopped);
  add("starts", r.startCpu !== Infinity, stopped);
  add("no-java", !r.java.length, r.java);
  if (fallback) {
    const warnings = line("PACK_WEAVE_WARN", r.installLog), interpreted = Number(r.log.match(/PACK_NATIVE_RUN .*interpreted=(\d+)/)?.[1] ?? NaN);
    add("every-mixin-lands", r.installed && !warnings.length, warnings);
    add("nothing-interpreted", interpreted === 0, [`${interpreted} methods of the pack started in the interpreter`]);
  } else {
    const woven = Number(r.log.match(/^READY .* woven=(\d+)/m)?.[1] ?? 0), [, ran, all] = r.mods.match(/entrypoints=(\d+)\/(\d+)/) ?? [];
    add("mixins-land", woven > 0, [`${woven} of the game's classes were changed by the mods' mixins`]);
    add("mods-start", Number(all) > 0 && ran === all, [`${ran ?? 0} of ${all ?? 0} mods' start code ran: ${r.mods || r.log.match(/mods did not start: .*/)?.[0].slice(0, 400) || "none was called"}`]);
  }
  add("stops-cleanly", r.exit === 0, [`exit ${r.exit}`]);
  add("starts-as-fast-as-java", r.startCpu <= recorded.javaCpuSeconds, [`${r.startCpu.toFixed(0)} CPU seconds, Java ${recorded.javaCpuSeconds.toFixed(0)}`]);
  const images = join(r.aot, fallback ? "" : "images"); // a NeoForge start leaves no image: the pack's own loader weaves it every time
  const size = r.installed ? (!existsSync(images) ? 0 : readdirSync(images, { recursive: true, withFileTypes: true }).filter((f) => f.isFile()).reduce((n, f) => n + statSync(join(f.parentPath, f.name)).size, 0)) : Infinity;
  add("image-under-200-MB", size <= IMAGE_LIMIT, [`${Math.round(size / 1024 / 1024)} MB`]);

  const mine: Seen = facts(r.session);
  const verdict = compare(mine, recorded.runs);
  verdict.steps.forEach((v, i) => {
    // A feature is what every Java run agreed on in a step, by what it is about.
    const sure = new Set(recorded.runs[0].steps[i].facts.filter((f) => recorded.runs.every((run) => run.steps[i].facts.includes(f))).map(group));
    for (const g of [...sure].sort()) {
      const missing = v.missing.filter((f) => group(f) === g).map((f) => `Java only   ${f}`), extra = v.extra.filter((f) => group(f) === g).map((f) => `Blood only  ${f}`);
      const reached = i < r.session.steps.length;
      add(`${v.step}#${g}`, reached && !missing.length && !extra.length, reached ? [...missing, ...extra].slice(0, 12) : [`not reached: ${r.session.failed ?? ""}`]);
    }
  });
  add("chunks", verdict.chunks.alike > 0 && !verdict.chunks.unlike.length, [`${verdict.chunks.alike} alike, not: ${verdict.chunks.unlike.join("; ")}`]);
  const disk = saved(join(r.dir, "world")), left = r.exit === 0 && !r.session.failed;
  for (const g of new Set(recorded.saved.map(([k]) => k.split(" ")[0]))) {
    const wrong = recorded.saved.filter(([k, v]) => k.startsWith(`${g} `) && disk.get(k) !== v).map(([k, v]) => `${k}: Java ${v.slice(0, 160)}, Blood ${disk.get(k)?.slice(0, 160)}`);
    add(`saved#${g}`, left && !wrong.length, left ? wrong.slice(0, 12) : ["the session did not end with a clean stop"]);
  }
  return { pack: pack.name, features, seconds: Math.round((performance.now() - t0) / 1000), engines: fallback ? null : engines(r.startCpu, r.endCpu, r.last.join("\n")) };
}

const args = process.argv.slice(2), json = args.includes("--json"), fallback = args.includes("--fallback"), only = args.find((a) => !a.startsWith("--"));
const PRODUCT = fallback ? "Mojang's server on blood-jvm (fallback, not door two)" : "Hyper MC door-two";
const asked = packs().filter((p) => existsSync(join(recordingOf(p.name), "session.json.gz")) && (!only || p.name === only));
if (!asked.length) throw new Error(`no recorded pack ${only ?? ""}; packs: ${packs().map((p) => p.name).join(" ")}`);
const bin = await program(fallback), harness = sources("door-two", "tools/bot", "truth-pack/server/facts.ts");
const results = await Promise.all(asked.map(async (pack) => {
  const kept = join(CACHE, "scores", `${pack.name}-${sha(bin + harness)}.json`);
  if (existsSync(kept) && !args.includes("--fresh")) return JSON.parse(readFileSync(kept, "utf8")) as Scored;
  const s = await score(bin, pack, args.includes("--fresh"), fallback);
  mkdirSync(dirname(kept), { recursive: true });
  writeFileSync(kept, JSON.stringify(s));
  return s;
}));
const all = results.flatMap((r) => r.features), matched = all.filter((f) => f.pass).length;
if (json) console.log(JSON.stringify({ product: PRODUCT, matched, total: all.length, engines: Object.fromEntries(results.map((r) => [r.pack, r.engines])), features: all.map(({ id, pass }) => ({ id, pass })) }));
else {
  for (const r of results) {
    console.log(`${r.pack}: ${r.features.filter((f) => f.pass).length} of ${r.features.length} (${r.seconds} s)`);
    const e = r.engines;
    if (!fallback) console.log(e ? `  playing: ${(e.bloodShare * 100).toFixed(1)}% of ${e.playSeconds.toFixed(1)} CPU s on the Blood engine, ${e.layerSeconds.toFixed(1)} s in Mojang's compiled classes and the mods (${e.layerCalls} calls). Starting: ${e.startSeconds.toFixed(0)} CPU s, nearly all in that layer` : "  engines: not measured, the server did not run to the end of the session");
    for (const f of r.features) if (only || !f.pass) console.log(`  ${f.pass ? "ok  " : "FAIL"} ${f.id}${f.pass ? "" : `\n${f.why.slice(0, only ? 12 : 1).map((w) => `         ${w.slice(0, 300)}`).join("\n")}`}`);
  }
  console.log(`${PRODUCT}: ${matched} of ${all.length} recorded features match`);
}
process.exit(0);
