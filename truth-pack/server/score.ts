// Plays every recording in the pack into the Blood server and prints how many recorded features match.
//   bun truth-pack/server/score.ts                    N of M recorded features match
//   bun truth-pack/server/score.ts --family <name,…>  a builder's quick check: only these rounds, or a whole family (versions,
//                                                     clients, plugins, vanilla), saying what differs; <name> alone does the same
//   bun truth-pack/server/score.ts --against <commit> refuses (exit 1) if a feature that commit matched no longer does
//   bun truth-pack/server/score.ts --door-two         door two instead: the rounds with mods, and how much of the time ran in Blood
//   ... --json                                        one line: {product, matched, total, features: [{id, pass}]},
//                                                     or, when there is no score, {product, finished: false, error} and exit 1
// No game, no client and no Java runs. For the score and for door, every server, trunk's too, is built from its sources and
// played in this run, in a folder of this run's own: a server or a list of matches lying in a cache is nobody's word. The
// quick check is only for its builder: it builds in the builder's own checkout, waits for nobody else's build, and plays the
// same server again without building it.
import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, renameSync, rmSync, statfsSync, statSync, writeFileSync, writeSync } from "node:fs";
import { arch, availableParallelism, homedir, platform, setPriority, tmpdir } from "node:os";
import { delimiter, dirname, join, resolve } from "node:path";
import { isMainThread, parentPort, Worker } from "node:worker_threads";
import { distinct, lights, lightsOf, score, strolls, Timeline, whole, type Result } from "./compare.ts";
import type { Engines } from "./engines.ts";
import { EXE, link, untar } from "./files.ts";
import { WHOLE, observe, saved, type Fact, type Names } from "./facts.ts";
import { CACHE, HERE, PACK, frames, lines, load, placeWorld, recorded, recordedWide, stockFolder, type Recorded, type WideRecorded } from "./pack.ts";
import { PROPERTIES, ROUNDS } from "./rounds.ts";
import { folder, javaFor, stacks } from "./folders.ts";
import { observeAny } from "./seen.ts";
import { settings, WIDE } from "./wide.ts";
import { version } from "./wire.ts";
import { overSocket, wireFacts } from "./socket.ts";

const ROOT = resolve(HERE, "../.."), DRIVER = "blood-server/mc-proto/replay.blood";
// Each round writes its own world; in memory where there is any, for the disk is shared.
const SCRATCH = existsSync("/dev/shm") && statfsSync("/dev/shm").bavail * statfsSync("/dev/shm").bsize > 1 << 30 ? "/dev/shm" : tmpdir(); // a box's may hold 64 MB, which a few worlds fill
const sha = (...parts: (string | Buffer)[]) => parts.reduce((h, p) => h.update(p), createHash("sha1")).digest("hex").slice(0, 16);

/** A builder's shell ends a command after five minutes without a word; this says first what it was doing. GitHub's runners do not, and there a
 * slow one is given the time to finish: a score is whole or it is none. */
const LIMIT = process.env.GITHUB_ACTIONS ? 900_000 : 285_000;
const seconds = (ms: number) => `${(ms / 1000).toFixed(1)} s`;
const doing = new Map<string, number>(), since = (t: number) => `${((performance.now() - t) / 1000).toFixed(1)} s`;
/** A part of the work by its name: how long it took, or that it was this that failed. */
async function phase<T>(name: string, work: () => Promise<T>): Promise<T> {
  const from = performance.now();
  doing.set(name, from);
  try {
    const got = await work();
    console.error(`${name}: ${since(from)}`);
    return got;
  } catch (e) {
    throw new Error(`FAILED while ${name}, after ${since(from)}: ${(e as Error)?.message ?? e}`);
  } finally { doing.delete(name); }
}
/** A scorer that was killed leaves its rounds' folders, in memory; none lives for an hour. */
function sweep() {
  for (const base of new Set([SCRATCH, tmpdir()])) for (const f of readdirSync(base)) {
    if (!f.startsWith("truth-")) continue;
    try { if (Date.now() - statSync(join(base, f)).mtimeMs > 3_600_000) rmSync(join(base, f), { recursive: true, force: true }); } catch { /* another user's, or gone already */ }
  }
}

