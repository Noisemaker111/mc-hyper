// Starts a real modded client once, with no screen, and says what the drop-in did in it: `bun agent/client.ts CLIENT [plain|dropin] [--seconds N] [--options a,b]`.
// This is the client's recorder, not an edit loop: families are built against agent/bench-client/, and Judge.java replays the classes a start saved.
//
// CLIENT holds what a launcher installs and a player has: libraries/, versions/<id>/<id>.json (NeoForge's and the game's), assets/, and game/ (mods/, config/,
// options.txt, saves/<one world>). Every start plays a copy of game/. It runs on its own Xvfb display with Mesa's software OpenGL and a silent sound device, so
// it says nothing about FPS: the graphics driver here is the processor.
import { cpSync, existsSync, linkSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { dirname, join, resolve } from "node:path";
import { jdk } from "../tools/lib/fetch.ts";

interface Library { name: string; downloads: { artifact: { path: string; url: string; sha1: string } }; rules?: { action: string; os?: { name?: string } }[] }
type Argument = string | { rules: unknown };
interface Version { id: string; inheritsFrom?: string; mainClass: string; libraries: Library[]; assetIndex: { id: string }; arguments: { game: Argument[]; jvm: Argument[] } }

const args = process.argv.slice(2);
const flag = (name: string) => { const i = args.indexOf(name); return i < 0 ? undefined : args.splice(i, 2)[1]; };
const seconds = Number(flag("--seconds") ?? 40), options = flag("--options") ?? "";
const [folder, side = "dropin"] = args;
if (!folder || !["plain", "dropin"].includes(side)) throw new Error("usage: bun agent/client.ts CLIENT [plain|dropin] [--seconds N] [--options agent,options]");
if (process.platform !== "linux" || !Bun.which("Xvfb")) throw new Error("needs Linux with Xvfb: a client is never started on a person's screen");

const root = resolve(folder), libraries = join(root, "libraries"), run = join(root, "runs", side), game = join(run, "game"), natives = join(root, "natives");
const versions = readdirSync(join(root, "versions")).map((v) => JSON.parse(readFileSync(join(root, "versions", v, `${v}.json`), "utf8")) as Version);
const loader = versions.find((v) => v.inheritsFrom), base = versions.find((v) => v.id === loader?.inheritsFrom);
if (!loader || !base) throw new Error(`${root}/versions needs a loader's version and the one it inherits from`);

/** The libraries this machine needs, the loader's own version of one before the game's; a missing one comes from where the version file says. */
const chosen = new Map<string, Library>();
for (const l of [...loader.libraries, ...base.libraries]) {
  if (l.rules && !l.rules.some((r) => r.action === "allow" && (!r.os?.name || r.os.name === "linux"))) continue;
  const [group, name, , kind] = l.name.split("@")[0].split(":"), key = `${group}:${name}:${kind ?? ""}`;
  if (!chosen.has(key)) chosen.set(key, l);
}
await Promise.all([...chosen.values()].map(async ({ downloads: { artifact: a } }) => {
  const file = join(libraries, a.path);
  if (existsSync(file)) return;
  const bytes = new Uint8Array(await (await fetch(a.url)).arrayBuffer());
  const sum = createHash("sha1").update(bytes).digest("hex");
  if (sum !== a.sha1) throw new Error(`${a.url}: sha1 ${sum}, not ${a.sha1}`);
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, bytes);
}));

rmSync(run, { recursive: true, force: true });
for (const d of [game, natives]) mkdirSync(d, { recursive: true });
for (const e of readdirSync(join(root, "game"))) if (e !== "mods" && e !== "logs") cpSync(join(root, "game", e), join(game, e), { recursive: true });
mkdirSync(join(game, "mods"));
for (const m of readdirSync(join(root, "game", "mods"))) linkSync(join(root, "game", "mods", m), join(game, "mods", m));
const world = readdirSync(join(game, "saves"))[0];
rmSync(join(game, "saves", world, "session.lock"), { force: true });

const values: Record<string, string> = {
  library_directory: libraries, classpath_separator: ":", version_name: loader.id, natives_directory: natives, launcher_name: "mc-hyper", launcher_version: "1",
  classpath: [...[...chosen.values()].map((l) => join(libraries, l.downloads.artifact.path)), join(root, "versions", base.id, `${base.id}.jar`)].join(":"),
  auth_player_name: "Recorder", game_directory: game, assets_root: join(root, "assets"), assets_index_name: base.assetIndex.id, auth_uuid: "00000000-0000-0000-0000-000000000001",
  auth_access_token: "0", clientid: "0", auth_xuid: "0", user_type: "legacy", version_type: "release",
};
const fill = (list: Argument[]) => list.filter((a): a is string => typeof a === "string").map((a) => a.replace(/\$\{(\w+)\}/g, (_, k) => values[k] ?? ""));
const agent = side === "dropin" ? [`-javaagent:${join(import.meta.dir, "..", "build", "mc-hyper.jar")}=out=${join(run, "mc-hyper")},dump=wanted${options ? "," + options : ""}`] : [];

