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
 *   bun truth-pack/server-numbers/score.ts --check          # only whether the answering program still compiles over this server
 */
import { Database } from "bun:sqlite";
import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, readdirSync, renameSync, rmSync, statSync, utimesSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { basename, delimiter, dirname, join, normalize, relative, resolve } from "node:path";
import { gunzipSync } from "node:zlib";
import { stockFolder } from "../server/pack.ts";
import { ROOT, things } from "./list.ts";

const PRODUCT = "Hyper MC server against vanilla's own code";
const comparer = readFileSync(import.meta.path);
const HERE = import.meta.dir, RECORDED = join(HERE, "recorded");
const sha = (...parts: (string | Buffer)[]) => { const h = createHash("sha256"); for (const p of parts) h.update(p); return h.digest("hex").slice(0, 20); };
const args = process.argv.slice(2);
let onlyCheck = false, json = false, diff = false, limit = 40;
const onlyList: string[] = [];
const wanted: string[] = [];
for (let i = 0; i < args.length; i++) {
  const a = args[i]!;
  if (a === "--json") json = true;
  else if (a === "--check") onlyCheck = true;
  else if (a === "--diff") diff = true;
  else if (a === "--only" || a === "--family") {
    const next = args[++i];
    if (next) onlyList.push(...next.split(",").filter(Boolean));
  } else if (a.startsWith("--only=") || a.startsWith("--family=")) {
    const val = a.slice(a.indexOf("=") + 1);
    if (val) onlyList.push(...val.split(",").filter(Boolean));
  } else if (a === "--limit") {
    const n = Number(args[++i]);
    if (Number.isFinite(n) && n > 0) limit = Math.floor(n);
  } else if (a.startsWith("--limit=")) {
    const n = Number(a.slice("--limit=".length));
    if (Number.isFinite(n) && n > 0) limit = Math.floor(n);
  } else if (!a.startsWith("--")) {
    wanted.push(a);
  }
}
// Shared content-addressed caches live outside checkout-path hashing so worktrees and branch switches reuse builds and family scores.
const CACHE_ROOT = process.env.NUMBERS_CACHE ?? join(homedir(), ".cache/mc-hyper/server-numbers");
const BIN_DIR = join(CACHE_ROOT, "bins");
const SCORE_DIR = join(CACHE_ROOT, "family-scores");
// The compiler sees a synchronized snapshot under a stable path. A new checkout
// must not make the same dependency graph cold again. Reports belong to one checkout.
const COMPILER = join(CACHE_ROOT, "compiler");
const WORK = join(CACHE_ROOT, "work", sha(ROOT));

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

/** Reachable workspace package directories starting from `entryPkg`, parsed from `package.blood` and `workspace.blood`. */
function reachablePackages(root: string, entryPkg: string): string[] {
  const wsPath = join(root, "workspace.blood");
  const members = new Map<string, string>();
  if (existsSync(wsPath)) {
    const wsText = readFileSync(wsPath, "utf8");
    for (const m of wsText.matchAll(/"([^"]+)"/g)) {
      const dir = m[1]!;
      const pkgFile = join(root, dir, "package.blood");
      if (!existsSync(pkgFile)) continue;
      const nameMatch = /name:\s*"([^"]+)"/.exec(readFileSync(pkgFile, "utf8"));
      if (nameMatch) members.set(nameMatch[1]!, dir);
    }
  }
  const seen = new Set<string>(), queue = [normalize(entryPkg)];
  while (queue.length) {
    const rel = queue.pop()!;
    if (seen.has(rel)) continue;
    seen.add(rel);
    const pkgFile = join(root, rel, "package.blood");
    if (!existsSync(pkgFile)) continue;
    const text = readFileSync(pkgFile, "utf8");
    // Strip test_deps block so test-only dependencies don't pull extra packages into the build key.
    const body = text.replace(/test_deps:\s*\[[\s\S]*?\]/g, "");
    for (const m of body.matchAll(/Dep\s*\{([^}]+)\}/g)) {
      const dep = m[1]!;
      const pathMatch = /path:\s*"([^"]+)"/.exec(dep);
      if (pathMatch) {
        const target = normalize(relative(root, resolve(root, rel, pathMatch[1]!))).replaceAll("\\", "/");
        if (!seen.has(target)) queue.push(target);
      } else if (!/source:\s*\.Blood\b/.test(dep)) {
        const nameMatch = /name:\s*"([^"]+)"/.exec(dep);
        const memberDir = nameMatch ? members.get(nameMatch[1]!) : undefined;
        if (memberDir && !seen.has(memberDir)) queue.push(memberDir);
      }
    }
  }
  return [...seen].sort();
}

