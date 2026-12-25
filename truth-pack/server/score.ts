// Plays every recording in the pack into the Blood server and prints how many recorded features match.
//   bun truth-pack/server/score.ts                    N of M recorded features match
//   bun truth-pack/server/score.ts <round|feature>    the same for one, saying what differs
//   bun truth-pack/server/score.ts --against <commit> refuses (exit 1) if a feature that commit matched no longer does
//   ... --json                                        one line: {product, matched, total, features: [{id, pass}]}
// No game, no client and no Java runs. Every server scored, trunk's too, is built from its sources and played in this
// run, in a folder of this run's own: a server or a list of matches lying in a cache is nobody's word.
import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { availableParallelism, homedir, tmpdir } from "node:os";
import { delimiter, dirname, join, resolve } from "node:path";
import { isMainThread, parentPort, Worker } from "node:worker_threads";
import { distinct, lights, lightsOf, score, strolls, Timeline, whole, type Result } from "./compare.ts";
import { WHOLE, observe, saved, type Fact, type Names } from "./facts.ts";
import { CACHE, HERE, PACK, frames, lines, load, placeWorld, recorded, stockFolder, type Recorded } from "./pack.ts";
import { PROPERTIES, ROUNDS } from "./rounds.ts";
import { overSocket, wireFacts } from "./socket.ts";

const ROOT = resolve(HERE, "../..");
// Each round writes its own world; in memory where there is any, for the disk is shared.
const SCRATCH = existsSync("/dev/shm") ? "/dev/shm" : tmpdir();
const sha = (...parts: (string | Buffer)[]) => parts.reduce((h, p) => h.update(p), createHash("sha1")).digest("hex").slice(0, 16);

function run(cmd: string[], cwd: string, env: Record<string, string> = {}, patience = 110_000): Promise<{ code: number | null; text: string }> {
  return new Promise((done) => {
    const p = spawn(cmd[0], cmd.slice(1), { cwd, env: { ...process.env, ...env }, timeout: patience, killSignal: "SIGKILL" });
    let text = "";
    p.stdout.on("data", (d) => (text += d));
    p.stderr.on("data", (d) => (text += d));
    p.on("error", (e) => done({ code: 127, text: String(e) }));
    p.on("close", (code) => done({ code, text }));
  });
}