/** How long a server may take to begin its recording, plugins and mods loaded, and how long to play it. */
type Limits = { start: number; play: number };
type Ran = { code: number | null; text: string; startMs?: number; playMs?: number };
/** With `limits`, `patience` is not asked: the clock starts again as the replay begins, and the times come back. */
function run(cmd: string[], cwd: string, env: Record<string, string> = {}, patience = 110_000, limits?: Limits): Promise<Ran> {
  const signal = cmd[1]?.endsWith("engines.ts") ? "SIGTERM" : "SIGKILL"; // the sampler takes its server with it
  return new Promise((done) => {
    const p = spawn(cmd[0], cmd.slice(1), { cwd, env: { ...process.env, ...env }, ...(!limits && { timeout: patience }), killSignal: signal });
    const from = performance.now(), cut = (ms: number) => setTimeout(() => p.kill(signal), ms);
    let begun: number | undefined, clock = limits && cut(limits.start);
    // A recording is played on its own clock, so it can stand back for the one played in real time.
    try { if (p.pid) setPriority(p.pid, 10); } catch { /* it has ended already */ }
    let text = "";
    p.stdout.on("data", (d) => (text += d));
    p.stderr.on("data", (d) => {
      text += d;
      if (!limits || begun !== undefined || !text.includes(BEGINS)) return;
      begun = performance.now();
      clearTimeout(clock);
      clock = cut(limits.play);
    });
    p.on("error", (e) => done({ code: 127, text: String(e) }));
    p.on("close", (code) => {
      clearTimeout(clock);
      const now = performance.now();
      done({ code: p.killed ? null : code, text, ...(limits && { startMs: Math.round((begun ?? now) - from), ...(begun !== undefined && { playMs: Math.round(now - begun) }) }) });
    });
  });
}

/** A folder under `base` nobody else is using. A build folder's compiler store only ever builds the sources lying beside it. */
async function claim(base: string, slots = [0]): Promise<{ dir: string; free: () => void }> {
  for (;;) {
    for (const n of slots) {
      const dir = join(base, String(n)), lock = join(dir, "lock");
      mkdirSync(dir, { recursive: true });
      try {
        writeFileSync(lock, String(process.pid), { flag: "wx" });
        return { dir, free: () => rmSync(lock, { force: true }) };
      } catch {
        // Whoever died holding it is not coming back.
        try { process.kill(Number(readFileSync(lock, "utf8")) || process.pid, 0); } catch (e) { if ((e as NodeJS.ErrnoException).code === "ESRCH") rmSync(lock, { force: true }); }
      }
    }
    await new Promise((r) => setTimeout(r, 200));
  }
}

/** What a server is built from, the compiler to build it, and the hash of both. */
function sourcesOf(root: string) {
  const list = (cwd: string) => spawnSync("git", ["ls-files", "-co", "--exclude-standard", "-z", "--", "blood-*", "workspace.blood", "package.lock"], { cwd, encoding: "utf8", maxBuffer: 1 << 28 })
    .stdout.split("\0").filter((f) => /\.(blood|c|h|lock)$/.test(f) && existsSync(join(cwd, f))).sort();
  const sources = new Map(list(root).map((f) => [f, readFileSync(join(root, f))]));
  const exe = `blood${EXE}`, home = join(homedir(), ".blood");
  const blood = [join(home, "bin", exe), Bun.which("blood")].find((f) => f && existsSync(f));
  if (!blood) throw new Error("no blood compiler in ~/.blood/bin or on PATH");
  // `bin/blood` may be a launcher; the compiler behind it is what a build depends on.
  const real = realpathSync([join(home, "default", exe), blood].find((f) => existsSync(f))!), compiler = statSync(real);
  const key = sha(`${real} ${compiler.size} ${compiler.mtimeMs}`, ...[...sources].flatMap(([f, text]) => [f, "\0", text]));
  // What decides how mods are compiled: the weaver and the compiler, not the rest of the server.
  const mods = sha(...[...sources].filter(([f]) => /^(blood-jvm|blood-mixin|package\.lock)/.test(f)).flatMap(([f, text]) => [f, "\0", text]));
  return { list, sources, blood, key, mods };
}
async function compile(blood: string, root: string, store: string[], binary: string) {
  // The packages the lock names lie beside the sources, so a folder, account or machine that is new has none; with them there it is an instant's look.
  const packages = await run([blood, "pkg", "fetch"], root);
  if (packages.code !== 0) throw new Error(`the server's Blood packages do not arrive (${packages.code ?? "out of time"}):\n${packages.text.slice(-3000)}`);
  const r = await run([blood, ...store, "build", "mchyper_blood.main", "--dev", "--opt", "1", "-o", binary], join(root, "blood-server/app"),
    { PATH: `${dirname(blood)}${delimiter}${process.env.PATH}` }, 280_000); // two servers from nothing on a busy machine
  // A store that belongs to another checkout builds that checkout's sources, with only a warning.
  if (r.code !== 0 || !existsSync(binary) || r.text.includes("belongs to workspace")) throw new Error(`the server does not build (${r.code ?? "out of time"}):\n${r.text.slice(-3000)}`);
}

