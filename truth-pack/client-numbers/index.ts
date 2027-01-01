/**
 * The client against numbers from vanilla's own code.
 *
 * `ask.sh` puts questions to vanilla 1.21.1's classes in a plain Java process and records what they return. Here the same
 * questions go to the client's own functions (answer/answer.blood, compiled into the scorer's copy of the client) and every
 * number is compared. A miss names the block or mob, what is wrong with it, both numbers, and the part of the client at fault.
 */
import { execFile } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import zlib from "node:zlib";
import { Jar } from "./jar";
import { Report } from "./report";

const ANSWER_DIR = path.join(import.meta.dir, "answer");
const RECORDED = path.join(import.meta.dir, "recorded");
type Compare = (said: Buffer, ours: Buffer, report: Report, jar: () => Jar, how?: Buffer) => void;
const COMPARE: Record<string, Compare> = Object.create(null);
for (const file of fs.readdirSync(import.meta.dir).filter((f) => /^compare-.*\.ts$/.test(f)).sort()) {
  const { families } = require(path.join(import.meta.dir, file)) as { families: Record<string, Compare> };
  for (const [name, compare] of Object.entries(families)) {
    if (!/^[a-z][a-z0-9_-]*$/.test(name) || COMPARE[name] || typeof compare !== "function") throw new Error(`Bad or duplicate family ${name} in ${file}`);
    COMPARE[name] = compare;
  }
}
export const NUMBER_FAMILIES = Object.keys(COMPARE).sort();

const CACHE_ROOT = path.join(os.homedir(), ".cache", "mc-hyper", "client-numbers");
const FAMILY_SCORES_DIR = path.join(CACHE_ROOT, "family-scores");
const filesUnder = (dir: string): string[] => fs.readdirSync(dir, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name))
  .flatMap((e) => (e.isDirectory() ? filesUnder(path.join(dir, e.name)) : [path.join(dir, e.name)]));
const hashOf = (files: string[]) => {
  const h = crypto.createHash("sha256");
  for (const f of files) h.update(path.basename(f)).update("\0").update(fs.readFileSync(f)).update("\0");
  return h.digest("hex");
};
/** Changes when a question, an answer or a comparison does. */
export const numbersHash = () => hashOf([...filesUnder(import.meta.dir), ...filesUnder(RECORDED)]);
export const answererHash = () => hashOf([...filesUnder(ANSWER_DIR), import.meta.path]) + JSON.stringify(NUMBER_FAMILIES);

let cachedComparersHash: string | null = null;
function comparersHash(): string {
  if (cachedComparersHash) return cachedComparersHash;
  const tsFiles = fs.readdirSync(import.meta.dir).filter((f) => f.endsWith(".ts")).sort().map((f) => path.join(import.meta.dir, f));
  cachedComparersHash = hashOf(tsFiles);
  return cachedComparersHash;
}

/** Stock inputs hash for a single number family: its recorded `.gz` files + all comparer TypeScript sources. */
export function familyStockHash(family: string): string {
  const files = ["asked", "said", "how"]
    .map((k) => path.join(RECORDED, `${family}.${k}.gz`))
    .filter((p) => fs.existsSync(p));
  const h = crypto.createHash("sha256").update(comparersHash()).update("\0").update(family).update("\0");
  for (const f of files) h.update(path.basename(f)).update("\0").update(fs.readFileSync(f)).update("\0");
  return h.digest("hex").slice(0, 24);
}

/** Puts the answering program into a copy of the client: its files, and one line at the top of `main` that calls it. */
export function addAnswerer(clientCopy: string) {
  for (const f of filesUnder(ANSWER_DIR)) fs.copyFileSync(f, path.join(clientCopy, "client", path.basename(f)));
  // Only the build copy needs a dispatcher. An absent answer fails compilation.
  const routes = NUMBER_FAMILIES.map((name) => `    if args[2u64] == "${name}" { return route_${name.replaceAll("-", "_")}(args, raw, mut q, mut out, reg, packer) }`);
  fs.writeFileSync(path.join(clientCopy, "client", "answer_dispatch.blood"), `namespace voxel_client

fn answer_family(args: [str], raw: [u8], mut q: Question, mut out: std.bytes.Bytes, reg: BakedRegistry, packer: DynamicAtlasPacker) -> u8 needs { std.sys.Fs, std.sys.Net, std.sys.Poll } {
${routes.join("\n")}
    7u8
}
`);
  const file = path.join(clientCopy, "client", "main.blood");
  const main = fs.readFileSync(file, "utf8");
  const hook = '        if args.len() == 5u64 && args[0u64] == "answer" { return answer_main(args.view_of()) }\n';
  if (main.includes(hook)) return;
  const line = "        let args = std.os.args()\n";
  const at = main.indexOf(line, main.indexOf("pub fn main() -> u8 {"));
  if (at < 0) throw new Error("the client's main no longer reads its arguments where truth-pack/client-numbers/index.ts expects");
  fs.writeFileSync(file, main.slice(0, at + line.length) + hook + main.slice(at + line.length));
}

