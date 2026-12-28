// The whole of ATM10 on the Blood server: every mod the pack's host installs, in one server, from nothing. Builds the
// server, starts it, says where the time and memory went, and once it has started joins it with a protocol bot.
// Exit 0 only when the bot joined the whole pack, flew through it, and was on disk after the server stopped. x86-64 Linux or Windows.
//   bun tools/atm10.ts [minutes]      how long it may take to answer (default 40)
//   bun tools/atm10.ts --memory       under heaptrack until it holds 9 GiB, then which code holds them
//   bun tools/atm10.ts --mods <a,b>   only the jars whose names start so, with what they require: minutes instead of the whole pack
// This is its builder's check, not a score: nothing here is locked, and no real client or Java runs.
import { spawn, spawnSync } from "node:child_process";
import { appendFileSync, copyFileSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { connect } from "node:net";
import { dirname, join } from "node:path";
import { CACHE, freePorts, installed, packs, serverFolder } from "../door-two/pack.ts";
import { jdk, ROOT } from "./lib/fetch.ts";
import { resolvePack } from "./lib/pack.ts";
import { withRequired } from "./lib/mods.ts";

const argv = process.argv.slice(2), only = argv.indexOf("--mods"), FEW = only < 0 ? undefined : argv.splice(only, 2)[1].split(",");
const MEMORY = argv[0] === "--memory", MINUTES = Number((!MEMORY && argv[0]) || 40);
const work = join(ROOT, ".runs", "atm10"), server = join(work, `mchyper-blood${process.platform === "win32" ? ".exe" : ""}`), LOG = join(work, "server.log");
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

let pack = packs().find((p) => p.name === "atm10")!;
if (FEW) {
  const mods = withRequired(join((await resolvePack(pack.from!)), "mods"), FEW);
  pack = { ...pack, name: `atm10-${new Bun.CryptoHasher("sha1").update(mods.join()).digest("hex").slice(0, 8)}`, mods };
  say(`only ${mods.length} of its jars: ${mods.join(" ")}`);
}
await installed(pack);
const ports = await freePorts(), dir = await serverFolder(pack, "whole", ports, false);
// The heap the pack's host gives it; a few of its mods need no more than a small machine has.
if (FEW) writeFileSync(join(dir, "user_jvm_args.txt"), "-Xmx4G\n");
else copyFileSync(join(await resolvePack(pack.from!), "user_jvm_args.txt"), join(dir, "user_jvm_args.txt"));
say(`ATM10 is installed: ${readdirSync(join(dir, "mods")).length} mod jars`);

// The server starts itself again for huge pages (`jvm_posix_huge_heap`), and heaptrack does not follow that: with the
// setting already there it goes on as it is.
const env = { ...process.env, JAVA_HOME: dirname(dirname(jdk(21))), ...(MEMORY && { GLIBC_TUNABLES: "glibc.malloc.hugetlb=1" }) };
const command = [server, "--pack", dir, "--host", "127.0.0.1", "--port", String(ports.game), "--write-world", "--aot-cache", join(CACHE, "atm10-compiled")];
if (MEMORY) command.unshift("heaptrack", "-o", join(work, "heap"));
const child = spawn(command[0], command.slice(1), { cwd: dir, env });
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

/** The server itself, which under heaptrack is not the process started here. */
const pid = () => (MEMORY ? Number(spawnSync("pgrep", ["-f", `^${server} --pack`], { encoding: "utf8" }).stdout.split("\n")[0]) : child.pid);
const resident = () => Number(/VmRSS:\s+(\d+)/.exec(readFileSync(`/proc/${pid()}/status`, "utf8"))?.[1] ?? 0) / 1048576;

/** Resident and swapped GiB and processor seconds of the server, and its resident GiB by kind of mapping. */
const usage = () => {
  try {
    if (process.platform === "win32") {
      const r = spawnSync("powershell.exe", ["-NoProfile", "-Command", `$p = Get-Process -Id ${child.pid}; "{0:N1} GiB resident, {1:N1} GiB committed, {2:N0} processor s" -f ($p.WorkingSet64/1GB), ($p.PrivateMemorySize64/1GB), $p.CPU`], { encoding: "utf8" });
      return r.stdout.trim() || "gone";
    }
    const id = pid(), stat = readFileSync(`/proc/${id}/stat`, "utf8"), f = stat.slice(stat.lastIndexOf(")") + 2).split(" ");
    const swapped = Number(/VmSwap:\s+(\d+)/.exec(readFileSync(`/proc/${id}/status`, "utf8"))?.[1] ?? 0) / 1048576;
    const kinds = new Map<string, number>();
    let kind = "";
    for (const line of readFileSync(`/proc/${id}/smaps`, "utf8").split("\n")) {
      const map = /^[0-9a-f]+-[0-9a-f]+ (\S+) \S+ \S+ \S+ *(.*)$/.exec(line);
      if (map) kind = map[1].includes("x") && !map[2] ? "compiled code" : map[2] === "" ? "unnamed memory" : map[2].startsWith("[") ? map[2] : "files";
      else if (line.startsWith("Rss:") || line.startsWith("Swap:")) kinds.set(kind, (kinds.get(kind) ?? 0) + Number(line.split(/\s+/)[1]) / 1048576);
    }
    const by = [...kinds].filter(([, g]) => g >= 0.05).sort((a, b) => b[1] - a[1]).map(([k, g]) => `${k} ${g.toFixed(1)}`).join(", ");
    return `${resident().toFixed(1)} GiB (${swapped.toFixed(1)} swapped; ${by}), ${((Number(f[11]) + Number(f[12])) / 100).toFixed(0)} processor s`;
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
  if (MEMORY) try { if (resident() > 9) break; } catch { /* not started yet */ }
  if (Date.now() - began > next) (next += 30_000), say(`still starting: ${usage()}`);
}
say(up ? `THE SERVER IS UP: ${usage()}` : ended ? `THE SERVER STOPPED (${ended})` : `NO ANSWER after ${MINUTES} min: ${usage()}`);

// Where a server that never answered is: its threads' stacks, three times.
if (!up && !ended && !MEMORY && process.platform === "linux") for (let i = 0; i < 3; i++, await Bun.sleep(10_000)) {
  const r = spawnSync("sudo", ["gdb", "-p", String(pid()), "-batch", "-ex", "thread apply all bt 25"], { encoding: "utf8", maxBuffer: 1 << 26 });
  say(`stacks ${i + 1}:\n${(r.stdout ?? String(r.error)).slice(0, 30_000)}`);
}

let joined = false;
if (up) {
  // Not spawnSync: a server whose log nobody reads stops at its next line.
  const bot = Bun.spawn([process.execPath, join(ROOT, "tools", "bot", "join-check.ts"), "--attach", `127.0.0.1:${ports.game}`, "--pack", dir, "--bots", "1", "--seconds", "30"], { cwd: ROOT, stdout: "pipe", stderr: "pipe", timeout: 600_000 });
  const [out, err, status] = await Promise.all([new Response(bot.stdout).text(), new Response(bot.stderr).text(), bot.exited]);
  joined = status === 0;
  say(`the bot ${joined ? "joined" : "did NOT get in"}: ${usage()}\n${(out + err).slice(-6000)}`);
}
if (MEMORY && !ended) process.kill(pid()!, "SIGTERM");
else child.kill("SIGTERM");
for (let i = 0; i < 900 && !ended; i++) await Bun.sleep(1000);
if (!ended) child.kill("SIGKILL");
say(`stopped: ${ended ?? "by force"}`);
// What a stopped server has to leave behind: the land it showed and the player who was in it.
const files = (d: string) => { try { return readdirSync(join(dir, "world", d)).filter((f) => statSync(join(dir, "world", d, f)).size > 0).length; } catch { return 0; } };
const regions = files("region"), players = files("playerdata");
say(`saved: ${regions} region files, ${players} players`);
if (MEMORY) {
  const file = readdirSync(work).find((f) => f.startsWith("heap."))!;
  const r = spawnSync("heaptrack_print", ["-f", join(work, file), "-a", "0", "-T", "0", "-l", "0", "-p", "1", "-n", "40", "-s", "4"], { encoding: "utf8", maxBuffer: 1 << 28 });
  say(`who holds the memory at its peak:\n${r.stdout}${r.stderr}`);
  process.exit(0);
}
process.exit(joined && ended === "status 0" && regions > 0 && players > 0 ? 0 : 1);