/** Trunk is built in a folder of its own: only what trunk itself changed since is compiled, and whoever else needs the same trunk waits for that one build. */
const CANDIDATES = [0, 1], TRUNK = [2];
/** The server built from the sources in `root` into `to`, and the hash of what it was built from. */
async function build(root: string, to: string, slots: number[]): Promise<{ binary: string; key: string }> {
  const { list, sources, blood, key, mods } = sourcesOf(root), binary = join(to, `${key}${EXE}`);
  writeFileSync(`${binary}.compiler`, mods);
  const { dir, free } = await claim(join(CACHE, "build"), slots);
  try {
    const src = join(dir, "src");
    mkdirSync(src, { recursive: true });
    if (!existsSync(join(src, ".git"))) spawnSync("git", ["init", "-q", src]);
    for (const f of list(src)) if (!sources.has(f)) rmSync(join(src, f));
    for (const [f, text] of sources) {
      const at = join(src, f);
      if (existsSync(at) && readFileSync(at).equals(text)) continue;
      mkdirSync(dirname(at), { recursive: true });
      writeFileSync(at, text);
    }
    await compile(blood, src, ["--db", join(dir, "db")], binary);
  } finally {
    free();
  }
  return { binary, key };
}

/** The same server for its builder's quick check: built in this checkout with its own compiler store, and kept while its sources stay as they are. */
async function buildHere(): Promise<{ binary: string; key: string }> {
  const { dir, free } = await claim(join(CACHE, "quick", sha(ROOT)));
  try {
    const { blood, key, mods } = sourcesOf(ROOT), binary = join(dir, `${key}${EXE}`);
    if (existsSync(binary)) return { binary, key };
    const part = join(dir, `${key}.part${EXE}`);
    await compile(blood, ROOT, [], part);
    if (sourcesOf(ROOT).key !== key) throw new Error("the sources changed while the server was being built: run it again");
    writeFileSync(`${binary}.compiler`, mods);
    renameSync(part, binary);
    // A run of the server before may still be playing.
    for (const f of readdirSync(dir)) if (f !== "lock" && !f.startsWith(key) && Date.now() - statSync(join(dir, f)).mtimeMs > 600_000) rmSync(join(dir, f));
    return { binary, key };
  } finally {
    free();
  }
}

/** The pack's worlds, unpacked into `to`. */
function worlds(to: string): string {
  const dir = join(to, "worlds");
  mkdirSync(dir);
  untar(readFileSync(join(PACK, "worlds.tar.xz")), dir);
  return dir;
}

/** What the server wrote, `S <milliseconds> <hex>`, as trace lines. */
const answered = (text: string) => lines(text.split("\n").filter(Boolean).map((l) => {
  const a = l.indexOf(" "), b = l.indexOf(" ", a + 1);
  return `${b < 0 ? l.slice(a + 1) : l.slice(a + 1, b)} ${l.slice(0, a)} ${b < 0 ? "" : l.slice(b + 1)}`;
}).join("\n"));

/** A replayed server always begins on the same dice, so playing it again would show the same throw: each further try begins on others. */
const dice = (luck: number) => (luck ? `0 L ${luck}\n` : "");