type SerializedReport = {
  schema: "client-numbers-family-v2";
  family: string;
  checks: [string, number][];
  why: [string, string][];
  told: string[];
  causes: [string, { count: number; checks: string[]; things: [string, number][]; first: string[] }][];
};

function serializeReport(r: Report): SerializedReport {
  return {
    schema: "client-numbers-family-v2",
    family: r.family,
    checks: [...r.checks.entries()],
    why: [...r.why.entries()],
    told: [...r.told],
    causes: [...r.causes.entries()].map(([k, c]) => [k, { count: c.count, checks: [...c.checks], things: [...c.things.entries()], first: c.first }]),
  };
}

function deserializeReport(s: SerializedReport): Report {
  const r = new Report(s.family);
  for (const [k, v] of s.checks) r.checks.set(k, v);
  for (const [k, v] of s.why) r.why.set(k, v);
  r.told = new Set(s.told);
  for (const [k, c] of s.causes) r.causes.set(k, { count: c.count, checks: new Set(c.checks), things: new Map(c.things), first: c.first });
  return r;
}

function pruneFamilyScores(family: string, keep = 4) {
  try {
    const prefix = `${family}-`;
    const entries = fs.readdirSync(FAMILY_SCORES_DIR)
      .filter((f) => f.startsWith(prefix) && f.endsWith(".json"))
      .map((f) => { const full = path.join(FAMILY_SCORES_DIR, f); return { full, mtime: fs.statSync(full).mtimeMs }; })
      .sort((a, b) => b.mtime - a.mtime);
    for (const old of entries.slice(keep)) try { fs.rmSync(old.full, { force: true }); } catch {}
  } catch {}
}

/** A kept report under `key`, or nothing when there is none or it is damaged. */
function keptReport(family: string, key: string): Report | undefined {
  try {
    const { digest, report } = JSON.parse(fs.readFileSync(path.join(FAMILY_SCORES_DIR, `${family}-${key}.json`), "utf8"));
    const right = crypto.createHash("sha256").update(key).update(JSON.stringify(report)).digest("hex") === digest;
    if (right && report?.schema === "client-numbers-family-v2" && report.family === family && Array.isArray(report.checks) && report.checks.length > 0) return deserializeReport(report);
  } catch {}
}

function keepReport(key: string, rep: Report) {
  if (rep.checks.size === 0 || rep.checks.has("no answer")) return;
  try {
    const file = path.join(FAMILY_SCORES_DIR, `${rep.family}-${key}.json`), tmp = `${file}.${process.pid}.tmp`, report = serializeReport(rep);
    fs.mkdirSync(FAMILY_SCORES_DIR, { recursive: true });
    fs.writeFileSync(tmp, JSON.stringify({ digest: crypto.createHash("sha256").update(key).update(JSON.stringify(report)).digest("hex"), report }));
    fs.renameSync(tmp, file);
    pruneFamilyScores(rep.family, 8);
  } catch {}
}

