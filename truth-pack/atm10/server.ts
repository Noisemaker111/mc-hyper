// The pack's server folder and the run of one server in it, for the recorder (stock) and the scorer (ours).
import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { appendFileSync, copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, dirname, join, relative } from "node:path";
import { jdk } from "../../tools/lib/fetch.ts";
import { CACHE, freePorts, installed, packs, RCON_PASSWORD, serverFolder } from "../../door-two/pack.ts";
import { resolvePack } from "../../tools/lib/pack.ts";
import { withRequired } from "../../tools/lib/mods.ts";
import { Rcon } from "./rcon.ts";
import { game } from "./network.ts";
import { ask, FEW, Stopped, type Family } from "./questions.ts";

export async function folder(tag: string) {
  let pack = packs().find((p) => p.name === "atm10")!;
  if (FEW) pack = { ...pack, name: `atm10-${FEW.join("+")}`, mods: withRequired(join(await resolvePack(pack.from!), "mods"), FEW) };
  await installed(pack);
  const ports = await freePorts(), dir = await serverFolder(pack, tag, ports, false);
  // The heap the pack's host gives it; a few of its mods need no more than a small machine has.
  if (FEW) writeFileSync(join(dir, "user_jvm_args.txt"), "-Xmx3G\n");
  else copyFileSync(join(await resolvePack(pack.from!), "user_jvm_args.txt"), join(dir, "user_jvm_args.txt"));
  // A few mods answer by the pack's own settings, as they did in the full pack.
  if (FEW) for (const d of ["config", "defaultconfigs"]) cpSync(join(await resolvePack(pack.from!), d), join(dir, d), { recursive: true });
  appendFileSync(join(dir, "server.properties"), "level-type=minecraft\\:flat\ngenerate-structures=false\nspawn-monsters=false\n");
  beside(dir);
  game.port = ports.game;
  return { dir, ports };
}

/** Puts `ask/Asker.java` among the pack's mods, compiled once per source+classpath hash and reused across folders and runs. */
function beside(dir: string) {
  const source = join(import.meta.dir, "ask");
  // The game as NeoForge patched it, then as named; not the obfuscated jars, whose classes go by the same names.
  const rank = (jar: string) => (/neoforge-[\d.]+-server\.jar$/.test(jar) ? 0 : jar.endsWith("-srg.jar") ? 1 : 2);
  const jars = [...new Bun.Glob("libraries/**/*.jar").scanSync({ cwd: dir, absolute: true })].filter((j) => !/net\/minecraft\/server\/.*(-slim|-unpacked|server-1\.21\.1)\.jar$/.test(j)).sort((a, b) => rank(a) - rank(b) || (a < b ? -1 : 1));
  const javaBin = jdk(21);
  const h = createHash("sha256");
  h.update(javaBin).update("\0");
  for (const rel of [...new Bun.Glob("**/*").scanSync({ cwd: source })].sort()) {
    const full = join(source, rel);
    if (!statSync(full).isFile()) continue;
    h.update(rel).update("\0").update(readFileSync(full)).update("\0");
  }
  for (const j of jars) {
    const st = statSync(j);
    h.update(relative(dir, j)).update("\0").update(`${st.size}:${st.mtimeMs}`).update("\0");
  }
  const cacheDir = join(CACHE, "mhask");
  const cached = join(cacheDir, `${h.digest("hex").slice(0, 20)}.jar`);
  if (!existsSync(cached)) {
    mkdirSync(cacheDir, { recursive: true });
    const tmp = mkdtempSync(join(tmpdir(), "mhask-build-"));
    try {
      const classes = join(tmp, "classes");
      const argsFile = join(tmp, "mhask.args");
      const part = `${cached}.${process.pid}.part`;
      const must = (args: string[]) => { if (spawnSync(args[0]!, args.slice(1), { stdio: "inherit" }).status !== 0) throw new Error(`${args[0]} failed`); };
      mkdirSync(classes);
      writeFileSync(argsFile, `-nowarn -proc:none -d ${classes} -cp ${jars.join(delimiter)} ${join(source, "Asker.java")}\n`);
      must([join(dirname(javaBin), "javac"), `@${argsFile}`]);
      must([join(dirname(javaBin), "jar"), "cf", part, "-C", classes, ".", "-C", source, "META-INF"]);
      renameSync(part, cached);
    } finally {
      rmSync(tmp, { recursive: true, force: true });
    }
  }
  copyFileSync(cached, join(dir, "mods", "mhask.jar"));
}

