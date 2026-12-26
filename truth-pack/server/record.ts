// The recorder: the one thing in this repo that boots the real Minecraft server. It plays each round
// of rounds.ts on stock with Mojang's own client code (StockClient.java, no window), all takes at
// once, keeps what the takes agree on and signs the pack. Builders never run it: what it writes is
// refused by door without the recorder's signature.
//   bun truth-pack/server/record.ts world              the worlds every round starts from
//   bun truth-pack/server/record.ts <round> [takes]    adds takes of a round until there are that many (5)
//   bun truth-pack/server/record.ts derive             the facts again from the kept traces, no game
//   bun truth-pack/server/record.ts sign               signs the lock over every locked file as it now is
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { gunzipSync, gzipSync } from "node:zlib";
import { agreeLight, GRACE, lightsOf, reliable, TICKS, type Light } from "./compare.ts";
import { WHOLE, observe, saved, unordered, type Names } from "./facts.ts";
import { CACHE, HERE, PACK, RAW, type Line, type Recorded, frames, lines, load, marks, onClockOf, placeWorld, save, stockFolder } from "./pack.ts";
import { PLAYERS, PROPERTIES, ROUNDS } from "./rounds.ts";
import { wireFacts } from "./socket.ts";

const java = join(process.env.JAVA_HOME ?? "/usr", "bin/java");
const traces = RAW, worlds = join(CACHE, "worlds");
const PASSWORD = "recorder";
const jars = (dir: string): string[] => readdirSync(dir, { withFileTypes: true }).flatMap((e) =>
  e.isDirectory() ? jars(join(dir, e.name)) : e.name.endsWith(".jar") ? [join(dir, e.name)] : []);
const run = (cmd: string[], cwd = CACHE) => {
  const r = spawnSync(cmd[0], cmd.slice(1), { cwd, encoding: "utf8", maxBuffer: 1 << 28 });
  if (r.status !== 0) throw new Error(`${cmd.slice(0, 3).join(" ")}: ${(r.stderr || r.stdout).slice(-3000)}`);
  return r.stdout;
};

/** A class archive halves a JVM's start. The first process to want one leaves it behind. */
const archiving = new Set<string>();
function archive(name: string): string[] {
  const file = join(CACHE, `${name}.jsa`);
  if (existsSync(file)) return [`-XX:SharedArchiveFile=${file}`, "-Xlog:cds=off"];
  if (archiving.has(name)) return [];
  archiving.add(name);
  return [`-XX:ArchiveClassesAtExit=${file}`, "-Xlog:cds=off"];
}

const children: { kill: (s?: NodeJS.Signals) => void }[] = [];
process.on("exit", () => children.forEach((c) => c.kill("SIGKILL")));

const freePort = () => {
  const s = Bun.listen({ hostname: "127.0.0.1", port: 0, socket: { data() {} } });
  const { port } = s;
  s.stop(true);
  return port;
};

async function boot(stock: string, dir: string, quick = true) {
  const port = freePort(), rcon = freePort();
  // Its own log, or a restarted server looks ready from the last one's.
  const log = join(dir, `server-${port}.log`);
  const flat = existsSync(join(dir, "flat"));
  const set = { ...PROPERTIES, ...(flat && { "level-type": "minecraft\\:flat" }), "server-port": port, "enable-rcon": true, "rcon.port": rcon,
    "rcon.password": PASSWORD, "server-ip": "127.0.0.1", "broadcast-rcon-to-ops": false };
  writeFileSync(join(dir, "server.properties"), Object.entries(set).map(([k, v]) => `${k}=${v}\n`).join(""));
  writeFileSync(join(dir, "eula.txt"), "eula=true\n");
  const proc = Bun.spawn([java, "-Xmx2G", "-XX:+UseSerialGC", ...(quick ? ["-XX:TieredStopAtLevel=1", ...archive("server")] : []), "-cp", [...jars(join(stock, "libraries")), ...jars(join(stock, "versions"))].join(":"),
    "net.minecraft.server.Main", "nogui"], { cwd: dir, stdin: "ignore", stdout: Bun.file(log), stderr: Bun.file(`${log}.err`) });
  children.push(proc);
  const until = Date.now() + 90_000;
  while (!(existsSync(log) && /RCON running on/.test(readFileSync(log, "utf8")))) {
    if (proc.exitCode !== null || Date.now() > until) throw new Error(`stock did not start: ${log}`);
    await Bun.sleep(50);
  }
  return { port, rcon, stop: async () => { proc.kill("SIGTERM"); await proc.exited; } };
}

