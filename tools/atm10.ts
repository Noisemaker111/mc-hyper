// The whole of ATM10 on the Blood server: every mod the pack's host installs, in one server, from nothing. Builds the
// server, starts it, says where the time and memory went, and once it has started joins it with a protocol bot.
// Exit 0 only when the bot joined the whole pack. x86-64 Linux.
//   bun tools/atm10.ts [minutes]      how long it may take to answer (default 40)
// This is its builder's check, not a score: nothing here is locked, and no real client or Java runs.
import { spawn, spawnSync } from "node:child_process";
import { appendFileSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { connect } from "node:net";
import { dirname, join } from "node:path";
import { CACHE, freePorts, installed, packs, serverFolder } from "../door-two/pack.ts";
import { jdk, ROOT } from "./lib/fetch.ts";

const MINUTES = Number(process.argv[2] ?? 40);
const work = join(ROOT, ".runs", "atm10"), server = join(work, "mchyper-blood"), LOG = join(work, "server.log");
mkdirSync(work, { recursive: true });
writeFileSync(LOG, "");
const began = Date.now(), at = () => `${((Date.now() - began) / 1000).toFixed(0).padStart(5)}s`;
const say = (line: string) => { const l = `${at()} ${line}`; console.log(l); appendFileSync(LOG, `${l}\n`); };

const must = (args: string[], cwd: string) => {
  if (spawnSync(args[0], args.slice(1), { cwd, stdio: "inherit" }).status !== 0) throw new Error(`${args.join(" ")} failed`);
};
must(["blood", "pkg", "fetch"], ROOT);
must(["blood", "build", "mchyper_blood.main", "--dev", "--opt", "1", "--symbols", "-o", server], join(ROOT, "blood-server", "app"));
say("the server is built");

const pack = packs().find((p) => p.name === "atm10")!;
await installed(pack);
const ports = await freePorts(), dir = await serverFolder(pack, "whole", ports, false);
say(`ATM10 is installed: ${readdirSync(join(dir, "mods")).length} mod jars`);

const env = { ...process.env, JAVA_HOME: dirname(dirname(jdk(21))) };
const child = spawn(server, ["--pack", dir, "--host", "127.0.0.1", "--port", String(ports.game), "--write-world", "--aot-cache", join(CACHE, "atm10-compiled")], { cwd: dir, env });
let ended: string | undefined;
child.on("exit", (code, signal) => (ended = signal ?? `status ${code}`));
// A mod may log a line for every block; the whole log is kept in the file and the start of each kind is shown.
const shown = new Map<string, number>();
for (const stream of [child.stdout, child.stderr]) {
  let rest = "";
  stream.on("data", (d: Buffer) => {
    const lines = (rest + d).split("\n");
    rest = lines.pop()!;
    for (const line of lines) {
      appendFileSync(LOG, `${at()} ${line}\n`);
      const kind = line.replace(/\d+/g, "#").slice(0, 60), n = (shown.get(kind) ?? 0) + 1;
      shown.set(kind, n);
      if (n <= 5) console.log(`${at()} ${line.slice(0, 400)}`);
    }
  });
}

/** Resident GiB and processor seconds of the server. */
const usage = () => {
  try {
    const rss = Number(/VmRSS:\s+(\d+)/.exec(readFileSync(`/proc/${child.pid}/status`, "utf8"))?.[1] ?? 0) / 1048576;
    const stat = readFileSync(`/proc/${child.pid}/stat`, "utf8"), f = stat.slice(stat.lastIndexOf(")") + 2).split(" ");
    return `${rss.toFixed(1)} GiB, ${((Number(f[11]) + Number(f[12])) / 100).toFixed(0)} processor s`;
  } catch { return "gone"; }
};
const answers = () => new Promise<boolean>((done) => {
  // The game's port opens before the pack loads; the server opens RCON last.
  const s = connect(ports.rcon, "127.0.0.1", () => (s.destroy(), done(true)));
  s.on("error", () => done(false));
});

let up = false;
for (let next = 30_000; !ended && Date.now() - began < MINUTES * 60_000; await Bun.sleep(1000)) {
  if ((up = await answers())) break;
  if (Date.now() - began > next) (next += 30_000), say(`still starting: ${usage()}`);
}
say(up ? `THE SERVER IS UP: ${usage()}` : ended ? `THE SERVER STOPPED (${ended})` : `NO ANSWER after ${MINUTES} min: ${usage()}`);

// Where a server that never answered is: its threads' stacks, three times.
if (!up && !ended) for (let i = 0; i < 3; i++, await Bun.sleep(10_000)) {
  const r = spawnSync("sudo", ["gdb", "-p", String(child.pid), "-batch", "-ex", "thread apply all bt 25"], { encoding: "utf8", maxBuffer: 1 << 26 });
  say(`stacks ${i + 1}:\n${(r.stdout ?? String(r.error)).slice(0, 30_000)}`);
}

let joined = false;
if (up) {
  // Not spawnSync: a server whose log nobody reads stops at its next line.
  const bot = Bun.spawn([process.execPath, join(ROOT, "tools", "bot", "join-check.ts"), "--attach", `127.0.0.1:${ports.game}`, "--bots", "1", "--seconds", "30"], { cwd: ROOT, stdout: "pipe", stderr: "pipe", timeout: 600_000 });
  const [out, err, status] = await Promise.all([new Response(bot.stdout).text(), new Response(bot.stderr).text(), bot.exited]);
  joined = status === 0;
  say(`the bot ${joined ? "joined" : "did NOT get in"}: ${usage()}\n${(out + err).slice(-6000)}`);
}
child.kill("SIGTERM");
for (let i = 0; i < 120 && !ended; i++) await Bun.sleep(1000);
if (!ended) child.kill("SIGKILL");
say(`stopped: ${ended ?? "by force"}`);
process.exit(joined ? 0 : 1);