/** A build folder nobody else is using. Its compiler store only ever builds the sources lying beside it. */
async function claim(): Promise<{ dir: string; free: () => void }> {
  for (;;) {
    for (const n of [0, 1, 2]) {
      const dir = join(CACHE, "build", String(n)), lock = join(dir, "lock");
      mkdirSync(join(dir, "src"), { recursive: true });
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

/** The server built from the sources in `root` into `to`, and the hash of what it was built from. */
async function build(root: string, to: string): Promise<{ binary: string; key: string }> {
  const list = (cwd: string) => spawnSync("git", ["ls-files", "-co", "--exclude-standard", "-z", "--", "blood-*", "workspace.blood", "package.lock"], { cwd, encoding: "utf8", maxBuffer: 1 << 28 })
    .stdout.split("\0").filter((f) => /\.(blood|c|h|lock)$/.test(f) && existsSync(join(cwd, f))).sort();
  const sources = new Map(list(root).map((f) => [f, readFileSync(join(root, f))]));
  const exe = process.platform === "win32" ? "blood.exe" : "blood", home = join(homedir(), ".blood");
  const blood = [join(home, "bin", exe), Bun.which("blood")].find((f) => f && existsSync(f));
  if (!blood) throw new Error("no blood compiler in ~/.blood/bin or on PATH");
  // `bin/blood` may be a launcher; the compiler behind it is what a build depends on.
  const real = realpathSync([join(home, "default", exe), blood].find((f) => existsSync(f))!), compiler = statSync(real);
  const key = sha(`${real} ${compiler.size} ${compiler.mtimeMs}`, ...[...sources].flatMap(([f, text]) => [f, "\0", text]));
  const binary = join(to, key);
  const { dir, free } = await claim();
  try {
    const src = join(dir, "src");
    if (!existsSync(join(src, ".git"))) spawnSync("git", ["init", "-q", src]);
    for (const f of list(src)) if (!sources.has(f)) rmSync(join(src, f));
    for (const [f, text] of sources) {
      const at = join(src, f);
      if (existsSync(at) && readFileSync(at).equals(text)) continue;
      mkdirSync(dirname(at), { recursive: true });
      writeFileSync(at, text);
    }
    const r = await run([blood, "--db", join(dir, "db"), "build", "mchyper_blood.main", "--dev", "--opt", "1", "-o", binary], join(src, "blood-server/app"),
      { PATH: `${dirname(blood)}${delimiter}${process.env.PATH}` }, 280_000); // two servers from nothing on a busy machine
    // A store that belongs to another checkout builds that checkout's sources, with only a warning.
    if (r.code !== 0 || !existsSync(binary) || r.text.includes("belongs to workspace")) throw new Error(`the server does not build (${r.code ?? "out of time"}):\n${r.text.slice(-3000)}`);
  } finally {
    free();
  }
  return { binary, key };
}

/** The pack's worlds, unpacked into `to`. */
function worlds(to: string): string {
  const dir = join(to, "worlds");
  mkdirSync(dir);
  if (spawnSync("tar", ["-xJf", join(PACK, "worlds.tar.xz"), "-C", dir]).status !== 0) throw new Error("the pack's worlds do not unpack");
  return dir;
}

async function play(round: string, binary: string, stock: string, from: string, names: Names, shown: number): Promise<Result[]> {
  const def = ROUNDS[round], pack = load<Recorded>(`round-${round}`);
  const dir = mkdtempSync(join(SCRATCH, `truth-${round}-`));
  try {
    placeWorld(from, def.world, join(dir, "world"));
    for (const name of ["libraries", "versions"]) symlinkSync(join(stock, name), join(dir, name));
    writeFileSync(join(dir, "eula.txt"), "eula=true\n");
    const set = { ...PROPERTIES, ...(def.world === "flat" && { "level-type": "minecraft\\:flat" }), ...(def.socket && { "enable-rcon": "true", "rcon.password": "recorder" }) };
    writeFileSync(join(dir, "server.properties"), Object.entries(set).map(([k, v]) => `${k}=${v}\n`).join(""));
    const out: Result[] = [];
    let died = "";
    for (const [s, session] of pack.sessions.entries()) {
      const label = s ? `${round}-reopened` : round;
      const trace = join(dir, `${s}.trace`), answers = join(dir, `${s}.answers`);
      writeFileSync(trace, `${session.input}\n`);
      const inputs = lines(session.input);
      const live = def.socket ? await overSocket([binary, "--pack", dir, "--host", "127.0.0.1", "--port", "0", "--rcon-port", "0"], dir, "recorder", inputs) : null;
      if (live) died = live.died;
      const r = died || live ? null : await run([binary, "--pack", dir, "--host", "127.0.0.1", "--port", "0", "--replay", trace, "--replay-out", answers, "--replay-save"], dir);
      if (r && (r.code !== 0 || !existsSync(answers))) died = `the server stopped (${r.code}): ${r.text.trim().split("\n").at(-1)}`;
      const ours = live ? live.lines : died ? [] : lines(readFileSync(answers, "utf8").split("\n").filter(Boolean).map((l) => {
        // `S <tick> <hex>`, stamped in ticks, becomes a trace line.
        const a = l.indexOf(" "), b = l.indexOf(" ", a + 1);
        return `${Number(b < 0 ? l.slice(a + 1) : l.slice(a + 1, b)) * 50} ${l.slice(0, a)} ${b < 0 ? "" : l.slice(b + 1)}`;
      }).join("\n"));
      const all = live ? ours : [...inputs.filter((l) => l.kind === "C" || l.kind === "D"), ...ours].sort((a, b) => a.at - b.at);
      // The commands' answers come back in the order they were given.
      const answered = ours.filter((l) => l.kind === "R"), asked = inputs.filter((l) => l.kind === "R");
      session.steps.forEach((steps, lane) => {
        const facts: Fact[] = observe(frames(all, lane), { names, asked: new Set(session.asked), chunks: def.chunks, join: def.join });
        if (lane === 0 && def.commands) asked.forEach((c, i) => answered[i] && facts.push({ at: c.at, facet: "commands", key: `answer to /${c.rest}: ${answered[i].rest.trim().replaceAll("\n", " / ")}`, value: "", event: true }));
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

/** Plays rounds into one server, all of a machine's cores at it. */
async function playAll(binary: string, stock: string, from: string, rounds: string[], shown: number): Promise<Result[]> {
  const out = new Map<string, Result[]>();
  // Each core plays and compares a round at a time, the longest first; one played in real time is as long as any.
  const size = (r: string) => (ROUNDS[r].socket ? Infinity : statSync(join(PACK, `round-${r}.json.gz`)).size);
  const queue = [...rounds].sort((a, b) => size(b) - size(a) || 0);
  await Promise.all(Array.from({ length: Math.min(availableParallelism(), 12, rounds.length) }, () => new Promise<void>((done, fail) => {
    const worker = new Worker(new URL(import.meta.url));
    const next = () => { const r = queue.shift(); if (r) worker.postMessage([r, binary, stock, from, shown]); else worker.terminate().then(() => done()); };
    worker.on("error", fail);
    worker.on("message", ([r, got]: [string, Result[]]) => { out.set(r, got); next(); });
    next();
  })));
  return rounds.flatMap((r) => out.get(r)!);
}

/** Another commit's files in `to`, or null if it is from before the driver could play recordings. */
function checkout(commit: string, to: string): string | null {
  const rev = spawnSync("git", ["rev-parse", `${commit}^{commit}`], { cwd: ROOT, encoding: "utf8" });
  if (rev.status !== 0) throw new Error(`no commit ${commit}`);
  const dir = join(to, "theirs");
  mkdirSync(dir);
  if (spawnSync("sh", ["-c", 'git archive "$0" | tar -x -C "$1" && git -C "$1" init -q', rev.stdout.trim(), dir], { cwd: ROOT }).status !== 0) throw new Error(`cannot read ${commit}`);
  return existsSync(join(dir, "truth-pack/server/score.ts")) ? dir : null;
}

/** `<round>.<feature>`: a round's reopened and second-player halves belong to the round. */
const family = (feature: string) => feature.split(/[./]/)[0].replace(/(-reopened|-other)+$/, "");
const idOf = (feature: string) => `${family(feature)}.${feature.slice(family(feature).length).replace(/^[-/]/, "")}`;

async function main() {
  const args = process.argv.slice(2);
  const at = args.indexOf("--against");
  const against = at >= 0 ? args.splice(at, 2)[1] : null;
  const json = args.includes("--json"), one = args.find((a) => a !== "--json");
  // With --json, stdout is the one line and nothing else.
  const say = json ? console.error : console.log;
  mkdirSync(CACHE, { recursive: true });
  const rounds = recorded().filter((r) => !one || r === family(one));
  if (!rounds.length) throw new Error(`no recorded round ${one}; recorded: ${recorded().join(" ")}`);
  const own = mkdtempSync(join(tmpdir(), "truth-"));
  process.on("exit", () => rmSync(own, { recursive: true, force: true }));
  const theirs = against ? checkout(against, own) : null;
  const [server, trunk, stock] = await Promise.all([build(ROOT, own), theirs && build(theirs, own), stockFolder()]);
  const from = worlds(own), all = await playAll(server.binary, stock, from, rounds, one ? 1000 : 6);
  const features = distinct(all.map((r) => ({ ...r, wrong: [...r.wrong] })));
  const shown = one && /[./]/.test(one) ? all.filter((r) => r.feature === one || idOf(r.feature) === one) : features;
  if (one) for (const r of shown) say(`${r.matched ? "match " : "DIFFER"} ${r.feature}${r.wrong.map((w) => `\n         ${w}`).join("")}`);
  else {
    const by = new Map<string, [number, number]>();
    for (const r of features) { const k = family(r.feature), n = by.get(k) ?? [0, 0]; by.set(k, [n[0] + Number(r.matched), n[1] + 1]); }
    say([...by].map(([k, [n, m]]) => `${k} ${n}/${m}`).join("  "));
  }
  if (json) console.log(JSON.stringify({ product: "Hyper MC server", matched: shown.filter((r) => r.matched).length, total: shown.length, features: shown.map((r) => ({ id: idOf(r.feature), pass: r.matched })) }));
  else say(`Hyper MC server: ${shown.filter((r) => r.matched).length} of ${shown.length} recorded features match`);
  if (against) {
    // The same server matches the same. Of another, only rounds with something wrong now can show a loss.
    const now = new Map(all.map((r) => [r.feature, r])), same = !trunk || trunk.key === server.key;
    const doubtful = rounds.filter((r) => all.some((x) => !x.matched && family(x.feature) === r));
    let lost = same ? [] : (await playAll(trunk.binary, stock, from, doubtful, 0)).filter((r) => r.matched && !now.get(r.feature)?.matched).map((r) => r.feature);
    // In real time a busy machine can be late: what a socket round lost is lost only if it is lost three times.
    for (let more = 2; more && lost.some((f) => ROUNDS[family(f)].socket); more--) {
      const again = new Set((await playAll(server.binary, stock, from, [...new Set(lost.map(family))].filter((r) => ROUNDS[r].socket), 6)).filter((r) => r.matched).map((r) => r.feature));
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

if (isMainThread) await main();
else {
  const names = load<Names>("names");
  parentPort!.on("message", async ([r, binary, stock, from, shown]) => parentPort!.postMessage([r, await play(r, binary, stock, from, names, shown)]));
}