async function rconAll(port: number, commands: string[]) {
  const replies: string[] = [];
  let wake = () => {}, buffered = Buffer.alloc(0);
  const socket = await Bun.connect({ hostname: "127.0.0.1", port, socket: { data(_, d) { buffered = Buffer.concat([buffered, d]); wake(); } } });
  const ask = async (type: number, text: string) => {
    const b = Buffer.alloc(text.length + 14);
    b.writeInt32LE(text.length + 10, 0); b.writeInt32LE(1, 4); b.writeInt32LE(type, 8); b.write(text, 12);
    socket.write(b);
    while (buffered.length < 4 || buffered.length < buffered.readInt32LE(0) + 4) await new Promise<void>((r) => { wake = r; });
    const size = buffered.readInt32LE(0) + 4;
    replies.push(buffered.subarray(12, size - 2).toString());
    buffered = buffered.subarray(size);
  };
  await ask(3, PASSWORD);
  for (const c of commands) await ask(2, c);
  socket.end();
  return replies;
}

/** The client, compiled from Mojang's client jar under its official names (minecraft-modding-tools' GamePrep). */
const digest = createHash("sha1").update(readFileSync(join(HERE, "StockClient.java"))).digest("hex").slice(0, 12);
function client(stock: string): string {
  const named = process.env.NAMED_JAR ?? join(CACHE, "game/1.21.1/minecraft-1.21.1-named.jar");
  if (!existsSync(named)) throw new Error(`no ${named}: java <minecraft-modding-tools>/tools/GamePrep.java named 1.21.1 --cache ${join(CACHE, "game")}`);
  const cp = [named, ...jars(join(stock, "libraries")), ...jars(join(stock, "versions"))].join(":");
  const source = join(HERE, "StockClient.java");
  const classes = join(CACHE, `client-${digest}.jar`);
  if (!existsSync(classes)) {
    const made = `${classes}.${process.pid}`;
    run([`${java}c`, "-nowarn", "-d", made, "-cp", cp, source]);
    run([join(java, "../jar"), "cf", `${made}.jar`, "-C", made, "."]);
    renameSync(`${made}.jar`, classes);
    rmSync(made, { recursive: true });
  }
  return `${classes}:${cp}`;
}

/** One world with the ground every round uses already made, a flat one, and copies unlit and unmade. */
async function makeWorlds() {
  const stock = await stockFolder();
  const still = ["gamerule randomTickSpeed 0", "gamerule doMobSpawning false", "gamerule doWeatherCycle false", "gamerule spawnRadius 0", "gamerule mobGriefing false",
    "gamerule doPatrolSpawning false", "gamerule doTraderSpawning false", "gamerule doInsomnia false", "time set 1000", "weather clear 1000000"];
  await Promise.all(["base", "flat"].map(async (kind) => {
    const dir = join(CACHE, `make-${kind}`);
    rmSync(dir, { recursive: true, force: true });
    mkdirSync(dir, { recursive: true });
    if (kind === "flat") writeFileSync(join(dir, "flat"), "");
    const server = await boot(stock, dir, false);
    await rconAll(server.rcon, still);
    if (kind === "base") {
      // Joining players stand beside the stage every session builds on.
      await rconAll(server.rcon, ["setworldspawn -9 100 0"]);
      const areas = [["overworld", -80, -64, 79, 63], ["overworld", 80, -64, 255, 63], ["the_nether", 224, -64, 367, 63], ["the_nether", -64, -64, 63, 63], ["the_end", 928, -64, 1071, 63]] as const;
      await rconAll(server.rcon, areas.map(([d, ...box]) => `execute in minecraft:${d} run forceload add ${box.join(" ")}`));
      const corners = areas.flatMap(([d, x, z, X, Z]) => [[x, z], [X, Z], [x, Z], [X, z], [(x + X) >> 1, (z + Z) >> 1]].map(([a, b]) => `execute in minecraft:${d} if loaded ${a} 100 ${b}`));
      while ((await rconAll(server.rcon, corners)).slice(1).some((r) => !r.includes("passed"))) await Bun.sleep(500);
      await rconAll(server.rcon, ["forceload remove all", "execute in minecraft:the_nether run forceload remove all", "execute in minecraft:the_end run forceload remove all", "kill @e[type=!player]"]);
    }
    await rconAll(server.rcon, ["save-all flush"]);
    await server.stop();
    const world = join(worlds, kind);
    rmSync(world, { recursive: true, force: true });
    mkdirSync(worlds, { recursive: true });
    cpSync(join(dir, "world"), world, { recursive: true });
    for (const junk of ["session.lock", "level.dat_old", "advancements", "stats", "datapacks", "playerdata"]) rmSync(join(world, junk), { recursive: true, force: true });
    rmSync(dir, { recursive: true });
  }));
  rmSync(join(worlds, "new"), { recursive: true, force: true });
  mkdirSync(join(worlds, "new"));
  cpSync(join(worlds, "base/level.dat"), join(worlds, "new/level.dat"));
  run(["tar", "--sort=name", "--mtime=2026-01-01", "--owner=0", "--group=0", "-cf", join(PACK, "worlds.tar"), "-C", worlds, "base", "flat", "new"]);
  run(["xz", "-T0", "-9", "-f", join(PACK, "worlds.tar")]);
}