async function play(round: string, binary: string, stock: string, from: string, names: Names, shown: number, luck: number): Promise<Result[]> {
  const def = ROUNDS[round], pack = load<Recorded>(`round-${round}`);
  const dir = mkdtempSync(join(SCRATCH, `truth-${round}-`));
  try {
    placeWorld(from, def.world, join(dir, "world"));
    for (const name of ["libraries", "versions"]) link(join(stock, name), join(dir, name));
    writeFileSync(join(dir, "eula.txt"), "eula=true\n");
    const set = { ...PROPERTIES, ...(def.world === "flat" && { "level-type": "minecraft\\:flat" }), ...(def.socket && { "enable-rcon": "true", "rcon.password": "recorder" }) };
    writeFileSync(join(dir, "server.properties"), Object.entries(set).map(([k, v]) => `${k}=${v}\n`).join(""));
    const out: Result[] = [];
    let died = "";
    for (const [s, session] of pack.sessions.entries()) {
      const label = s ? `${round}-reopened` : round;
      const trace = join(dir, `${s}.trace`), answers = join(dir, `${s}.answers`);
      writeFileSync(trace, `${dice(luck)}${session.input}\n`);
      const inputs = lines(session.input);
      const live = def.socket ? await overSocket([binary, "--pack", dir, "--host", "127.0.0.1", "--port", "0", "--rcon-port", "0"], dir, "recorder", inputs) : null;
      if (live) died = live.died;
      const r = died || live ? null : await run([binary, "--pack", dir, "--host", "127.0.0.1", "--port", "0", "--replay", trace, "--replay-out", answers, "--replay-save"], dir);
      if (r && (r.code !== 0 || !existsSync(answers))) died = `the server stopped (${r.code}): ${r.text.trim().split("\n").at(-1)}`;
      const ours = live ? live.lines : died ? [] : answered(readFileSync(answers, "utf8"));
      const all = live ? ours : [...inputs.filter((l) => l.kind === "C" || l.kind === "D"), ...ours].sort((a, b) => a.at - b.at);
      // The commands' answers come back in the order they were given.
      const replies = ours.filter((l) => l.kind === "R"), asked = inputs.filter((l) => l.kind === "R");
      session.steps.forEach((steps, lane) => {
        const facts: Fact[] = observe(frames(all, lane), { names, asked: new Set(session.asked), chunks: def.chunks, join: def.join, clocks: inputs.flatMap((l) => (l.kind === "R" && /^time (set|add) /.test(l.rest) ? [l.at] : [])), jumps: ours.flatMap((l) => (l.kind === "J" ? [[l.at, Number(l.rest)] as [number, number]] : [])) });
        if (lane === 0 && def.commands) asked.forEach((c, i) => replies[i] && facts.push({ at: c.at, facet: "commands", key: `answer to /${c.rest}: ${replies[i].rest.trim().replaceAll("\n", " / ")}`, value: "", event: true }));
        const plain = new Timeline(facts.filter((f) => !WHOLE.has(f.facet))), name = lane ? `${label}-other` : label;
        const got = [...score(name, steps, plain, shown), ...strolls(name, session.roaming[lane], new Map(facts.filter((f) => f.facet === "roaming").map((f) => [f.key, Number(f.value)])), shown), ...lights(name, session.light[lane], lightsOf(facts), shown)];
        if (died) for (const g of got) if (g.matched) { g.matched = false; g.wrong = [died]; }
        out.push(...got);
        if (lane) return;
        const last = new Map(facts.filter((f) => f.facet === "join" || f.facet === "chunks").map((f) => [f.key, f.value]));
        if (live) for (const [k, v] of wireFacts(ours)) last.set(k, v);
        out.push(...whole(label, [...session.join, ...session.chunks], (k) => last.get(k), shown));
      });
      if (died) for (const g of out) if (!g.matched && !g.wrong.includes(died)) g.wrong.unshift(died);
    }
    if (pack.saved.length) {
      const disk = died ? {} : saved(join(dir, "world"));
      out.push(...whole(round, pack.saved, (k) => disk[k], shown));
    }
    return out;
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

const LATE = "out of time ";
/** What the server says as its first recorded packet goes in (replay.blood). */
const BEGINS = "mchyper-blood: the replay begins";
/** A server that has not begun to play by then never will in a day's work: it is to start in seconds. */
const START = 20_000;
/** Mods and plugins on their first start are compiled, translated and kept for the next: that start is given longer, and how long it took is reported.
 * Plugins count in the score that is held to `LIMIT`, so theirs has to leave room for the rest. */
const FIRST_START: Record<string, number> = { mods: 240_000, plugins: 180_000 };
/** How long a session may take to play, however much of what differs is asked for. */
const PLAY = 110_000;
const limitsOf = (group: string): Limits => ({ start: FIRST_START[group] ?? START, play: group === "mods" ? FIRST_START.mods : PLAY });
/** How long one session's server took to begin, and to play. */
type Times = { startMs: number; playMs?: number };
/** A round of wide.ts: another release, loader, mods, plugins or client. */
async function playWide(round: string, binary: string, shown: number, engines: Record<string, Engines>, times: Record<string, Times>, luck: number): Promise<Result[]> {
  const w = WIDE[round], v = version(w.client), pack = load<WideRecorded>(`wide-${round}`), mods = w.family === "mods";
  // What a host's first start leaves, the compiled mods and the game as Fabric renames it, is kept for the next run of the same
  // weaver and compiler. The server knows them again by where its folder lies.
  const compiler = mods ? readFileSync(`${binary}.compiler`, "utf8") : "", home = mods ? await claim(join(CACHE, "installed", `${round}-${compiler}`)) : null;
  const dir = home ? join(home.dir, "server") : mkdtempSync(join(SCRATCH, `truth-${round}-`));
  const image = home ? join(home.dir, "compiled") : "", renamed = home ? join(home.dir, "renamed") : "", here = join(dir, ".fabric");
  // The compiled mods are written after the renaming is done, so a start that was cut short leaves it whole too.
  const clear = () => {
    if (home && existsSync(here) && !existsSync(renamed) && !new Bun.Glob("images/*/*/*/native.idx").scanSync(image).next().done) renameSync(here, renamed);
    rmSync(dir, { recursive: true, force: true });
  };
  if (home) mkdirSync(image, { recursive: true });
  clear();
  try {
    folder(stacks()[w.stack], dir, settings(v.protocol, w.family), "StockBot", `world-${w.stack}`);
    let died = "";
    const out: Result[] = [];
    // Mods and plugins run on the Java they were recorded on, whatever the machine's own JAVA_HOME says.
    const env: Record<string, string> = { ...((mods || w.family === "plugins") && { JAVA_HOME: dirname(dirname(javaFor(stacks()[w.stack].mc))) }), ...(mods && { BLOOD_JVM_IMAGE_KEY: compiler }) };
    if (existsSync(renamed)) cpSync(renamed, here, { recursive: true });
    for (const [s, session] of pack.sessions.entries()) {
      const trace = join(dir, `${s}.trace`), answers = join(dir, `${s}.answers`);
      writeFileSync(trace, `${dice(luck)}${session.input}\n`);
      const command = [binary, "--pack", dir, "--host", "127.0.0.1", "--port", "0", "--replay", trace, "--replay-out", answers, "--replay-save"], spent = join(dir, `${s}.engines`);
      const limits = limitsOf(w.family), label = s ? `${round}-reopened` : round;
      const r = died ? null : await run(mods ? [process.execPath, join(HERE, "engines.ts"), spent, ...command, "--write-world", "--aot-cache", image] : command, dir, env, 0, limits);
      if (r) times[label] = { startMs: r.startMs!, ...(r.playMs !== undefined && { playMs: r.playMs }) };
      if (existsSync(spent)) engines[label] = JSON.parse(readFileSync(spent, "utf8"));
      if (r && (r.code !== 0 || !existsSync(answers))) died = r.code === null ? `${LATE}${r.playMs === undefined ? `while starting: the replay had not begun after ${seconds(r.startMs!)}` : `while playing: it began after ${seconds(r.startMs!)} and was not through ${seconds(r.playMs)} later`}` : `the server stopped (${r.code}): ${r.text.trim().split("\n").at(-1)}`;
      const ours = died ? [] : answered(readFileSync(answers, "utf8"));
      const all = [...lines(session.input).filter((l) => l.kind === "C"), ...ours].sort((a, b) => a.at - b.at);
      const got = score(label, session.steps, new Timeline(died ? [] : observeAny(frames(all, 0), v, { plain: w.family === "clients", learned: pack.learned })), shown);
      if (died) for (const g of got) { g.matched = false; g.wrong = [died]; }
      out.push(...got);
    }
    return out;
  } finally {
    clear();
    home?.free();
  }
}

/** One round on one throw of the dice; `wanted` says, when its turn comes, whether anybody still asks. */
type Play = { round: string; luck: number; shown: number; wanted?: () => boolean };
/** Plays rounds into one server. */
async function playAll(binary: string, stock: string, from: string, rounds: string[], shown: number, engines: Record<string, Engines> = {}, luck = 0, times: Record<string, Times> = {}): Promise<Result[]> {
  const out = new Map<string, Result[]>();
  await playEach(binary, stock, from, rounds.map((round) => ({ round, luck, shown })), ({ round }, got) => { out.set(round, got); }, engines, times);
  return rounds.flatMap((r) => out.get(r)!);
}
/** All of a machine's cores at it but for two while a round is played in real time. What `done` answers is played too, ahead of what waits. */
async function playEach(binary: string, stock: string, from: string, plays: Play[], done: (play: Play, got: Result[]) => Play[] | void, engines: Record<string, Engines> = {}, times: Record<string, Times> = {}) {
  // Each core plays and compares a round at a time, the longest first; one played in real time is as long as any.
  const size = (r: string) => (ROUNDS[r]?.socket ? Infinity : statSync(join(PACK, `${ROUNDS[r] ? "round" : "wide"}-${r}.json.gz`)).size);
  const queue = [...plays].sort((a, b) => a.luck - b.luck || size(b.round) - size(a.round));
  const isLive = (p: Play) => !!ROUNDS[p.round]?.socket, live = new Set(plays.filter(isLive)), workers = Math.min(availableParallelism(), 12), idle = new Set<() => void>();
  let playing = 0, quiet = () => {};
  const played = new Promise<void>((over) => { quiet = over; });
  if (!live.size) quiet();
  // A core with nothing to do waits for as long as another is playing: what that one misses may be played again.
  const wake = () => { for (const go of [...idle]) { idle.delete(go); go(); } };
  await Promise.all(Array.from({ length: workers }, (_, i) => new Promise<void>((end, fail) => {
    const worker = new Worker(new URL(import.meta.url));
    let at: Play | undefined;
    const over = (p: Play) => { if (live.delete(p) && !live.size) quiet(); };
    const next = () => {
      while ((at = queue.shift()) && at.wanted?.() === false) over(at);
      if (at) { playing++; worker.postMessage([at.round, binary, stock, from, at.shown, at.luck]); } else if (playing) idle.add(next); else { worker.terminate().then(() => end()); wake(); }
    };
    worker.on("error", fail);
    worker.on("message", ([got, spent, took]: [Result[], Record<string, Engines>, Record<string, Times>]) => {
      const more = done(at!, got) ?? [];
      for (const p of more) if (isLive(p)) live.add(p);
      queue.unshift(...more);
      Object.assign(engines, spent);
      Object.assign(times, took);
      playing--;
      over(at!);
      wake();
      next();
    });
    if (i > 1 && i >= workers - 2) played.then(next); else next();
  })));
}

/** How many throws a missed feature gets, the first counted, and on how many of them it has to match. */
const THROWS = 6, ENOUGH = 3;
/** What misses on the first throw of the dice, and how it does on the others. */
class OtherDice {
  hits = new Map<string, number>();
  thrown = new Map<string, number>();
  /** The throws a round's misses ask for. What has reached it, or cannot any more, needs no other throw. */
  ask(round: string, got: Result[]): Play[] {
    const missed = got.filter((r) => !r.matched).map((r) => r.feature);
    for (const f of missed) this.hits.set(f, 0);
    const open = () => missed.some((f) => this.hits.get(f)! < ENOUGH && this.hits.get(f)! + THROWS - 1 - (this.thrown.get(round) ?? 0) >= ENOUGH);
    return missed.length ? Array.from({ length: THROWS - 1 }, (_, n): Play => ({ round, luck: n + 1, shown: 0, wanted: open })) : [];
  }
  count(round: string, got: Result[]) {
    this.thrown.set(round, (this.thrown.get(round) ?? 0) + 1);
    for (const r of got) if (r.matched && this.hits.has(r.feature)) this.hits.set(r.feature, this.hits.get(r.feature)! + 1);
  }
  /** All of a feature's throws count or the score is none: were they cut short by the clock, a slow machine would find less right than a fast one. */
  settle(first: Result[]): Result[] {
    const by = [...this.hits].filter(([, n]) => n >= ENOUGH).map(([f]) => f);
    if (by.length) console.error(`matched on other throws, not on the first: ${by.join(" ")}`);
    return first.map((r) => ((this.hits.get(r.feature) ?? 0) >= ENOUGH ? { ...r, matched: true, wrong: [] } : r));
  }
}

/** Another commit's files in `to`, or null if it is from before the driver could play recordings. */
function checkout(commit: string, to: string): string | null {
  const rev = spawnSync("git", ["rev-parse", `${commit}^{commit}`], { cwd: ROOT, encoding: "utf8" });
  if (rev.status !== 0) throw new Error(`no commit ${commit}`);
  const dir = join(to, "theirs");
  mkdirSync(dir);
  // Written out through an index of its own, so this checkout's is not touched.
  const git = (...args: string[]) => spawnSync("git", args, { cwd: ROOT, env: { ...process.env, GIT_INDEX_FILE: join(to, "theirs.index") } }).status === 0;
  if (!git("read-tree", rev.stdout.trim()) || !git("checkout-index", "-a", `--prefix=${dir.replaceAll("\\", "/")}/`) || spawnSync("git", ["init", "-q", dir]).status !== 0) throw new Error(`cannot read ${commit}`);
  if (!existsSync(join(dir, "truth-pack/server/score.ts"))) return null;
  // Both servers are measured with one instrument: the recordings and their driver, which is locked too, are this commit's.
  cpSync(join(ROOT, DRIVER), join(dir, DRIVER));
  return dir;
}

/** `<round>.<feature>`: a round's reopened and second-player halves belong to the round. */
const family = (feature: string) => feature.split(/[./]/)[0].replace(/(-reopened|-other)+$/, "");
/** What part of the goal a round is about. */
const groupOf = (round: string) => WIDE[round]?.family ?? "vanilla 1.21.1";
const productOf = (args: string[]) => (args.includes("--door-two") ? "Hyper MC door two" : "Hyper MC server");
const idOf = (feature: string) => `${family(feature)}.${feature.slice(family(feature).length).replace(/^[-/]/, "")}`;

async function main() {
  const args = process.argv.slice(2);
  const at = args.indexOf("--against");
  const against = at >= 0 ? args.splice(at, 2)[1] : null;
  const json = args.includes("--json"), doorTwo = args.includes("--door-two"), named = args.filter((a) => !a.startsWith("--")).flatMap((a) => a.split(",")), one = named.length === 1 ? named[0] : undefined, product = productOf(args);
  // With --json, stdout is the one line and nothing else.
  const say = json ? console.error : console.log;
  mkdirSync(CACHE, { recursive: true });
  sweep();
  // Door two is its own product with its own number: a round with mods counts there and nowhere else.
  const rounds = [...recorded(), ...recordedWide()].filter((r) => (WIDE[r]?.family === "mods") === doorTwo && (!named.length || named.some((n) => r === family(n) || (n === "vanilla" ? !WIDE[r] : WIDE[r]?.family === n)))), engines: Record<string, Engines> = {}, times: Record<string, Times> = {};
  if (!rounds.length) throw new Error(`no recorded round or family ${named.join(" ")}; recorded: ${[...recorded(), ...recordedWide()].join(" ")}`);
  const own = mkdtempSync(join(tmpdir(), "truth-"));
  process.on("exit", () => rmSync(own, { recursive: true, force: true }));
  const theirs = against ? await phase(`writing out ${against.slice(0, 9)}`, async () => checkout(against, own)) : null;
  // The same sources are the same server: it is built once.
  const differs = theirs && sourcesOf(theirs).key !== sourcesOf(ROOT).key;
  const [server, trunk, stock] = await Promise.all([
    phase("building this commit's server", () => (named.length && !against ? buildHere() : build(ROOT, own, CANDIDATES))),
    differs && phase("building trunk's server", () => build(theirs, own, TRUNK)), phase("fetching Mojang's server", stockFolder)]);
  const from = worlds(own);
  // One throw of the dice is one of many things the game may do, and stock's takes show only some of the others: what misses is thrown again,
  // as soon as it has missed, and counts if it matches on at least half of the throws. What the server does wrong it does wrong on all.
  // Door two's servers take minutes to start again.
  const full = named.length ? 1000 : 6, dice = new OtherDice(), first = new Map<string, Result[]>(), isLate = (got: Result[]) => got.some((r) => r.wrong.some((w) => w.startsWith(LATE)));
  const played = (alone: boolean) => ({ round, luck }: Play, got: Result[]): Play[] | void => {
    if (luck) return dice.count(round, got);
    first.set(round, got);
    if (!doorTwo && (alone || !isLate(got))) return dice.ask(round, got);
  };
  await phase("playing the recordings, and again on other dice what missed", () => playEach(server.binary, stock, from, rounds.map((round) => ({ round, luck: 0, shown: full })), played(false), engines, times));
  // Late among all the others may be this machine; late by itself is the server, and counts.
  const late = rounds.filter((r) => isLate(first.get(r)!));
  if (!doorTwo && late.length) await phase(`playing ${late.join(" ")} again, alone`, async () => { for (const round of late) await playEach(server.binary, stock, from, [{ round, luck: 0, shown: full }], played(true), engines, times); });
  const all = dice.settle(rounds.flatMap((r) => first.get(r)!));
  const features = distinct(all.map((r) => ({ ...r, wrong: [...r.wrong] })), (f) => (groupOf(family(f)) === "plugins" ? "plugins" : "")); // a plugin that is missing is not the game's miss
  // A server that plays nothing here has no score here: it is this machine, or it does not start.
  if (!named.length && !doorTwo && !features.some((r) => r.matched)) throw new Error(`FAILED while playing the recordings: nothing matched. ${features[0].feature}: ${features[0].wrong[0]}`);
  const shown = one && /[./]/.test(one) ? all.filter((r) => r.feature === one || idOf(r.feature) === one) : features;
  if (named.length) for (const r of shown) say(`${r.matched ? "match " : "DIFFER"} ${r.feature}${r.wrong.map((w) => `\n         ${w}`).join("")}`);
  else {
    const by = new Map<string, [number, number]>();
    for (const r of features) { const k = family(r.feature), n = by.get(k) ?? [0, 0]; by.set(k, [n[0] + Number(r.matched), n[1] + 1]); }
    const groups = new Map<string, string[]>();
    for (const [k, [n, m]] of by) { const g = groupOf(k); groups.set(g, [...(groups.get(g) ?? []), `${k} ${n}/${m}`]); }
    for (const [g, l] of groups) { const some = features.filter((r) => groupOf(family(r.feature)) === g); say(`${g}: ${some.filter((r) => r.matched).length} of ${some.length}\n  ${l.join("  ")}`); }
  }
  // Starting is told apart from playing, so a server that is slow to come up is not taken for one that plays wrong. The recording begins once every plugin and mod is loaded.
  for (const [r, t] of Object.entries(times)) if (WIDE[family(r)].family === "mods" || WIDE[family(r)].family === "plugins" || t.playMs === undefined)
    say(`${r}: ${t.playMs === undefined ? `did not start in ${seconds(t.startMs)}` : `started, everything loaded, in ${seconds(t.startMs)}; played in ${seconds(t.playMs)}`}`);
  if (doorTwo) for (const r of rounds) {
    const spent = Object.entries(engines).filter(([k]) => family(k) === r).map(([, e]) => e), sum = (k: keyof Engines) => spent.reduce((n, e) => n + e[k], 0), whole = sum("java") + sum("vm") + sum("server");
    const part = (n: number) => `${((n / whole) * 100).toFixed(1)}%`;
    say(whole ? `${r}, playing: ${part(sum("server"))} of processor time in the Blood server; ${part(sum("java"))} in compiled Java (Mojang's classes, the mods, Java's library), ${part(sum("vm"))} in the Blood JVM on its behalf (${whole} samples)` : `${r}: whose code ran is not known, nothing was played`);
  }
  // Whoever reads this line may stop at 128 KB: a family's name is said once, not beside every feature.
  const families: Record<string, { matched: number; total: number }> = {};
  for (const r of shown) { const f = (families[groupOf(family(r.feature))] ??= { matched: 0, total: 0 }); f.total++; f.matched += Number(r.matched); }
  if (json) console.log(JSON.stringify({ product, ...(doorTwo && { engines }), times, matched: shown.filter((r) => r.matched).length, total: shown.length, families, features: shown.map((r) => ({ id: idOf(r.feature), pass: r.matched })) }));
  else say(`${product}: ${shown.filter((r) => r.matched).length} of ${shown.length} recorded features match${named.length ? " (a quick check of a part, not the score)" : ""}`);
  if (against) {
    // The same server matches the same. Of another, only rounds with something wrong now can show a loss.
    const now = new Map(all.map((r) => [r.feature, r])), same = !trunk || trunk.key === server.key;
    const doubtful = rounds.filter((r) => all.some((x) => !x.matched && family(x.feature) === r));
    let lost = same ? [] : (await phase("playing trunk's server", () => playAll(trunk.binary, stock, from, doubtful, 0))).filter((r) => r.matched && !now.get(r.feature)?.matched).map((r) => r.feature);
    // The server rolls dice of its own, and in real time a busy machine can be late: lost is what is lost six times, each on other dice.
    // (Six, for what a witch drops misses stock's five takes on one throw in three: three tries would refuse a sound change too often.)
    for (let luck = 1; luck <= 5 && lost.length; luck++) {
      const again = new Set((await phase("playing again what seems lost", () => playAll(server.binary, stock, from, [...new Set(lost.map(family))], 6, {}, luck))).filter((r) => r.matched).map((r) => r.feature));
      lost = lost.filter((f) => !again.has(f));
    }
    for (const f of lost) say(`LOST ${f}${(now.get(f)?.wrong ?? ["no longer scored"]).map((w) => `\n     ${w}`).join("")}`);
    if (lost.length) {
      say(`REFUSED: ${lost.length} feature(s) matched at ${against.slice(0, 9)} and no longer do. The score cannot drop.`);
      process.exit(1);
    }
    say(`no feature matched at ${against.slice(0, 9)} was lost${same ? ": it is the same server" : ""}`);
  }
}

const fail = (e: any) => {
  console.error(e);
  // Whoever asked for the line is told why there is no score, in a line that cannot be taken for one.
  if (process.argv.includes("--json")) writeSync(1, `${JSON.stringify({ product: productOf(process.argv), finished: false, error: String(e?.message ?? e).slice(0, 4000) })}\n`);
  process.exit(1);
};
if (isMainThread) {
  // Door two compiles its mods on a first start, which is given longer.
  if (!process.argv.includes("--door-two")) setTimeout(() => fail(new Error(`FAILED, out of time after ${LIMIT / 1000} s, while ${[...doing].map(([name, from]) => `${name} (${since(from)})`).join(" and ")}`)), LIMIT).unref();
  await main().catch(fail);
} else {
  const names = load<Names>("names");
  parentPort!.on("message", async ([r, binary, stock, from, shown, luck]) => {
    const engines: Record<string, Engines> = {}, times: Record<string, Times> = {};
    parentPort!.postMessage([await (ROUNDS[r] ? play(r, binary, stock, from, names, shown, luck) : playWide(r, binary, shown, engines, times, luck)), engines, times]);
  });
}