function pruneLru(dir: string, keep: number, pattern: RegExp) {
  try {
    const entries = readdirSync(dir)
      .filter((f) => pattern.test(f))
      .map((f) => ({ f, mtime: statSync(join(dir, f)).mtimeMs }))
      .sort((a, b) => b.mtime - a.mtime);
    for (const e of entries.slice(keep)) rmSync(join(dir, e.f), { force: true });
  } catch { /* best-effort */ }
}

type BuildInfo = {
  binary: string;
  coreHash: string;
  familyFiles: Map<string, { hash: string; text: string; prefixes: string[]; deps: Set<string> }>;
};

const bloodBin = [join(homedir(), ".blood/bin/blood"), Bun.which("blood")].find((f) => f && existsSync(f));
const bloodVersion = (() => {
  if (!bloodBin) return "";
  const r = spawnSync(bloodBin, ["--version"], { encoding: "utf8" });
  return r.status === 0 ? r.stdout.trim() : "";
})();

function stripCommentsAndStrings(src: string): string {
  return src
    .replace(/\/\/[^\n]*/g, "")
    .replace(/\/\*[\s\S]*?\*\//g, "")
    .replace(/"(?:\\.|[^"\\])*"/g, '""');
}

function cachedJarSig(jar: string): string {
  const st = statSync(jar);
  const stampFile = join(CACHE_ROOT, "jar-sig.json");
  try {
    const saved = JSON.parse(readFileSync(stampFile, "utf8")) as { jar: string; size: number; mtimeMs: number; sig: string };
    if (saved.jar === jar && saved.size === st.size && saved.mtimeMs === st.mtimeMs && saved.sig) return saved.sig;
  } catch { /* miss or corrupt */ }
  const sig = sha(readFileSync(jar));
  try {
    mkdirSync(CACHE_ROOT, { recursive: true });
    const tmp = `${stampFile}.${process.pid}.tmp`;
    writeFileSync(tmp, JSON.stringify({ jar, size: st.size, mtimeMs: st.mtimeMs, sig }));
    renameSync(tmp, stampFile);
  } catch { /* best-effort */ }
  return sig;
}

/** Build a static dependency + route-prefix map across `answer/families/*.blood` so editing one family observer only invalidates affected families. */
export function analyzeFamilyFiles(dir: string): BuildInfo["familyFiles"] {
  const names = readdirSync(dir).filter((f) => f.endsWith(".blood")).sort();
  const files: BuildInfo["familyFiles"] = new Map();
  const cleanByFile = new Map<string, string>();
  const exportsByFile = new Map<string, { fns: Set<string>; methods: Set<string>; types: Set<string> }>();
  for (const file of names) {
    const text = readFileSync(join(dir, file), "utf8");
    const routeName = `route_${file.slice(0, -6)}`;
    // Any `thing.starts_with("...")`, `thing == "..."`, or `let v = thing.split("/")[0]` dispatch literal indicates which recorded kinds it can answer.
    const prefixes = new Set<string>();
    for (const m of text.matchAll(/thing\.starts_with\("([^"]+)"\)/g)) prefixes.add(m[1]!);
    for (const m of text.matchAll(/thing\s*(?:==|!=)\s*"([^"]+)"/g)) prefixes.add(m[1]!);
    for (const m of text.matchAll(/let\s+([A-Za-z_][A-Za-z0-9_]*)\s*=\s*thing\.split\("\/"\)\[0u?6?4?\]/g)) {
      const v = m[1]!;
      for (const cmp of text.matchAll(new RegExp(`\\b${v}\\s*(?:==|!=)\\s*"([^"]+)"`, "g"))) {
        const p = cmp[1]!;
        prefixes.add(p.endsWith("/") ? p : `${p}/`);
      }
      for (const mm of text.matchAll(new RegExp(`match\\s+${v}\\s*\\{([\\s\\S]*?)\\}`, "g"))) {
        for (const lit of mm[1]!.matchAll(/"([^"]+)"/g)) {
          const p = lit[1]!;
          prefixes.add(p.endsWith("/") ? p : `${p}/`);
        }
      }
    }
    cleanByFile.set(file, stripCommentsAndStrings(text));
    files.set(file, { hash: sha(text), text, prefixes: [...prefixes].sort(), deps: new Set([file]) });
    // Non-`priv` declarations (other than `Asking.route_<name>`) may be called by sibling family files.
    const fns = new Set<string>(), methods = new Set<string>(), types = new Set<string>();
    for (const m of text.matchAll(/^(?:pub\s+)?fn\s+(?:([A-Za-z0-9_]+)\.)?([A-Za-z_][A-Za-z0-9_]*)/gm)) {
      const [, recv, sym] = m;
      if (sym === routeName) continue;
      if (recv) methods.add(sym!);
      else fns.add(sym!);
    }
    for (const m of text.matchAll(/^(?:pub\s+)?(?:struct|enum|const)\s+([A-Za-z_][A-Za-z0-9_]*)/gm)) {
      types.add(m[1]!);
    }
    exportsByFile.set(file, { fns, methods, types });
  }
  // Direct cross-file dependencies between family files (comments/strings stripped; free fns vs methods vs types matched precisely).
  for (const [file, info] of files) {
    const clean = cleanByFile.get(file)!;
    for (const [other, ex] of exportsByFile) {
      if (other === file) continue;
      let hit = false;
      for (const sym of ex.fns) {
        if (new RegExp(`(?<![.\\w])${sym}\\s*\\(`).test(clean)) { hit = true; break; }
      }
      if (!hit) for (const sym of ex.methods) {
        if (new RegExp(`\\.${sym}\\s*\\(`).test(clean)) { hit = true; break; }
      }
      if (!hit) for (const sym of ex.types) {
        if (new RegExp(`\\b${sym}\\b`).test(clean)) { hit = true; break; }
      }
      if (hit) info.deps.add(other);
    }
  }
  // Transitive closure.
  let changed = true;
  while (changed) {
    changed = false;
    for (const info of files.values()) {
      for (const dep of [...info.deps]) {
        for (const t of files.get(dep)?.deps ?? []) {
          if (!info.deps.has(t)) { info.deps.add(t); changed = true; }
        }
      }
    }
  }
  return files;
}

