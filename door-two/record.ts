// Plays the session against the pack on real Java, three times, and keeps what every run did. The only thing here that
// starts a stock server; builders never run it, a changed recording is for whoever keeps the lock.
//   bun door-two/record.ts <pack> [--fresh]
import { createWriteStream, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { gzipSync } from "node:zlib";
import { discoverServerNeoforgeChannels } from "../tools/bot/bot.ts";
import { deserializeNfChannels, serializeNfChannels, type NfChannels } from "../tools/bot/neoforge.ts";
import { jdk } from "../tools/lib/fetch.ts";
import { exec } from "../tools/lib/proc.ts";
import { Rcon } from "../tools/lib/server.ts";
import { CACHE, channelNames, freePorts, installed, javaArguments, modIds, packs, RCON_PASSWORD, recordingOf, serverFolder, type Pack, type Ports, type Recorded } from "./pack.ts";
import { saved } from "./saved.ts";
import { facts, play, script, up, type Plan, type Seen } from "./session.ts";

const say = (m: string) => console.error(m);

/** CPU seconds a process has used. */
const cpu = (pid: number) => { const f = readFileSync(`/proc/${pid}/stat`, "utf8").split(") ")[1].split(" "); return (Number(f[11]) + Number(f[12])) / 100; };

async function onJava<T>(pack: Pack, tag: string, world: boolean, use: (ports: Ports, dir: string) => Promise<T>): Promise<{ made: T; dir: string; started: number }> {
  const ports = await freePorts(), dir = await serverFolder(pack, tag, ports, world);
  const server = Bun.spawn([jdk(21), pack.mods === "all" ? "-Xmx8G" : "-Xmx3G", "-XX:-FlightRecorder", ...javaArguments(dir, pack)], { cwd: dir, stdin: "ignore", stdout: "pipe", stderr: Bun.file(join(dir, "err.log")) });
  const log = createWriteStream(join(dir, "out.log"));
  let started = 0;
  const reading = (async () => {
    const decoder = new TextDecoder();
    for await (const d of server.stdout) { log.write(d); if (!started && decoder.decode(d).includes("Done (")) started = cpu(server.pid); }
  })();
  try {
    const made = await use(ports, dir);
    const rcon = await Rcon.connect(ports.rcon, RCON_PASSWORD);
    await rcon.cmd("stop").catch(() => {});
    if ((await server.exited) !== 0) throw new Error(`Java stopped with ${server.exitCode}: ${dir}`);
    await reading;
    return { made, dir, started };
  } finally { if (server.exitCode === null) { server.kill("SIGKILL"); await server.exited; } }
}

const pack = packs().find((p) => p.name === process.argv[2]);
if (!pack) throw new Error(`usage: bun door-two/record.ts <${packs().map((p) => p.name).join(" | ")}> [--fresh]`);
const out = recordingOf(pack.name), kept = join(CACHE, "takes", pack.name);
if (process.argv.includes("--fresh")) rmSync(kept, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
mkdirSync(kept, { recursive: true });
const plan = script(modIds(await installed(pack)));

// First the world, so that every run starts from the same one, and the channels a client with these mods declares.
const declared = join(kept, "channels.json");
if (!existsSync(declared)) {
  let channels: NfChannels | undefined;
  const first = await onJava(pack, "world", false, async (ports, dir) => {
    await up(ports.rcon);
    if (pack.loader === "neoforge") channels = await discoverServerNeoforgeChannels("127.0.0.1", ports.game, "1.21.1", say, channelNames(dir));
    const rcon = await Rcon.connect(ports.rcon, RCON_PASSWORD);
    await rcon.cmd("forceload add -80 -80 95 95");
    await Bun.sleep(5000);
    await rcon.cmd("forceload remove all");
  });
  await exec(["tar", "-cJf", join(out, "world.tar.xz"), "--exclude=session.lock", "-C", first.dir, "world"]);
  rmSync(first.dir, { recursive: true });
  writeFileSync(declared, JSON.stringify(channels ? serializeNfChannels(channels) : null));
}
const known = JSON.parse(readFileSync(declared, "utf8")), channels = known ? deserializeNfChannels(known) : undefined;

/** Finished takes are kept, so a recording that was cut short goes on where it stopped. */
type Take = { plan: Plan; seen: Seen; saved: [string, string][]; cpu: number };
const takes = await Promise.all([1, 2, 3].map(async (n): Promise<Take> => {
  const file = join(kept, `take${n}.json`);
  if (existsSync(file)) return JSON.parse(readFileSync(file, "utf8"));
  const run = await onJava(pack, `take${n}`, true, (ports) => play(ports.game, ports.rcon, plan, false, channels, (line) => say(`${n}${line}`)));
  if (run.made.failed) throw new Error(`take ${n}: ${run.made.failed}`);
  const take: Take = { plan: run.made.steps.map(({ name, sent, ticks }) => ({ name, sent, ticks })), seen: facts(run.made), saved: [...saved(join(run.dir, "world"))], cpu: run.started };
  writeFileSync(file, JSON.stringify(take));
  rmSync(run.dir, { recursive: true });
  return take;
}));
const disks = takes.map((t) => new Map(t.saved));
const recorded: Recorded = {
  at: new Date().toISOString(), plan: takes[0].plan, runs: takes.map((t) => t.seen),
  saved: takes[0].saved.filter(([k, v]) => disks.every((d) => d.get(k) === v)).sort(),
  javaCpuSeconds: Math.min(...takes.map((t) => t.cpu)),
};
writeFileSync(join(out, "session.json.gz"), gzipSync(JSON.stringify(recorded), { level: 9 }));
say(`${pack.name}: ${recorded.plan.length} steps, ${recorded.saved.length} saved facts, Java used ${recorded.javaCpuSeconds.toFixed(0)} CPU seconds to start`);