/** GB of this machine still free (with swap) and GB swapped out, on Linux. */
function memory() {
  let text: string;
  try { text = readFileSync("/proc/meminfo", "utf8"); } catch { return undefined; }
  const gb = (name: string) => Number(new RegExp(`${name}:\\s+(\\d+)`).exec(text)?.[1] ?? 0) / 1024 / 1024;
  return { free: gb("MemAvailable") + gb("SwapFree"), swapped: gb("SwapTotal") - gb("SwapFree") };
}

/** Starts a server, keeps its log in `log`, and waits until it answers RCON. */
export async function start(command: string[], dir: string, port: number, log: string, minutes: number, env: NodeJS.ProcessEnv = process.env) {
  writeFileSync(log, "");
  const child = spawn(command[0]!, command.slice(1), { cwd: dir, env });
  let ended: string | undefined;
  child.on("exit", (code, signal) => (ended = signal ?? `status ${code}`));
  // A server that fills the machine takes GitHub's runner with it, and every answer held. It is killed while there is
  // still room, and what it held is logged as it grows.
  let starved = false, seen = 0;
  const watch = setInterval(() => {
    if (ended) return clearInterval(watch);
    const held = memory();
    if (!held) return;
    if (Date.now() - seen > 120_000) (seen = Date.now()), console.log(`memory: ${held.free.toFixed(1)} GB free, ${held.swapped.toFixed(1)} GB swapped`);
    if (held.free < 1.5 || held.swapped > 14) (starved = true), console.log(`the server is killed: ${held.free.toFixed(1)} GB free, ${held.swapped.toFixed(1)} GB swapped`), child.kill("SIGKILL");
  }, 5000);
  watch.unref();
  for (const stream of [child.stdout, child.stderr]) stream.on("data", (d: Buffer) => appendFileSync(log, d));
  const from = Date.now();
  let rcon: Rcon | undefined;
  for (let next = 120_000; !rcon; await Bun.sleep(2000)) {
    if (ended) throw new Error(`the server stopped (${ended}) before it answered`);
    if (Date.now() - from > minutes * 60_000) throw (child.kill("SIGKILL"), new Error(`no answer after ${minutes} min`));
    if (Date.now() - from > next) (next += 120_000), console.log(`still starting after ${((Date.now() - from) / 60_000).toFixed(0)} min`);
    rcon = await Rcon.open(port, RCON_PASSWORD).catch(() => undefined);
  }
  console.log(`the server answers after ${((Date.now() - from) / 1000).toFixed(0)} s`);
  // The world is thrown away after, and a server that crashed or hangs never ends by itself.
  const stop = async () => {
    rcon!.close();
    child.kill("SIGTERM");
    for (let i = 0; i < 15 && !ended; i++) await Bun.sleep(1000);
    if (!ended) child.kill("SIGKILL");
  };
  return { rcon, stop, ended: () => ended, starved: () => starved };
}

type Running = Awaited<ReturnType<typeof start>>;

/**
 * One asking of every question, over as many servers as it takes. When a server stops answering, what stood on the stage
 * is asked one thing at a time on the next one, and a thing that was alone there is left unanswered and named in `stops`.
 * It gives up after `until`, so that what there is can still be written down.
 */
export function asker(boot: () => Promise<Running>, until: number, stopped: string[] = []) {
  let running: Running | undefined, restarts = 0;
  // What took a server down before, as `thing: why`, is not asked of it again.
  const stops = [...stopped], killers = new Set<string>(stops.map((s) => s.slice(0, s.indexOf(": ")))), alone = new Set<string>();
  return {
    stops,
    async ask(all: Family[], shift: number, answers: Map<string, string[]>, log: (line: string) => void) {
      // A server takes long to start: none is started when every answer is already held.
      if (all.every((f) => f.questions.every((q) => answers.has(q.thing) || killers.has(q.thing)))) return;
      while (Date.now() < until && restarts <= 60) {
        running ??= await boot();
        try {
          await ask(running.rcon, all, shift, (thing, said) => void answers.set(thing, said), log, new Set([...answers.keys(), ...killers]), alone);
          return;
        } catch (e) {
          if (!(e instanceof Stopped)) throw e;
          const why = `${e.stage.length === 1 ? e.stage[0] : `one of ${e.stage.length} from ${e.stage[0]}`}: ${e.message}${running.ended() ? ` (${running.ended()})` : ""}`;
          log(`THE SERVER STOPPED ANSWERING after ${answers.size} things, at ${why}`);
          // A server out of room has held too much for too long: nothing on the stage is to blame.
          if (running.starved()) log("out of memory: a fresh server goes on where this one stopped");
          else if (e.stage.length === 1) killers.add(e.stage[0]!), stops.push(why);
          else for (const thing of e.stage) alone.add(thing);
          if (!e.stage.length && !running.starved()) stops.push(why);
          await running.stop();
          running = undefined, restarts++;
        }
      }
    },
    stop: async () => running?.stop(),
  };
}