// Blood can supersede a running build in the same store. Reserve only the mutable
// source copy and compiler store. SQLite releases this reservation even after a crash.
async function withReservation(file: string, work: () => Promise<void>) {
  const reservation = new Database(file);
  try {
    reservation.exec("PRAGMA busy_timeout=300000; BEGIN IMMEDIATE");
    await work();
  } finally {
    reservation.close();
  }
}

export async function publishOnce(work: string, binary: string, compile: () => Promise<void>) {
  if (existsSync(binary)) return;
  await withReservation(join(work, "build.sqlite"), async () => {
    if (!existsSync(binary)) await compile();
  });
}

/** The answering program over these sources, built in a shared content-addressed cache scoped to `blood-server/app`'s dependencies. */
async function build(): Promise<BuildInfo> {
  const pkgDirs = reachablePackages(ROOT, "blood-server/app");
  const isBuildFile = (f: string) => /\.(blood|c|h|lock)$/.test(f) && !/_tests?\.blood$/.test(f);
  const listed = (cwd: string, paths: string[]) => spawnSync("git", ["ls-files", "-co", "--exclude-standard", "-z", "--", ...paths], { cwd, encoding: "utf8", maxBuffer: 1 << 28 }).stdout
    .split("\0").filter((f) => f && isBuildFile(f) && existsSync(join(cwd, f)));
  const serverFiles = listed(ROOT, [...pkgDirs, "workspace.blood", "package.lock"]);
  const sources = new Map(serverFiles.map((f) => [f, readFileSync(join(ROOT, f))]));
  // Scope the build copy's workspace.blood to reachable packages so unrelated members don't need to exist or invalidate builds.
  const wsRaw = sources.get("workspace.blood")?.toString("utf8");
  if (wsRaw) {
    const memberBlock = pkgDirs.map((d) => `        "${d}",`).join("\n");
    sources.set("workspace.blood", Buffer.from(wsRaw.replace(/members:\s*\[[\s\S]*?\]/, `members: [\n${memberBlock}\n    ]`)));
  }
  // main.blood is the program; every other file answers for some families.
  for (const f of readdirSync(join(HERE, "answer"))) if (f.endsWith(".blood")) sources.set(f === "main.blood" ? "blood-server/app/main.blood" : `blood-server/mc-proto/asked_${f}`, readFileSync(join(HERE, "answer", f)));
  // Core hash covers compiler version + all reachable server packages + shared answer/*.blood (independent of individual answer/families/*.blood).
  const coreHash = sha(bloodVersion, "\0", ...[...sources].sort((a, b) => (a[0] < b[0] ? -1 : 1)).flatMap(([f, text]) => [f, "\0", text]));
  // Blood collects files but cannot enumerate their functions. Assemble the dispatcher in the scorer's build copy.
  const famDir = join(HERE, "answer/families");
  const familyFiles = analyzeFamilyFiles(famDir);
  const calls: string[] = [];
  for (const file of [...familyFiles.keys()].sort()) {
    const name = file.slice(0, -6);
    sources.set(`blood-server/mc-proto/asked_family_${file}`, readFileSync(join(famDir, file)));
    calls.push(`    if a.route_${name}(mut host, mut slots, jar, mut out, thing) { return true }`);
  }
  sources.set("blood-server/mc-proto/asked_dispatch.blood", Buffer.from(`namespace mc_proto

fn Asking.dispatch(mut a: Asking, mut host: WorldHost, mut slots: Vec<SessionSlot>, jar: str, mut out: std.bytes.Bytes, thing: str) -> bool needs { std.sys.Fs, std.sys.Stdio, std.sys.Clock, jvm.AotBridgeC, jvm.HostLibs } {
${calls.join("\n")}
    false
}
`));
  const blood = bloodBin;
  if (!blood) throw new Error("no blood compiler in ~/.blood/bin or on PATH");
  const key = sha(bloodVersion, "\0", ...[...sources].sort((a, b) => (a[0] < b[0] ? -1 : 1)).flatMap(([f, text]) => [f, "\0", text]));
  mkdirSync(BIN_DIR, { recursive: true });
  const binary = join(BIN_DIR, key);
  if (existsSync(binary)) {
    if (onlyCheck) return { binary, coreHash, familyFiles };
    try { const now = new Date(); utimesSync(binary, now, now); } catch { /* ignore */ }
    return { binary, coreHash, familyFiles };
  }
  mkdirSync(COMPILER, { recursive: true });
  await publishOnce(COMPILER, binary, async () => {
    const src = join(COMPILER, "src");
    mkdirSync(src, { recursive: true });
    if (!existsSync(join(src, ".git"))) spawnSync("git", ["init", "-q", src]);
    for (const f of listed(src, ["blood-*", "workspace.blood", "package.lock"])) if (!sources.has(f)) rmSync(join(src, f));
    for (const [f, text] of sources) {
      const at = join(src, f);
      if (existsSync(at) && readFileSync(at).equals(text)) continue;
      mkdirSync(dirname(at), { recursive: true });
      writeFileSync(at, text);
    }
    const pkgStampFile = join(src, ".pkg-fetched");
    const pkgStamp = sha(sources.get("package.lock") ?? "", "\0", sources.get("workspace.blood") ?? "");
    if (!existsSync(pkgStampFile) || readFileSync(pkgStampFile, "utf8") !== pkgStamp) {
      const fetched = await run([blood, "pkg", "fetch"], src, 120_000);
      if (fetched.code !== 0) throw new Error(`the server's Blood packages do not arrive:\n${fetched.text.slice(-2000)}`);
      writeFileSync(pkgStampFile, pkgStamp);
    }
    const app = join(src, "blood-server/app");
    if (onlyCheck) {
      const r = await run([blood, "--db", join(COMPILER, "db"), "check"], app, 120_000);
      if (r.code !== 0) throw new Error(`the answering program does not compile over this server (${r.code ?? "out of time"}). truth-pack/server-numbers/answer/ calls something in blood-server/mc-proto by the name or with the arguments it says. Keep that name, or give the new argument a default, and the scorer can follow in its own pull request\n${r.text.slice(-4000)}`);
      return;
    }
    const part = `${binary}.${process.pid}.part`, r = await run([blood, "--db", join(COMPILER, "db"), "build", "mchyper_blood.main", "--dev", "--opt", "1", "-o", part], app, 290_000);
    if (r.code !== 0 || !existsSync(part)) throw new Error(`the server does not build with the answering program (${r.code ?? "out of time"}):\n${r.text.slice(-4000)}`);
    renameSync(part, binary);
    pruneLru(BIN_DIR, 8, /^[0-9a-f]{20}$/);
  });
  return { binary, coreHash, familyFiles };
}

