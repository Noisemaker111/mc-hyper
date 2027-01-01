#!/usr/bin/env bun
/**
 * How much of what the 1.21.1 client does ours does too, by what Mojang's own code answered (README.md).
 *
 *   bun truth-pack/client-numbers/score.ts                      # everything, by kind, and what changed since the last run here
 *   bun truth-pack/client-numbers/score.ts --family sky,clouds  # a few families, with each difference by its cause
 *   bun truth-pack/client-numbers/score.ts --kind "fog rule"    # one kind of the list: what is not proven, and why
 *   --out <folder>      writes score.json, marks.tsv (every entry) and checks.txt.gz (every check that passes)
 *   --against <folder>  such a folder of trunk's: says what was won and lost, and ends with 1 when something was lost
 *   --scorer            only prints which scorer this is: two scores compare when it is the same
 *   --client <folder>   another client than blood-client, for trying what a broken one scores
 */
import { spawnSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import zlib from "node:zlib";
import { addAnswerer, answererHash, NUMBER_FAMILIES, scoreAllNumbers } from "./index";
import { mark, things, totals, type Feature, type Marked } from "./list/list";
import { BRIDGES, used } from "./live";
import type { Report } from "./report";

const ROOT = path.join(import.meta.dir, "../.."), CACHE = path.join(os.homedir(), ".cache", "mc-hyper", "client-numbers");
const JAR_SHA1 = "30c73b1c5da787909b2f73340419fdf13b9def88";

/** The client's own jar, whose models, pictures and words both sides read. Fetched once from Mojang; never in Git. */
async function clientJar(): Promise<string> {
  const at = path.join(process.env.MC_GAME ?? path.join(os.homedir(), ".mmt/game/1.21.1"), "client.jar");
  const right = (b: Buffer) => crypto.createHash("sha1").update(b).digest("hex") === JAR_SHA1;
  if (fs.existsSync(at) && right(fs.readFileSync(at))) return at;
  const got = Buffer.from(await (await fetch(`https://piston-data.mojang.com/v1/objects/${JAR_SHA1}/client.jar`)).arrayBuffer());
  if (!right(got)) throw new Error("Mojang's client.jar did not arrive whole");
  fs.mkdirSync(path.dirname(at), { recursive: true });
  fs.writeFileSync(`${at}.${process.pid}`, got); fs.renameSync(`${at}.${process.pid}`, at);
  return at;
}

const LEFT = new Set([".blood", "target", "build", ".git"]);
const sources = (dir: string, under = ""): string[] => fs.readdirSync(path.join(dir, under), { withFileTypes: true }).filter((e) => !LEFT.has(e.name)).sort((a, b) => a.name.localeCompare(b.name))
  .flatMap((e) => (e.isDirectory() ? sources(dir, path.join(under, e.name)) : /\.(blood|c|h|wgsl|lock)$/.test(e.name) ? [path.join(under, e.name)] : []));

/** One build at a time in each folder: two at once would spoil each other's store. A run that died holds nothing. */
function turn(file: string): () => void {
  for (let told = false; ; Bun.sleepSync(200)) {
    try { fs.writeFileSync(file, String(process.pid), { flag: "wx" }); return () => fs.rmSync(file, { force: true }); } catch {}
    let owner = 0;
    try { owner = Number(fs.readFileSync(file, "utf8")); } catch { continue; }
    let alive = owner > 0;
    try { process.kill(owner, 0); } catch (e: any) { alive = e?.code === "EPERM"; }
    if (owner && !alive) fs.rmSync(file, { force: true });
    else if (!told) { console.error("another build of the client is running; waiting for it"); told = true; }
  }
}

/** The client with the answering program in it, built from its sources: only what changed is compiled again. */
function build(client: string): string {
  const files = sources(client), h = crypto.createHash("sha256").update(answererHash());
  for (const f of files) h.update(f).update("\0").update(fs.readFileSync(path.join(client, f))).update("\0");
  const exe = path.join(CACHE, "bins", h.digest("hex").slice(0, 20));
  if (fs.existsSync(exe)) return exe;
  // One copy for every checkout: a new branch's folder starts from what the last one compiled, in seconds, not from nothing.
  const work = path.join(CACHE, "work", "client");
  fs.mkdirSync(work, { recursive: true }); fs.mkdirSync(path.dirname(exe), { recursive: true });
  const done = turn(`${work}.pid`);
  try {
    if (fs.existsSync(exe)) return exe;
    const write = (to: string, body: Buffer) => { if (!fs.existsSync(to) || !fs.readFileSync(to).equals(body)) { fs.mkdirSync(path.dirname(to), { recursive: true }); fs.writeFileSync(to, body); } };
    // A file gone from the client goes from the copy as well; the answering program's are put there again below.
    for (const f of sources(work)) if (!files.includes(f)) fs.rmSync(path.join(work, f));
    for (const f of files) write(path.join(work, f), fs.readFileSync(path.join(client, f)));
    addAnswerer(work);
    const blood = (...sub: string[]) => spawnSync("blood", sub, { cwd: work, encoding: "utf8", timeout: 900_000, maxBuffer: 1 << 26, windowsHide: true });
    blood("pkg", "fetch");
    const t0 = Date.now(), r = blood("build", "voxel_client.main", "-o", `${exe}.${process.pid}`);
    if (r.status !== 0) throw new Error(`the client and the answering program do not build (${r.status === null ? "stopped after 15 minutes" : `exit ${r.status}`}). One that says a name is unknown or takes other arguments: truth-pack/client-numbers/answer/ calls it by that name. Keep the name, or give the new argument a default, and the scorer can follow later (README.md, Rules)\n${(r.stderr || r.stdout).slice(-3000)}`);
    fs.renameSync(`${exe}.${process.pid}`, exe);
    console.error(`built in ${((Date.now() - t0) / 1000).toFixed(0)} s`);
    const kept = fs.readdirSync(path.dirname(exe)).map((f) => path.join(path.dirname(exe), f)).sort((a, b) => fs.statSync(b).mtimeMs - fs.statSync(a).mtimeMs);
    for (const old of kept.slice(8)) fs.rmSync(old, { force: true });
    return exe;
  } finally { done(); }
}

/** Every check of these families, and for those that prove nothing however they came out, why. */
export function features(reports: Report[], client: string): Feature[] {
  const { functions, packets, registries, packKinds } = used(path.join(client, "client"), path.join(import.meta.dir, "answer"));
  const unread = (family: string, check: string) => {
    const kind = check.slice(0, check.lastIndexOf("/"));
    if (family === "registries" && !registries(kind)) return `kept, and nothing in the client looks up minecraft:${kind}`;
    if (family === "packs" && !packKinds(kind)) return `nothing in the client opens assets/minecraft/${kind}`;
  };
  return reports.flatMap((r) => {
    const idle = (functions.get(r.family.replaceAll("_", "-")) ?? []).filter((f) => !BRIDGES[f]);
    return [...r.checks].map(([check, wrong]) => ({ id: `${r.family}.${check}`, pass: wrong === 0, told: r.told.has(check),
      unused: packets.get(check.split(", ")[0]!) ?? unread(r.family, check) ?? (idle.length && r.family !== "sends" ? `nothing in the client calls ${idle.join(", ")}` : undefined) }));
  });
}

/** What can change a score without the client changing. */
function scorer(): string {
  const h = crypto.createHash("sha256");
  const under = (dir: string): string[] => fs.readdirSync(dir, { withFileTypes: true }).sort((a, b) => (a.name < b.name ? -1 : 1)).flatMap((e) => (e.isDirectory() ? under(path.join(dir, e.name)) : [path.join(dir, e.name)]));
  for (const f of under(import.meta.dir)) if (!/\.(md|java|sh|test\.ts)$/.test(f)) h.update(path.relative(import.meta.dir, f).replaceAll("\\", "/")).update("\0").update(fs.readFileSync(f)).update("\0");
  return h.digest("hex").slice(0, 16);
}

function write(out: string, marked: Marked[], all: Feature[]) {
  fs.mkdirSync(out, { recursive: true });
  const at = (f: string) => path.join(out, f);
  fs.writeFileSync(at("score.json"), `${JSON.stringify({ ...totals(marked), scorer: scorer(), checks: { matched: all.filter((f) => f.pass).length, total: all.length } }, null, 2)}\n`);
  fs.writeFileSync(at("marks.tsv"), `${marked.map((t) => `${t.state}\t${t.kind}\t${t.name}\t${t.where}\t${t.why}`).join("\n")}\n`);
  fs.writeFileSync(at("checks.txt.gz"), zlib.gzipSync(`${all.filter((f) => f.pass).map((f) => f.id).sort().join("\n")}\n`, { level: 9 }));
}

/** What trunk had right that is not right here, and the other way round. */
export function compare(before: string, marked: Marked[], all: Feature[]) {
  const was = fs.readFileSync(path.join(before, "marks.tsv"), "utf8").trimEnd().split("\n").map((l) => l.split("\t"));
  const now = new Map(marked.map((t) => [`${t.kind}\t${t.name}`, t])), proven = new Set(was.filter(([state]) => state === "proven").map(([, kind, name]) => `${kind}\t${name}`));
  const passed = new Set(zlib.gunzipSync(fs.readFileSync(path.join(before, "checks.txt.gz"))).toString().trimEnd().split("\n")), passes = new Set(all.filter((f) => f.pass).map((f) => f.id));
  const say = (k: string) => k.replace("\t", " ");
  return {
    lost: [...proven].filter((k) => now.get(k)?.state !== "proven").map((k) => `${say(k)}: ${now.get(k)?.state ?? "gone from the list"}${now.get(k)?.why ? `, ${now.get(k)!.why}` : ""}`),
    won: marked.filter((t) => t.state === "proven" && !proven.has(`${t.kind}\t${t.name}`)).map((t) => `${t.kind} ${t.name}`),
    lostChecks: [...passed].filter((id) => !passes.has(id)), wonChecks: [...passes].filter((id) => !passed.has(id)),
  };
}

if (import.meta.main) {
  if (process.argv[2] === "--scorer") { console.log(scorer()); process.exit(0); }
  const args = process.argv.slice(2), flag = (n: string) => { const i = args.indexOf(n); return i < 0 ? undefined : args.splice(i, 2)[1]; };
  const only = flag("--family")?.split(","), kind = flag("--kind"), out = flag("--out"), against = flag("--against"), client = path.resolve(flag("--client") ?? path.join(ROOT, "blood-client"));
  if (args.length) { console.error(`unknown: ${args.join(" ")}`); process.exit(2); }
  for (const f of only ?? []) if (!NUMBER_FAMILIES.includes(f)) { console.error(`no family ${f}. There are ${NUMBER_FAMILIES.join(", ")}`); process.exit(2); }
  const t0 = Date.now(), reports = await scoreAllNumbers(build(client), await clientJar(), only ?? NUMBER_FAMILIES, !out);
  const all = features(reports, client);
  for (const r of reports) if (only || r.checks.has("no answer")) r.print();
  for (const [family, names] of Map.groupBy(all.filter((f) => f.unused), (f) => `${f.id.split(".")[0]}: ${f.unused}`)) if (only) console.log(`${family} (${names.length} checks prove nothing)`);
  if (!only) {
    const marked = mark(things(), all), sum = totals(marked);
    if (kind) {
      const of = marked.filter((t) => t.kind === kind);
      if (!of.length) { console.error(`no kind "${kind}". There are ${sum.parts.map((p) => p.name).join(", ")}`); process.exit(2); }
      for (const t of of) if (t.state !== "proven") console.log(`${t.state}\t${t.name}\t${t.why || t.where}`);
    } else {
      console.log("| Kind | Proven | Differs | Nothing happens | Not used | Not asked well enough | All |\n|---|---|---|---|---|---|---|");
      for (const p of sum.parts) console.log(`| ${p.name} | ${p.matched} | ${p.differs} | ${p.silent} | ${p.unused} | ${p.unasked} | ${p.total} |`);
    }
    console.log(`\n${sum.matched} of ${sum.total} proven; ${sum.differs} differ, in ${sum.silent} nothing happens in vanilla, ${sum.unused} are right in code the client never runs, ${sum.unasked} are not asked well enough to tell`);
    if (out) write(out, marked, all);
    // Without a folder to hold it against, a run says what changed since the one before it here: that is what the edit did.
    const last = path.join(CACHE, "last"), before = against ?? (!out && !kind && fs.existsSync(path.join(last, "checks.txt.gz")) ? last : undefined);
    if (before) {
      const d = compare(before, marked, all), some = (v: string[], n = 40) => v.slice(0, n).map((l) => `  ${l}`).join("\n") + (v.length > n ? `\n  and ${v.length - n} more` : "");
      if (d.won.length || d.wonChecks.length) console.log(`\nwon${against ? "" : " since the last run"}: ${d.won.length} entries, ${d.wonChecks.length} checks\n${some(d.won, 20)}`);
      if (d.lost.length || d.lostChecks.length) {
        console.log(`\nLOST: ${d.lost.length} entries, ${d.lostChecks.length} checks that ${against ? "trunk has" : "the last run had"} right\n${some(d.lost)}\n${some(d.lostChecks)}`);
        const where = new Set(d.lostChecks.map((id) => id.split(".")[0]));
        if (against) { console.log(`\nsee why: bun truth-pack/client-numbers/score.ts --family ${[...where].join(",")}`); process.exitCode = 1; }
        else for (const rep of reports) if (where.has(rep.family)) { console.log(); rep.print(); }
      }
    }
    if (!out && !kind && !against) write(last, marked, all);
  }
  console.error(`${((Date.now() - t0) / 1000).toFixed(0)} s`);
}