async function take(round: string, n: number, stock: string, cp: string) {
  const def = ROUNDS[round], dir = join(CACHE, "takes", `${round}-${n}`), kept = join(traces, round);
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  mkdirSync(kept, { recursive: true });
  if (def.world === "flat") writeFileSync(join(dir, "flat"), "");
  placeWorld(worlds, def.world, join(dir, "world"));
  for (const [s, modes] of def.sessions.entries()) {
    const server = await boot(stock, dir);
    const texts = await Promise.all(modes.map(async (mode, lane) => {
      const dump = join(dir, s === 0 && modes.length === 1 ? "play.txt" : `${s}-${mode}.txt`);
      const proc = Bun.spawn([java, "-Xmx1G", "-XX:+UseSerialGC", "-XX:TieredStopAtLevel=1", ...archive(`client-${digest}`), "-cp", cp, "StockClient", String(server.port), String(server.rcon), PASSWORD, mode, dump, PLAYERS[lane]],
        { cwd: dir, stdout: "pipe", stderr: "pipe" });
      children.push(proc);
      const said = await new Response(proc.stdout).text();
      const bad = said.split("\n").map((l) => l.replace(/^\[[\d:]+\] \[[^\]]*\]: \[STDOUT\]: /, "")).filter((l) => /^(FAIL|RESULT)|Exception/.test(l));
      if (await proc.exited) throw new Error(`${round} take ${n} ${mode}: stock itself did not do this\n${bad.join("\n")}`);
      return readFileSync(`${dump}.trace`, "utf8");
    }));
    await server.stop();
    writeFileSync(join(kept, `${n}-${s}.trace.gz`), gzipSync(merge(texts)));
  }
  writeFileSync(join(kept, `${n}-saved.json`), JSON.stringify(def.saves ? saved(join(dir, "world")) : {}));
  rmSync(dir, { recursive: true });
}

/** Two clients' traces as one, on one clock. */
function merge(texts: string[]): string {
  const all = texts.map(lines);
  // `T` tells the time of day at a moment of the client's own clock, which began with its process.
  const began = all.map((l) => { const t = l.find((x) => x.kind === "T")!; return Number(t.rest) - t.at; }), zero = Math.min(...began);
  const other: Record<string, string> = { C: "D", S: "Z", K: "L", M: "O", Q: "X" };
  return all.flatMap((list, lane) => {
    const shift = began[lane] - zero;
    return list.filter((l) => l.kind !== "T" && (lane === 0 || l.kind !== "N")).map((l) => ({ ...l, at: l.at + shift, kind: lane ? (other[l.kind] ?? l.kind) : l.kind }));
  }).sort((a, b) => a.at - b.at).map((l) => `${l.at} ${l.kind} ${l.rest}`).join("\n");
}

/** The level event of a bursting potion, 2002 or, for one that acts at once, 2007. */
const BURST = /^2800000(7d2|7d7)/;

