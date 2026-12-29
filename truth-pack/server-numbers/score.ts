/**
 * How many of the things the 1.21.1 server has does ours do as vanilla's own code does them.
 *
 * `ask.sh` put questions to vanilla's classes and wrote down what they answered. Here the same questions go to the server's own
 * functions (answer/answer.blood, compiled over a copy of these sources) and every answer is compared. The most there is to
 * reach is the list (list.ts), not what has been asked: a thing nobody asked about yet does not count as right.
 *
 *   bun truth-pack/server-numbers/score.ts                  # the score, by kind, and what this change made right or wrong
 *   bun truth-pack/server-numbers/score.ts sugar_cane       # only things with this in their name, each wrong answer beside vanilla's
 *   bun truth-pack/server-numbers/score.ts --json           # one line for tools
 */
import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, readdirSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { delimiter, dirname, join } from "node:path";
import { gunzipSync } from "node:zlib";
import { stockFolder } from "../server/pack.ts";
import { ROOT, things } from "./list.ts";

const PRODUCT = "Hyper MC server against vanilla's own code";
const HERE = import.meta.dir, RECORDED = join(HERE, "recorded");
const sha = (...parts: (string | Buffer)[]) => { const h = createHash("sha256"); for (const p of parts) h.update(p); return h.digest("hex").slice(0, 20); };
const args = process.argv.slice(2), json = args.includes("--json"), wanted = args.filter((a) => !a.startsWith("--"));
const DIR = join(process.env.NUMBERS_CACHE ?? join(homedir(), ".cache/mc-hyper/server-numbers"), sha(ROOT));

function run(cmd: string[], cwd: string, patience: number): Promise<{ code: number | null; text: string }> {
  return new Promise((done) => {
    const p = spawn(cmd[0]!, cmd.slice(1), { cwd, timeout: patience, killSignal: "SIGKILL", env: { ...process.env, PATH: `${dirname(cmd[0]!)}${delimiter}${process.env.PATH}` } });
    let text = "";
    p.stdout.on("data", (d) => (text += d));
    p.stderr.on("data", (d) => (text += d));
    p.on("error", (e) => done({ code: 127, text: String(e) }));
    p.on("close", (code) => done({ code, text }));
  });
}

/** The answering program over these sources, built in a copy of them that only this checkout uses. */
async function build(): Promise<string> {
  const listed = (cwd: string) => spawnSync("git", ["ls-files", "-co", "--exclude-standard", "-z", "--", "blood-*", "workspace.blood", "package.lock"], { cwd, encoding: "utf8", maxBuffer: 1 << 28 }).stdout
    .split("\0").filter((f) => /\.(blood|c|h|lock)$/.test(f) && existsSync(join(cwd, f)));
  const sources = new Map(listed(ROOT).map((f) => [f, readFileSync(join(ROOT, f))]));
  // main.blood is the program; every other file answers for some families.
  for (const f of readdirSync(join(HERE, "answer"))) if (f.endsWith(".blood")) sources.set(f === "main.blood" ? "blood-server/app/main.blood" : `blood-server/mc-proto/asked_${f}`, readFileSync(join(HERE, "answer", f)));
  // Blood collects files but cannot enumerate their functions. Assemble the dispatcher in the scorer's build copy.
  const dir = join(HERE, "answer/families");
  const calls: string[] = [];
  for (const file of readdirSync(dir).filter((f) => f.endsWith(".blood")).sort()) {
    const name = file.slice(0, -6);
    sources.set(`blood-server/mc-proto/asked_family_${file}`, readFileSync(join(dir, file)));
    calls.push(`    if a.route_${name}(mut host, mut slots, jar, mut out, thing) { return true }`);
  }
  sources.set("blood-server/mc-proto/asked_dispatch.blood", Buffer.from(`namespace mc_proto

fn Asking.dispatch(mut a: Asking, mut host: WorldHost, mut slots: Vec<SessionSlot>, jar: str, mut out: std.bytes.Bytes, thing: str) -> bool needs { std.sys.Fs, std.sys.Stdio, std.sys.Clock, jvm.AotBridgeC, jvm.HostLibs } {
${calls.join("\n")}
    false
}
`));
  const blood = [join(homedir(), ".blood/bin/blood"), Bun.which("blood")].find((f) => f && existsSync(f));
  if (!blood) throw new Error("no blood compiler in ~/.blood/bin or on PATH");
  const key = sha(...[...sources].sort((a, b) => (a[0] < b[0] ? -1 : 1)).flatMap(([f, text]) => [f, "\0", text])), binary = join(DIR, key);
  if (existsSync(binary)) return binary;
  const src = join(DIR, "src");
  mkdirSync(src, { recursive: true });
  if (!existsSync(join(src, ".git"))) spawnSync("git", ["init", "-q", src]);
  for (const f of listed(src)) if (!sources.has(f)) rmSync(join(src, f));
  for (const [f, text] of sources) {
    const at = join(src, f);
    if (existsSync(at) && readFileSync(at).equals(text)) continue;
    mkdirSync(dirname(at), { recursive: true });
    writeFileSync(at, text);
  }
  const fetched = await run([blood, "pkg", "fetch"], src, 120_000);
  if (fetched.code !== 0) throw new Error(`the server's Blood packages do not arrive:\n${fetched.text.slice(-2000)}`);
  const part = `${binary}.part`, r = await run([blood, "--db", join(DIR, "db"), "build", "mchyper_blood.main", "--dev", "--opt", "1", "-o", part], join(src, "blood-server/app"), 290_000);
  if (r.code !== 0 || !existsSync(part)) throw new Error(`the server does not build with the answering program (${r.code ?? "out of time"}):\n${r.text.slice(-4000)}`);
  for (const f of readdirSync(DIR)) if (/^[0-9a-f]{20}$/.test(f)) rmSync(join(DIR, f));
  renameSync(part, binary);
  return binary;
}