type Wrong = { scene: string; asked: string; vanilla: string; ours: string };
type Result = { right: number; wrong: number; first: Wrong[]; stirred?: boolean };

/** Vanilla's `AdvancementNode.children` is a `ReferenceOpenHashSet` keyed by identity hash, so sibling announcement order varies per JVM run; `/debug function` also stamps a wall-clock filename. */
function normalizeOutput(line: string): string {
  let out = line.replace(/debug-trace-\d{4}-\d{2}-\d{2}_\d{2}\.\d{2}\.\d{2}\.txt/g, "debug-trace-TIME.txt");
  if (!out.includes("says:chat.type.advancement.")) return out;
  return out.replace(/(^| )heard=([^ ]+)/g, (_m, lead: string, body: string) => {
    const parts = body.split("+"), kept: string[] = [];
    for (let i = 0; i < parts.length; ) {
      if (!parts[i]!.startsWith("says:chat.type.advancement.")) { kept.push(parts[i++]!); continue; }
      const run: string[] = [];
      while (i < parts.length && parts[i]!.startsWith("says:chat.type.advancement.")) run.push(parts[i++]!);
      run.sort();
      kept.push(...run);
    }
    return `${lead}heard=${kept.join("+")}`;
  });
}

/** Whether vanilla's answer shows that it did something. None at all does not, nor that a goal or a behaviour `ran=never`: one that is empty answers so too. As compare.blood has it. */
export const showsSomething = (answer: string | undefined) => !!answer && !/(?:^| )ran=never(?= |$)/.test(answer);