/** When the first blow after line `from` landed: the health told falls, or the shield takes it (entity event 29). */
function blowAfter(all: Line[], from: number, end: number): number {
  const health = (l: Line) => (l.kind === "S" && l.rest.startsWith("5d") ? Buffer.from(l.rest.slice(2, 10), "hex").readFloatBE() : null);
  let last = all.slice(0, from).map(health).findLast((h) => h !== null) ?? 20;
  for (const l of all.slice(from)) {
    if (l.at > end) break;
    const h = health(l);
    if ((h !== null && h < last) || (l.kind === "S" && /^1f.{8}1d$/.test(l.rest))) return l.at;
    last = h ?? last;
  }
  throw new Error(`no blow between line ${from} and ${end} ms`);
}

/** The varints a packet's hex holds, up to one cut short. */
function varints(hex: string): number[] {
  const out: number[] = [];
  let value = 0, shift = 0;
  for (const byte of Buffer.from(hex, "hex")) {
    value |= (byte & 127) << shift;
    shift += 7;
    if (byte < 128) { out.push(value); value = shift = 0; }
  }
  return out;
}

/** Whether the client did this of its own accord: a command, or a packet that is not a keep-alive nor says that chunks came or that it was put somewhere. */
const IDLE = /^(18|08|00)/;
const isAct = (l: Line) => l.kind === "R" || (l.kind === "C" && !IDLE.test(l.rest));

/** What the replayed client needs: its own packets, the commands, the ids stock dealt out, where it waited for a blow
 * (`F` from when one counted, `B <how long before>` where it saw its potion burst and acted on that,
 * `G <food>` where it saw its food bar fall and acted on that, `W <the check that ended the wait> <the longest it would have waited>
 * <how long after the blow that check came>`, `V <entity>` where it saw that entity go and acted on that), and how long it stayed to watch at the end. `X` is the second client leaving. */
function input(all: Line[], takes: Line[][]): string {
  const configured = { S: false, Z: false };
  // Where the client only waited to arrive in a world, or to hear that the night was over: a second and more without an act, and its
  // check as soon as it was so.
  const waits = new Map<Line, string>(), respawns = all.filter((l) => l.kind === "S" && l.rest.startsWith("47"));
  let day = 0n;
  const mornings = all.filter((l) => {
    if (l.kind !== "S" || !l.rest.startsWith("64")) return false;
    const was = day;
    day = Buffer.from(l.rest.slice(18, 34), "hex").readBigInt64BE();
    return day >= 0n && day % 24000n < 1000n && was % 24000n >= 1000n;
  });
  for (const [n, r, what] of [...[...respawns.entries()].map(([n, r]) => [n, r, ""] as const), ...[...mornings.entries()].map(([n, r]) => [n, r, " morning"] as const)]) {
    const before = all.slice(0, all.indexOf(r)), last = before.findLast((l) => l.kind === "C" || l.kind === "R")!;
    // Neither a keep-alive nor saying that chunks came is an act, nor the two packets that say it was put somewhere.
    const act = before.findLast((l, i) => l.kind === "R" || (l.kind === "C" && !IDLE.test(l.rest) && !before.slice(0, i).findLast((x) => x.kind === "C")?.rest.startsWith("00")))!, check = all.slice(before.length).find((l) => l.kind === "K");
    if (r.at - act.at > 1000 && check && check.at - r.at < TICKS) waits.set(last, `${last.at} N ${r.at} ${n + 1}${what}`);
  }
  // Where it only waited for something to be gone, and acted as soon as it was so: in every take, or what went was a passer-by.
  const always = (check: string) => takes.every((take) => {
    const at = take.find((l) => l.kind === "K" && l.rest === check)?.at;
    return at !== undefined && take.some((l) => l.kind === "S" && l.rest.startsWith("42") && l.at <= at && at - l.at < TICKS);
  });
  const present = new Set<number>(), goes = new Map<Line, string>();
  for (const [i, l] of all.entries()) {
    if (l.kind !== "S") continue;
    if (l.rest.startsWith("01")) present.add(varints(l.rest.slice(2, 12))[0]);
    if (l.rest.startsWith("47")) present.clear();
    if (!l.rest.startsWith("42")) continue;
    const gone = varints(l.rest.slice(2)).slice(1).filter((id) => present.delete(id));
    const act = all.slice(0, i).findLast(isAct), next = all.slice(i).findIndex(isAct) + i, check = all.slice(i).find((x) => x.kind === "K");
    if (gone.length === 1 && act && next > i && l.at - act.at > 1000 && check && check.at <= all[next].at && all[next].at - l.at < TICKS && always(check.rest)) goes.set(all[next], `${all[next].at} V ${gone[0]}`);
  }
  const played = all.flatMap((l, i) => {
    const wait = waits.get(l), go = goes.get(l);
    return [...(go ? [go] : []), ...line(l, i), ...(wait ? [wait] : [])];
  });
  return [...played, `${all.at(-1)!.at + GRACE} E end`].join("\n");
  function line(l: Line, i: number): string[] {
    if (l.kind === "B") {
      const burst = all.slice(0, i).findLast((x) => x.kind === "S" && BURST.test(x.rest));
      if (!burst) throw new Error(`no potion burst before ${l.at} ms`);
      return [`${l.at} B ${l.at - burst.at}`];
    }
    if (l.kind === "W") {
      const end = all.slice(i).find((x) => x.kind === "K")!.at;
      return [`${l.at} W ${end} ${l.rest} ${end - blowAfter(all, all.slice(0, i).findLastIndex((x) => x.kind === "F"), end)}`];
    }
    if ("CDRFGX".includes(l.kind)) return [`${l.at} ${l.kind} ${l.rest}`];
    if (l.kind !== "S" && l.kind !== "Z") return [];
    if (l.rest === "03") configured[l.kind] = true;
    if (!configured[l.kind]) return [];
    const id = l.rest.slice(0, 2);
    // An entity's id and kind, not where or what; a window's id, not what is in it.
    if (id === "01") return [`${l.at} ${l.kind} ${l.rest.slice(0, 50)}`];
    if (id === "33") return [`${l.at} ${l.kind} ${l.rest.slice(0, 6)}`];
    return [];
  }
}