/** `scoreNumbers` for several families at once: comparing is all processor, so each has a thread. In the order asked. */
export async function scoreAllNumbers(exe: string, jar: string, families: string[], useCache = false): Promise<Report[]> {
  const reports = new Map<string, Report>(), todo: string[] = [];
  const keys = new Map<string, string>();
  // Hash the actual program once. A source-level name walk misses generated code,
  // implicit calls, dependencies and compiler changes. Explicit executables bypass reuse.
  const program = useCache && families.length ? hashOf([exe, jar]) : null;
  for (const family of families) {
    if (program) {
      const key = crypto.createHash("sha256").update(program).update(familyStockHash(family)).digest("hex"), kept = keptReport(family, key);
      if (kept) { reports.set(family, kept); continue; }
      keys.set(family, key);
    }
    todo.push(family);
  }
  // The long ones first, or one of them runs alone at the end.
  const long = ["particles", "uses", "ui", "pistons", "block-entities", "level-events", "block-sounds", "blocks", "riding", "packs", "movement", "sky", "weather"];
  todo.sort((a, b) => (long.indexOf(b) < 0 ? 0 : long.length - long.indexOf(b)) - (long.indexOf(a) < 0 ? 0 : long.length - long.indexOf(a)));
  if (todo.length > 0) {
    await Promise.all(Array.from({ length: Math.min(os.availableParallelism(), todo.length) }, async () => {
      const worker = new Worker(import.meta.path);
      try {
        for (let family = todo.shift(); family; family = todo.shift()) {
          const said = await new Promise<Report>((done, failed) => {
            worker.onmessage = (e) => done(e.data);
            worker.onerror = (e) => failed(new Error(`comparing ${family}: ${e.message}`));
            worker.postMessage([exe, jar, family, useCache]);
          });
          const rep = Object.assign(new Report(family), said);
          reports.set(family, rep);
          if (keys.has(family)) keepReport(keys.get(family)!, rep);
        }
      } finally {
        worker.terminate();
      }
    }));
  }
  return families.map((f) => reports.get(f)!);
}

if (!Bun.isMainThread) {
  self.onmessage = async (e: MessageEvent<[string, string, string, boolean]>) => { postMessage({ ...(await scoreNumbers(...e.data)) }); };
}

/** Which sounds there are: a file of the game's that is not in its jar, fetched once from Mojang and kept beside the others. */
async function soundsJson(): Promise<Buffer> {
  const sha1 = "09eab141cce7550f9a74c65db0e9abbb342cf50f", at = path.join(process.env.MC_GAME ?? path.join(os.homedir(), ".mmt/game/1.21.1"), "sounds.json");
  const right = (b: Buffer) => crypto.createHash("sha1").update(b).digest("hex") === sha1;
  if (fs.existsSync(at)) { const kept = fs.readFileSync(at); if (right(kept)) return kept; }
  const got = Buffer.from(await (await fetch(`https://resources.download.minecraft.net/${sha1.slice(0, 2)}/${sha1}`)).arrayBuffer());
  if (!right(got)) throw new Error("Mojang's list of sounds did not arrive whole");
  fs.mkdirSync(path.dirname(at), { recursive: true });
  fs.writeFileSync(`${at}.${process.pid}`, got); fs.renameSync(`${at}.${process.pid}`, at);
  return got;
}

/**
 * Asks the built client one family and compares. A client that gives no answer gets every check wrong. Most edits change
 * the answers of a family or two: with `useCache`, answers that are byte for byte what was compared before are not compared again.
 */
export async function scoreNumbers(exe: string, jar: string, family: string, useCache = false): Promise<Report> {
  const report = new Report(family);
  const read = (kind: string) => zlib.gunzipSync(fs.readFileSync(path.join(RECORDED, `${family}.${kind}.gz`)));
  const dir = fs.mkdtempSync(path.join(fs.existsSync("/var/tmp") ? "/var/tmp" : os.tmpdir(), "numbers-"));
  try {
    const asked = path.join(dir, "asked"), answered = path.join(dir, "answered");
    fs.writeFileSync(asked, read("asked"));
    if (family === "soundevents") fs.writeFileSync(`${asked}.sounds.json`, await soundsJson());
    const ran = await new Promise<{ failed: string | null; stderr: string }>((done) => {
      execFile(exe, ["answer", jar, family, asked, answered], { encoding: "utf8", timeout: 300_000, maxBuffer: 1 << 26, windowsHide: true }, (e, _out, stderr) => done({ failed: e ? String(e.code ?? e.signal) : null, stderr }));
    });
    const ours = ran.failed === null && fs.existsSync(answered) ? fs.readFileSync(answered) : null;
    const key = ours && useCache ? crypto.createHash("sha256").update(hashOf([jar])).update(familyStockHash(family)).update(Bun.SHA256.hash(ours)).digest("hex") : undefined;
    const kept = key && keptReport(family, key);
    if (kept) return kept;
    if (ours) {
      try { COMPARE[family]!(read("said"), ours, report, () => new Jar(jar), fs.existsSync(path.join(RECORDED, `${family}.how.gz`)) ? read("how") : undefined); } catch (e: any) { report.unread(String(e?.message ?? e)); }
      if (key) keepReport(key, report);
    } else report.wrong("no answer", `the client gave no answer (exit ${ran.failed})`, family, (ran.stderr || "").trim().split("\n").slice(0, 3).join(" | "));
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
  return report;
}