/** Whether ours is vanilla's answer. What vanilla itself said otherwise each time it was asked is written `name=?`, and is not compared. */
function same(ours: string | undefined, vanilla: string): boolean {
  if (ours === vanilla) return true;
  if (ours === undefined || ours === "?") return false;
  if (normalizeOutput(ours) === normalizeOutput(vanilla)) return true;
  const loose = [...vanilla.matchAll(/(?:^| )([^ =]+)=\?(?= |$)/g)].map((m) => m[1]!);
  if (!loose.length) return false;
  const rest = (line: string) => normalizeOutput(line.split(" ").filter((w) => !loose.some((k) => w.startsWith(`${k}=`))).join(" ").replace(/^nothing$/, ""));
  return rest(ours) === rest(vanilla);
}

/** Per-family content key: server core + only the `answer/families/*.blood` files that can handle this family's question kinds. */
export function familyCacheKey(info: BuildInfo, family: string, askedText: string, askedGz: Buffer, saidGz: Buffer, jarSig: string): string {
  const kinds = new Set<string>();
  for (const line of askedText.split("\n")) {
    if (line[0] !== "Q") continue;
    const end = line.indexOf(" ", 2), qAsked = line.slice(2, end < 0 ? undefined : end);
    for (const thing of qAsked.split(/\+(?=[\w-]+\/)/)) {
      const slash = thing.indexOf("/");
      kinds.add(slash >= 0 ? thing.slice(0, slash + 1) : thing);
    }
  }
  const relevant = new Set<string>();
  for (const [file, meta] of info.familyFiles) {
    // A dynamic route can answer any family. Its helpers can affect all those answers too.
    if (!meta.prefixes.length || meta.prefixes.some((p) => { for (const k of kinds) if (k.startsWith(p) || p.startsWith(k)) return true; return false; })) {
      for (const dep of meta.deps) relevant.add(dep);
    }
  }
  const famHashes = [...relevant].sort().flatMap((f) => [f, "\0", info.familyFiles.get(f)!.hash, "\0"]);
  return sha(comparer, compareKey, "\0", info.coreHash, "\0", ...famHashes, family, "\0", askedGz, "\0", saidGz, "\0", jarSig);
}

const compareDir = join(HERE, "compare");
const compareSources = ["package.blood", "main.blood", "compare.blood"].map(name => ({ name, data: readFileSync(join(compareDir, name)) }));
const compareKey = sha(bloodVersion, "\0", ...compareSources.flatMap(s => [s.name, "\0", s.data]));
// A stand-alone judge. The program answering questions never sees vanilla's answers.
export async function buildJudge() {
  const work = join(CACHE_ROOT, "judge"), binary = join(work, compareKey);
  mkdirSync(work, { recursive: true });
  await publishOnce(work, binary, async () => {
    for (const { name, data } of compareSources) writeFileSync(join(work, name), data);
    const part = binary + "." + process.pid + ".part";
    const blood = bloodBin;
    if (!blood) throw new Error("no Blood compiler for the answer comparer");
    const r = await run([blood, "build", "--release", "-o", part], work, 120_000);
    if (r.code !== 0) throw new Error("cannot build answer comparer: " + r.text.slice(-2000));
    renameSync(part, binary);
  });
  return binary;
}

export function compared(data: string, qs: Buffer, expected: Buffer, actual: Buffer) {
  const local = new Map<string, Result>(), labels: Result[][] = [];
  if (!data.endsWith("\n") || (data !== "\n" && !data.includes("\n\n"))) throw new Error("incomplete comparison");
  const [counts, wrong] = data.split("\n\n");
  for (const row of counts!.split("\n")) {
    if (!row) continue;
    const end = row.indexOf(" ", 2), right = Number(row.slice(2, end));
    const things = row.slice(end + 1).replaceAll("~", " ").split(/\+(?=[\w-]+\/)/);
    labels.push(things.map(thing => {
      let t = local.get(thing);
      if (!t) local.set(thing, (t = { right: 0, wrong: 0, first: [] }));
      if (row[0] === "1") t.stirred = true;
      t.right += right;
      return t;
    }));
  }
  for (const row of (wrong ?? "").split("\n")) {
    if (!row) continue;
    const [id, s, se, q, qe, a, ae, b, be] = row.split(" ").map(Number);
    const vanilla = expected.toString("utf8", a, ae), ours = actual.toString("utf8", b, be);
    const ok = same(ours, vanilla);
    for (const t of labels[id!]!) {
      if (ok) t.right++;
      else if (++t.wrong <= 200) t.first.push({ scene: qs.toString("utf8", s, se), asked: qs.toString("utf8", q, qe), vanilla, ours });
    }
  }
  return [...local.entries()];
}