function derive(round: string) {
  const def = ROUNDS[round], kept = join(traces, round);
  const takes = readdirSync(kept).filter((n) => n.endsWith("-saved.json")).map((n) => n.split("-")[0]).sort();
  let names: Names = existsSync(join(PACK, "names.json.gz")) ? load("names") : {};
  const roaming: [string, number, number][][][] = [];
  const sessions = def.sessions.map((modes, s) => {
    const light: Light[] = [];
    roaming.push([]);
    const all = takes.map((t) => lines(gunzipSync(readFileSync(join(kept, `${t}-${s}.trace.gz`))).toString()));
    if (!Object.keys(names).length) {
      names = Object.fromEntries(all[0].filter((l) => l.kind === "N").map((l) => { const [k, id, name] = l.rest.split(" "); return [`${k} ${id}`, name]; }));
      save("names", names);
    }
    const asked = [...new Set(all[0].flatMap((l) => (l.kind === "R" ? (l.rest.match(/^summon (?:minecraft:)?(\w+)/)?.[1] ?? []) : [])))];
    const whole = { join: [] as [string, string][], chunks: [] as [string, string][] };
    const steps = modes.map((_, lane) => {
      const cut = marks(all, lane);
      const facts = all.map((l) => {
        const seen = observe(frames(l, lane), { names, asked: new Set(asked), chunks: def.chunks, join: def.join, guesses: true, clocks: l.flatMap((x) => (x.kind === "R" && /^time (set|add) /.test(x.rest) ? [x.at] : [])) });
        const replies: typeof seen = [];
        let said = "";
        if (!lane && def.commands) for (const x of l) {
          if (x.kind === "R") said = x.rest;
          else if (x.kind === "A") replies.push({ at: x.at, facet: "commands", key: `answer to /${said}: ${x.rest}`, value: "", event: true });
        }
        return [...seen, ...replies];
      });
      if (lane === 0) for (const facet of ["join", "chunks"] as const) {
        const last = facts.map((f, t) => new Map([...f.filter((x) => x.facet === facet).map((x): [string, string] => [x.key, x.value]), ...(def.socket && facet === "join" ? wireFacts(all[t]) : [])]));
        whole[facet] = [...last[0]].filter(([k, v]) => last.every((m) => m.get(k) === v)).sort();
      }
      const far = facts.map((f) => new Map(f.filter((x) => x.facet === "roaming").map((x) => [x.key, Number(x.value)])));
      roaming[s].push([...new Set(far.flatMap((m) => [...m.keys()]))].sort().map((k) => { const n = far.map((m) => m.get(k) ?? 0); return [k, Math.min(...n), Math.max(...n)]; }));
      light.push(agreeLight(facts.map(lightsOf)));
      return reliable(facts.map((f) => f.filter((x) => !WHOLE.has(x.facet))), cut, (t, other) => onClockOf({ all: all[t], marks: cut[t] }, { all: all[other], marks: cut[other] }, lane));
    });
    return { input: input(all[0], all), asked, steps, roaming: roaming[s], light, ...whole };
  });
  const disks = takes.map((t) => JSON.parse(readFileSync(join(kept, `${t}-saved.json`), "utf8")) as Record<string, string>);
  // Kept takes may have been read before the order of attributes was known to mean nothing.
  for (const d of disks) if (d["saved-player attributes"]) d["saved-player attributes"] = unordered(d["saved-player attributes"]);
  const onDisk = Object.entries(disks[0]).filter(([k, v]) => disks.every((d) => d[k] === v)).sort() as [string, string][];
  const raw = readdirSync(kept).sort().map((n): [string, string] => [n, createHash("sha256").update(readFileSync(join(kept, n))).digest("hex")]);
  save(`round-${round}`, { takes: takes.length, raw, sessions, saved: onDisk } satisfies Recorded);
  const count = sessions.flatMap((s) => s.steps.flat()).reduce((n, s) => n + s.must.length, 0);
  console.log(`${round}: ${takes.length} takes, ${sessions.flatMap((s) => s.steps.flat()).length} steps, ${count} facts`);
}