type Wrong = { scene: string; asked: string; vanilla: string; ours: string };
type Result = { right: number; wrong: number; first: Wrong[]; stirred?: boolean };

/** Whether ours is vanilla's answer. What vanilla itself said otherwise each time it was asked is written `name=?`, and is not compared. */
function same(ours: string | undefined, vanilla: string): boolean {
  if (ours === vanilla) return true;
  const loose = [...vanilla.matchAll(/(?:^| )([^ =]+)=\?(?= |$)/g)].map((m) => m[1]!);
  if (!loose.length || ours === undefined || ours === "?") return false;
  const rest = (line: string) => line.split(" ").filter((w) => !loose.some((k) => w.startsWith(`${k}=`))).join(" ").replace(/^nothing$/, "");
  return rest(ours) === rest(vanilla);
}

/** One family: vanilla's answers beside ours, by the thing asked about. A server that stops half way gets the rest wrong. */
async function judge(binary: string, jar: string, family: string, out: Map<string, Result>) {
  const askedGz = readFileSync(join(RECORDED, `${family}.asked.gz`)), saidGz = readFileSync(join(RECORDED, `${family}.said.gz`));
  const jarStat = statSync(jar), cacheDir = join(DIR, "family-scores");
  const cacheKey = sha(binary.split(/[\\/]/).at(-1) ?? binary, "\0", family, "\0", askedGz, "\0", saidGz, "\0", `${jarStat.size}:${jarStat.mtimeMs}`);
  const cacheFile = join(cacheDir, `${cacheKey}.json`);
  const merge = (entries: [string, Result][]) => {
    for (const [thing, r] of entries) {
      let t = out.get(thing);
      if (!t) out.set(thing, (t = { right: 0, wrong: 0, first: [] }));
      t.right += r.right;
      t.wrong += r.wrong;
      if (r.stirred) t.stirred = true;
      for (const w of r.first) if (t.first.length < 200) t.first.push(w);
    }
  };
  if (!process.env.NUMBERS_NO_CACHE && existsSync(cacheFile)) {
    try {
      merge(JSON.parse(readFileSync(cacheFile, "utf8")) as [string, Result][]);
      return;
    } catch { /* corrupt cache entry; recompute */ }
  }
  const asked = join(DIR, `${family}.asked`), said = join(DIR, `${family}.ours`);
  const questions = gunzipSync(askedGz);
  writeFileSync(asked, questions);
  rmSync(said, { force: true });
  const r = await run([binary, jar, asked, said], DIR, 120_000);
  if (r.code !== 0) console.error(`${family}: our server gave no answers (${r.code ?? "out of time"}) ${r.text.slice(-400)}`);
  const ours = existsSync(said) ? readFileSync(said, "utf8").split("\n") : [], vanilla = gunzipSync(saidGz).toString().split("\n");
  const local = new Map<string, Result>();
  let scene = "", n = 0;
  for (const line of questions.toString().split("\n")) {
    if (line[0] === "S") scene = line.slice(2);
    if (line[0] !== "Q") continue;
    const end = line.indexOf(" ", 2), qAsked = line.slice(2, end < 0 ? undefined : end).replaceAll("~", " "); // a space of a name is written so
    // One question may run several things on the list, with `+` between them; a brew has a `+` of its own.
    for (const thing of qAsked.split(/\+(?=[\w-]+\/)/)) {
      let t = local.get(thing);
      if (!t) local.set(thing, (t = { right: 0, wrong: 0, first: [] }));
      if (vanilla[n]) t.stirred = true;
      if (same(ours[n], vanilla[n]!)) t.right++;
      else if (++t.wrong <= 200) t.first.push({ scene, asked: end < 0 ? "" : line.slice(end + 1), vanilla: vanilla[n]!, ours: ours[n] ?? "no answer" });
    }
    n++;
  }
  const entries = [...local.entries()];
  merge(entries);
  if (r.code === 0 && !process.env.NUMBERS_NO_CACHE) {
    mkdirSync(cacheDir, { recursive: true });
    const tmp = `${cacheFile}.${process.pid}.tmp`;
    writeFileSync(tmp, JSON.stringify(entries));
    renameSync(tmp, cacheFile);
  }
}