const xvfb = Bun.spawn(["Xvfb", "-displayfd", "1", "-screen", "0", "1280x720x24", "-nolisten", "tcp"], { stdout: "pipe", stderr: "ignore" });
let display = "";
for await (const part of xvfb.stdout) { display += new TextDecoder().decode(part); if (display.includes("\n")) break; }
if (!display.trim()) throw new Error("Xvfb did not start");
const started = performance.now(), log = join(run, "client.log"), out = Bun.file(log).writer();
const child = Bun.spawn([
  jdk(21), "-Xms2G", "-Xmx5G", ...agent, "-XX:+UnlockDiagnosticVMOptions", "-XX:+DebugNonSafepoints", `-Djava.library.path=${natives}`, `-Dorg.lwjgl.system.SharedLibraryExtractPath=${natives}`,
  ...fill(loader.arguments.jvm.map((a) => (typeof a === "string" ? a.replace("${version_name}.jar", `${base.id}.jar`) : a))), "-cp", values.classpath, loader.mainClass, ...fill(base.arguments.game), ...fill(loader.arguments.game), "--width", "1280", "--height", "720", "--quickPlaySingleplayer", world,
], { cwd: game, stdout: "pipe", stderr: "pipe", env: { ...process.env, DISPLAY: `:${display.trim()}`, ALSOFT_DRIVERS: "null", LIBGL_ALWAYS_SOFTWARE: "1", WAYLAND_DISPLAY: "" } });

const jcmd = (...what: string[]) => Bun.spawnSync([join(dirname(jdk(21)), "jcmd"), String(child.pid), ...what]).stdout.toString();
let live = 0, stopping = false;
/** A client that waits at a screen says so with a picture of it, not with silence. */
const stuck = setTimeout(() => {
  if (live) return;
  const picture = join(run, "stuck.png");
  Bun.spawnSync(["ffmpeg", "-y", "-loglevel", "error", "-f", "x11grab", "-video_size", "1280x720", "-i", `:${display.trim()}`, "-frames:v", "1", picture]);
  writeFileSync(join(run, "stuck.txt"), jcmd("Thread.print"));
  console.error(`not in the world after 150 s; what is on its screen: ${picture}`);
  child.kill("SIGKILL");
}, 150_000);
stuck.unref();
async function read(stream: ReadableStream<Uint8Array>) {
  let rest = "";
  for await (const part of stream) {
    const text = new TextDecoder().decode(part);
    out.write(text);
    rest += text;
    const lines = rest.split("\n");
    rest = lines.pop()!;
    for (const l of lines) if (!live && / joined the game/.test(l)) {
      live = performance.now();
      console.log(`in the world after ${((live - started) / 1000).toFixed(0)} s`);
      setTimeout(() => jcmd("JFR.start", "name=play", "settings=profile"), 5000);
      setTimeout(() => {
        stopping = true;
        jcmd("JFR.stop", "name=play", `filename=${join(run, "play.jfr")}`);
        child.kill("SIGTERM");
        setTimeout(() => child.kill("SIGKILL"), 15_000).unref();
      }, (seconds + 5) * 1000);
    }
  }
}
await Promise.all([read(child.stdout), read(child.stderr), child.exited]);
await out.end();
xvfb.kill();
if (!stopping) {
  console.log(readFileSync(log, "utf8").split("\n").slice(-40).join("\n"));
  console.error(`the client ended by itself (exit ${child.exitCode}); whole log: ${log}`);
  process.exit(1);
}
console.log(`played ${seconds} s with ${readdirSync(join(game, "mods")).length} mods; profile ${join(run, "play.jfr")}`);
const errors = readFileSync(log, "utf8").split("\n").filter((l) => /SHADOW MISMATCH|VerifyError|LinkageError|NoSuchFieldError|NoSuchMethodError|mc-hyper\].*(OFF|NOT)/.test(l));
if (errors.length) console.log(`errors:\n${[...new Set(errors)].slice(0, 20).join("\n")}`);
if (side === "dropin") {
  const said = readFileSync(join(run, "mc-hyper", "mc-hyper.log"), "utf8").split("\n");
  console.log("\nstayed the game's own:");
  for (const l of new Set(said.filter((l) => /stays stock: /.test(l)).map((l) => l.replace(/^\S+ /, "")))) console.log("  " + l.slice(0, 700));
  console.log("\nran:");
  for (const s of JSON.parse(readFileSync(join(run, "mc-hyper", "manifest.json"), "utf8")).shadow as { id: string; state: string; calls: number; verified: number; mismatches: number }[])
    if (s.calls) console.log(`  ${s.id.padEnd(36)} ${String(s.calls).padStart(10)} calls ${String(s.verified).padStart(8)} checked ${s.mismatches} wrong${s.state === "active" ? "" : "  " + s.state}`);
}