/** Lists every locked file's hash under the next serial and has the recorder's key, which only root on the recording box
 * can read, sign the list. Door takes a change to a locked file with nothing less. */
function sign() {
  const root = join(HERE, "../.."), tp = JSON.parse(readFileSync(join(root, "door.json"), "utf8")).truthPack;
  const sha = (b: Buffer | string) => createHash("sha256").update(b).digest("hex");
  const trunk = spawnSync("git", ["show", `origin/hyper-v1:${tp.manifest}`], { cwd: root, encoding: "utf8" }).stdout;
  const serial = Number(/^(\d+)  serial$/m.exec(trunk)?.[1] ?? 0) + 1;
  const files = run(["git", "ls-files", "-co", "--exclude-standard", "--", ...tp.locked.map((g: string) => `:(glob)${g}`)], root).split("\n")
    .filter((f) => f && existsSync(join(root, f)) && !f.startsWith(tp.manifest)).sort();
  const manifest = [`${serial}  serial`, `${sha(JSON.stringify(tp))}  door.json truthPack`, ...files.map((f) => `${sha(readFileSync(join(root, f)))}  ${f}`), ""].join("\n");
  const r = spawnSync("ssh", [process.env.TRUTH_RECORDER ?? "vps-old", "sudo /usr/local/sbin/truth-sign"], { input: manifest, encoding: "utf8" });
  if (r.status !== 0) throw new Error(`the recorder's key did not sign: ${r.stderr}`);
  writeFileSync(join(root, tp.manifest), manifest);
  writeFileSync(join(root, `${tp.manifest}.sig`), r.stdout);
  console.log(`signed ${files.length} files as serial ${serial}`);
}

const [what, count] = process.argv.slice(2);
mkdirSync(PACK, { recursive: true });
if (what === "world") await makeWorlds();
else if (what === "sign") sign();
else if (what === "derive") for (const round of count ? [count] : Object.keys(ROUNDS).filter((r) => existsSync(join(traces, r)))) derive(round);
else if (what && ROUNDS[what]) {
  const stock = await stockFolder(), cp = client(stock);
  // Takes once made are kept for good and more are added to them. If the script itself changed, `derive` says the takes
  // made different checks: put the old ones away by hand.
  const dir = join(traces, what), n = Number(count ?? 5);
  const done = (i: number) => existsSync(join(dir, `${i}-saved.json`));
  const all = Array.from({ length: n }, (_, i) => i);
  mkdirSync(dir, { recursive: true });
  // Now and then a cow walks out of an arrow's way: that take is played again, twice at most.
  const played = async (i: number, more = 2): Promise<void> => take(what, i, stock, cp).catch((e) => { if (!more) throw e; console.log(`again: ${(e as Error).message}`); return played(i, more - 1); });
  await Promise.all(all.filter((i) => !done(i)).map((i) => played(i)));
  derive(what);
} else throw new Error(`usage: bun truth-pack/server/record.ts world | derive | sign | <round>; rounds: ${Object.keys(ROUNDS).join(" ")}`);