/** One family: vanilla's answers beside ours, by the thing asked about. A server that stops half way gets the rest wrong. */
async function judge(startJudge: () => void, info: BuildInfo, jar: string, jarSig: string, family: string, out: Map<string, Result>, cachedQuestions?: { askedGz: Buffer; questions: Buffer; askedText: string }) {
  const askedGz = cachedQuestions?.askedGz ?? readFileSync(join(RECORDED, `${family}.asked.gz`)), saidGz = readFileSync(join(RECORDED, `${family}.said.gz`));
  const questions = cachedQuestions?.questions ?? gunzipSync(askedGz), askedText = cachedQuestions?.askedText ?? questions.toString();
  const cacheKey = familyCacheKey(info, family, askedText, askedGz, saidGz, jarSig);
  const cacheFile = join(SCORE_DIR, `${cacheKey}.json`);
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
      const { entries, digest } = JSON.parse(readFileSync(cacheFile, "utf8"));
      if (digest !== sha(cacheKey, JSON.stringify(entries))) throw new Error("invalid family cache");
      merge(entries);
      return;
    } catch { /* corrupt cache entry; recompute */ }
  }
  startJudge();
  const asked = join(WORK, `${family}.${process.pid}.asked`), said = asked + ".ours";
  const expected = asked + ".vanilla", report = asked + ".report";
  const files = [asked, expected, said, report];
  const clean = () => { for (const f of files) rmSync(f, { force: true }); };
  clean();
  try {
    writeFileSync(asked, questions);
    const r = await run([info.binary, jar, asked, said], WORK, 120_000);
    const vanilla = gunzipSync(saidGz);
    if (r.code !== 0 || !existsSync(said)) {
      console.error(`${family}: our server gave no answers (${r.code ?? "out of time"}) ${r.text.slice(-400)}`);
      merge(partial(askedText, vanilla, said));
      clean();
      return;
    }
    writeFileSync(expected, vanilla);
    return { files, clean, finish() {
      if (!existsSync(report)) {
        // Incomplete answer file. Preserve the missing-answer diagnostics, never cache it.
        merge(partial(askedText, vanilla, said));
        return;
      }
      const entries = compared(readFileSync(report, "utf8"), questions, vanilla, readFileSync(said));
      merge(entries);
      if (!process.env.NUMBERS_NO_CACHE) {
        mkdirSync(SCORE_DIR, { recursive: true });
        const tmp = `${cacheFile}.${process.pid}.tmp`;
        writeFileSync(tmp, JSON.stringify({ entries, digest: sha(cacheKey, JSON.stringify(entries)) }));
        renameSync(tmp, cacheFile);
      }
    }};
  } catch (e) { clean(); throw e; }
}

function partial(askedText: string, reference: Buffer, said: string) {
  const vanilla = reference.toString().split("\n");
  const ours = existsSync(said) ? readFileSync(said, "utf8").split("\n") : [];
  const local = new Map<string, Result>();
  let scene = "", n = 0;
  for (const line of askedText.split("\n")) {
    if (line[0] === "S") scene = line.slice(2);
    if (line[0] !== "Q") continue;
    const end = line.indexOf(" ", 2), qAsked = line.slice(2, end < 0 ? undefined : end).replaceAll("~", " "); // a space of a name is written so
    // One question may run several things on the list, with `+` between them; a brew has a `+` of its own.
    for (const thing of qAsked.split(/\+(?=[\w-]+\/)/)) {
      let t = local.get(thing);
      if (!t) local.set(thing, (t = { right: 0, wrong: 0, first: [] }));
      if (showsSomething(vanilla[n]!)) t.stirred = true;
      if (same(ours[n], vanilla[n]!)) t.right++;
      else if (++t.wrong <= 200) t.first.push({ scene, asked: end < 0 ? "" : line.slice(end + 1), vanilla: vanilla[n]!, ours: ours[n] ?? "no answer" });
    }
    n++;
  }
  return [...local.entries()];
}