async function main() {
  mkdirSync(DIR, { recursive: true });
  const from = performance.now(), [binary, stock] = await Promise.all([build(), stockFolder()]), jar = join(stock, "versions/1.21.1/server-1.21.1.jar"), built = performance.now();
  const out = new Map<string, Result>();
  const families = readdirSync(RECORDED).filter((f) => f.endsWith(".asked.gz")).map((f) => f.slice(0, -9));
  await Promise.all(families.map((f) => judge(binary, jar, f, out)));
  // What vanilla never did anything about proves nothing, however right we are.
  for (const [t, r] of out) if (!r.stirred) out.delete(t);
  const list = things(), names = new Set(list.map((t) => `${t.kind}/${t.name}`));
  for (const t of out.keys()) if (!names.has(t)) throw new Error(`${t} was asked about and is not on the list`);
  const features = Object.fromEntries([...out].map(([t, r]) => [t, r.wrong === 0]));
  const matched = Object.values(features).filter(Boolean).length;
  if (json) {
    // As the queue reads a score: how much of each kind, the whole list counted, and each thing asked about.
    const families: Record<string, { matched: number; total: number }> = {};
    for (const t of list) { const f = (families[t.kind] ??= { matched: 0, total: 0 }); f.total++; f.matched += Number(features[`${t.kind}/${t.name}`] === true); }
    return console.log(JSON.stringify({ product: PRODUCT, matched, total: list.length, asked: out.size, families, features: Object.entries(features).map(([id, pass]) => ({ id, pass })) }));
  }

  const shown = [...out].filter(([t, r]) => r.wrong && wanted.length && wanted.some((w) => t.includes(w)));
  for (const [t, r] of shown.slice(0, 40)) {
    console.log(`\n${t}: ${r.right} of ${r.right + r.wrong} answers right`);
    for (const w of r.first.slice(0, shown.length > 3 ? 2 : 8)) console.log(`  asked   ${w.asked}   in ${w.scene}\n  vanilla ${w.vanilla || "nothing"}\n  ours    ${w.ours || "nothing"}`);
  }
  if (!wanted.length) {
    const kinds = new Map<string, { all: number; asked: number; right: number }>();
    for (const t of list) {
      const k = kinds.get(t.kind) ?? { all: 0, asked: 0, right: 0 }, r = out.get(`${t.kind}/${t.name}`);
      kinds.set(t.kind, k);
      k.all++;
      if (r) { k.asked++; if (!r.wrong) k.right++; }
    }
    for (const [kind, k] of kinds) if (k.asked) console.log(`${kind.padEnd(28)} ${String(k.right).padStart(5)} right of ${String(k.asked).padStart(5)} asked of ${String(k.all).padStart(5)}`);
  }
  // What the last run in this checkout had otherwise is what the change between touched.
  const last = join(DIR, "last.json"), before: Record<string, boolean> = existsSync(last) ? JSON.parse(readFileSync(last, "utf8")) : {};
  const gained = [...out.keys()].filter((t) => features[t] && before[t] === false), lost = [...out.keys()].filter((t) => !features[t] && before[t]);
  if (gained.length) console.log(`\nright since the last run: ${gained.length}: ${gained.slice(0, 30).join(", ")}`);
  if (lost.length) console.log(`\nWRONG since the last run: ${lost.length}: ${lost.slice(0, 30).join(", ")}`);
  writeFileSync(last, JSON.stringify(features));
  let answers = 0, right = 0;
  for (const r of out.values()) { answers += r.right + r.wrong; right += r.right; }
  console.log(`\n${matched} of ${list.length} things match vanilla's own code; ${out.size} have been asked about, ${right} of ${answers} answers right  (built in ${((built - from) / 1000).toFixed(1)} s, asked in ${((performance.now() - built) / 1000).toFixed(1)} s)`);
}
main().catch((e) => { if (json) console.log(JSON.stringify({ product: PRODUCT, finished: false, error: String(e.message ?? e).slice(0, 2000) })); else console.error(String(e.message ?? e)); process.exit(1); });