/** An answer's words by their names, `Motion.1=-0.07` under `Motion`. */
function words(line: string): Map<string, string[]> {
  const by = new Map<string, string[]>();
  for (const w of line.split(" ").filter(Boolean)) { const name = w.split("=")[0]!.replace(/[.\d-]+$/, ""); by.set(name, [...(by.get(name) ?? []), w]); }
  return by;
}
/** What in two answers is not the same, by its name, and both sides of it. */
export function apart(vanilla: string, ours: string): { what: string; vanilla: string; ours: string } {
  const v = words(vanilla), o = words(ours), names = [...new Set([...v.keys(), ...o.keys()])].filter((k) => !v.get(k)?.some((w) => w.endsWith("=?")) && v.get(k)?.join(" ") !== o.get(k)?.join(" ")), of = (m: Map<string, string[]>) => names.flatMap((k) => m.get(k) ?? []).join(" ") || "nothing";
  return { what: names.sort().join(" and ") || "its order", vanilla: of(v), ours: of(o) };
}
/** Many things that go wrong in the same words usually have one cause: those most share come first, each with one question to look at. */
export function byCause(wrong: [string, Result][]): string {
  const groups = new Map<string, { things: string[]; first: Wrong; told: ReturnType<typeof apart> }>();
  for (const [thing, { first }] of wrong) {
    const w = first[0], told = w ? apart(w.vanilla, w.ours) : { what: "no answer", vanilla: "", ours: "" }, g = groups.get(told.what);
    if (g) g.things.push(thing); else groups.set(told.what, { things: [thing], first: w ?? { scene: "", asked: "", vanilla: "", ours: "" }, told });
  }
  const cut = (t: string, n = 200) => (t.length > n ? `${t.slice(0, n)}...` : t), all = [...groups.values()].sort((a, b) => b.things.length - a.things.length);
  return all.slice(0, 12).map((g) => `\n${g.things.length} ${g.things.length === 1 ? "thing differs" : "things differ"} in ${cut(g.told.what, 90)}: ${g.things.slice(0, 6).join(", ")}${g.things.length > 6 ? ", ..." : ""}\n  asked   ${cut(g.first.asked)}\n  vanilla ${cut(g.told.vanilla)}\n  ours    ${cut(g.told.ours)}`).join("\n")
    + (all.length > 12 ? `\n\nand ${all.slice(12).reduce((n, g) => n + g.things.length, 0)} more in ${all.length - 12} other ways` : "");
}

async function main() {
  if (onlyCheck) { await build(); console.log("the answering program compiles over this server"); return; }
  mkdirSync(WORK, { recursive: true });
  const from = performance.now(), [info, stock] = await Promise.all([build(), stockFolder()]), jar = join(stock, "versions/1.21.1/server-1.21.1.jar"), built = performance.now();
  const out = new Map<string, Result>();
  const allFamilies = readdirSync(RECORDED).filter((f) => f.endsWith(".asked.gz")).map((f) => f.slice(0, -9));
  const filtered = !json && (onlyList.length > 0 || wanted.length > 0);
  const preloaded = new Map<string, { askedGz: Buffer; questions: Buffer; askedText: string }>();
  const families = !filtered ? allFamilies : allFamilies.filter((f) => {
    if (onlyList.length > 0 && onlyList.some((o) => f === o || f.startsWith(o) || o.startsWith(f))) return true;
    const askedGz = readFileSync(join(RECORDED, `${f}.asked.gz`));
    const questions = gunzipSync(askedGz);
    const text = questions.toString();
    const hit = (onlyList.length > 0 && onlyList.some((o) => text.includes(`Q ${o}/`) || text.includes(`Q ${o}-`)))
      || (wanted.length > 0 && wanted.some((w) => text.includes(w)));
    if (hit) preloaded.set(f, { askedGz, questions, askedText: text });
    return hit;
  });
  const jarSig = cachedJarSig(jar);
  // Launch all the families in parallel once. A second full score can then read
  // each result by its normal content key. Filtered runs stay independent.
  const compare = async () => {
    // Start the independent judge on the first miss, while the server runs.
    let ready: Promise<string> | undefined;
    const startJudge = () => {
      if (!ready) {
        ready = buildJudge();
        void ready.catch(() => {}); // awaited below after the workers settle
      }
    };
    const pending = await Promise.allSettled(families.map(f => judge(startJudge, info, jar, jarSig, f, out, preloaded.get(f))));
    const batches = pending.flatMap(r => r.status === "fulfilled" && r.value ? [r.value] : []);
    try {
      for (const result of pending) if (result.status === "rejected") throw result.reason;
      if (!batches.length) return;
      const binary = await ready!;
      const r = await run([binary, ...batches.flatMap(b => b.files.map(f => basename(f)))], WORK, 120_000);
      if (r.code !== 0) throw new Error("answer comparison failed: " + r.text.slice(-2000));
      for (const b of batches) b.finish();
    } finally {
      for (const b of batches) b.clean();
    }
  };
  if (filtered || process.env.NUMBERS_NO_CACHE) await compare();
  else await withReservation(join(WORK, "full-score.sqlite"), compare);
  // What vanilla never did anything about proves nothing, however right we are: it stays among what was asked, and counts as not right.
  const proves = (r: Result) => r.wrong === 0 && r.stirred === true;
  const list = things(), names = new Set(list.map((t) => `${t.kind}/${t.name}`));
  for (const t of out.keys()) if (!names.has(t)) throw new Error(`${t} was asked about and is not on the list`);
  const features = Object.fromEntries([...out].map(([t, r]) => [t, proves(r)]));
  const matched = Object.values(features).filter(Boolean).length;
  if (json) {
    // As the queue reads a score: how much of each kind, the whole list counted, and each thing asked about.
    const families: Record<string, { matched: number; total: number }> = {};
    for (const t of list) { const f = (families[t.kind] ??= { matched: 0, total: 0 }); f.total++; f.matched += Number(features[`${t.kind}/${t.name}`] === true); }
    return console.log(JSON.stringify({ product: PRODUCT, matched, total: list.length, asked: out.size, families, features: Object.entries(features).map(([id, pass]) => ({ id, pass, ...(out.get(id)!.stirred ? {} : { idle: true }) })) }));
  }

  const shown = [...out].filter(([t, r]) => r.wrong && (wanted.length ? wanted.some((w) => t.includes(w)) : diff && onlyList.length > 0 && onlyList.some((o) => t.startsWith(`${o}/`) || t.startsWith(`${o}-`) || t.includes(o))));
  for (const [t, r] of shown.slice(0, limit)) {
    console.log(`\n${t}: ${r.right} of ${r.right + r.wrong} answers right`);
    for (const w of r.first.slice(0, shown.length > 3 ? 2 : 8)) console.log(`  asked   ${w.asked}   in ${w.scene}\n  vanilla ${w.vanilla || "nothing"}\n  ours    ${w.ours || "nothing"}`);
  }
  if (!wanted.length) {
    const kinds = new Map<string, { all: number; asked: number; right: number }>();
    for (const t of list) {
      const k = kinds.get(t.kind) ?? { all: 0, asked: 0, right: 0 }, r = out.get(`${t.kind}/${t.name}`);
      kinds.set(t.kind, k);
      k.all++;
      if (r) { k.asked++; if (proves(r)) k.right++; }
    }
    const whole = [...kinds].filter(([, k]) => k.asked && k.right === k.all);
    console.log(`${whole.length} kinds are right from end to end, ${whole.reduce((n, [, k]) => n + k.all, 0)} things; the others:`);
    for (const [kind, k] of kinds) if (k.asked && k.right !== k.all) console.log(`${kind.padEnd(28)} ${String(k.right).padStart(5)} right of ${String(k.asked).padStart(5)} asked of ${String(k.all).padStart(5)}`);
  }
  // What the last run in this checkout had otherwise is what the change between touched.
  if (!filtered) {
    const last = join(WORK, "last.json"), before: Record<string, boolean> = existsSync(last) ? JSON.parse(readFileSync(last, "utf8")) : {};
    const gained = [...out.keys()].filter((t) => features[t] && before[t] === false), lost = [...out.keys()].filter((t) => !features[t] && before[t]);
    if (gained.length) console.log(`\nright since the last run: ${gained.length}: ${gained.slice(0, 30).join(", ")}`);
    const now = lost.length ? new Set(lost) : null, wrong = [...out].filter(([t, r]) => r.wrong && (!now || now.has(t)));
    if (now) console.log(`\nWRONG since the last run: ${lost.length}, by what is wrong with them:`);
    else if (wrong.length) console.log(`\nstill wrong: ${wrong.length}, by what is wrong with them:`);
    if (wrong.length) console.log(byCause(wrong));
    const tmp = `${last}.${process.pid}.tmp`;
    writeFileSync(tmp, JSON.stringify(features));
    renameSync(tmp, last);
  }
  let answers = 0, right = 0;
  for (const r of out.values()) { answers += r.right + r.wrong; right += r.right; }
  console.log(`\n${matched} of ${list.length} things match vanilla's own code; ${out.size} have been asked about, ${right} of ${answers} answers right  (built in ${((built - from) / 1000).toFixed(1)} s, asked in ${((performance.now() - built) / 1000).toFixed(1)} s)`);
}
if (import.meta.main) main().catch((e) => { if (json) console.log(JSON.stringify({ product: PRODUCT, finished: false, error: String(e.message ?? e).slice(0, 2000) })); else console.error(String(e.message ?? e)); process.exit(1); });
