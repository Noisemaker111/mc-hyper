/**
 * `bun tools/jdk-diff.ts <blood-jvm binary> <JDK 21 home>` — ask real Java and blood-jvm every JDK method that
 * mods call and the VM answers itself (docs/mod-calls.json), and list the answers that differ.
 *
 * Writes docs/jdk-diff.md, ranked by the number of mods behind each method. A call that stops the VM is recorded
 * and the run resumes at the next one, so one pass reports every failure.
 */
import { readFileSync, writeFileSync, mkdirSync, rmSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";

const [bin, jdk] = process.argv.slice(2).map((p) => resolve(p));
if (!bin || !jdk) throw new Error("usage: bun tools/jdk-diff.ts <blood-jvm binary> <JDK 21 home>");
const root = resolve(import.meta.dirname, "..");
const work = join(homedir(), ".cache/mc-hyper/jdk-diff");
rmSync(work, { recursive: true, force: true });
mkdirSync(join(work, "pack"), { recursive: true });

function run(cmd: string[], limit = 60_000): { out: string; err: string; code: number | null } {
  const p = Bun.spawnSync(cmd, { cwd: work, timeout: limit, maxBuffer: 1 << 28 });
  return { out: p.stdout.toString(), err: p.stderr.toString(), code: p.exitCode };
}
function must(cmd: string[]) {
  const r = run(cmd);
  if (r.code !== 0) throw new Error(`jdk-diff: ${cmd.join(" ")}\n${r.err.slice(0, 3000)}`);
  return r.out;
}

const report: { mods: number; answered: { method: string; mods: number }[] } = JSON.parse(readFileSync(join(root, "docs/mod-calls.json"), "utf8"));
writeFileSync(join(work, "calls.txt"), report.answered.map((a) => a.method).join("\n") + "\n");
must([`${jdk}/bin/javac`, "-d", "gen", join(root, "tools/probe/JdkDiffGen.java")]);
console.log(must([`${jdk}/bin/java`, "-cp", "gen", "JdkDiffGen", "calls.txt", "JdkDiff.java", "names.txt", join(root, "tools/probe/jdk-cases.txt")]).trim());
must([`${jdk}/bin/javac`, "-nowarn", "-encoding", "UTF-8", "-d", "classes", "JdkDiff.java"]);
must([`${jdk}/bin/jar`, "--create", "--file", "pack/server.jar", "-C", "classes", "."]);
const names = readFileSync(join(work, "names.txt"), "utf8").trim().split("\n");

const answers = (out: string, into: Map<number, string>) => {
  for (const line of out.split("\n")) {
    const m = /^=(\d+) (.*)$/.exec(line);
    // run-pack's working folder is the pack's.
    if (m) into.set(+m[1], m[2].replaceAll("/jdk-diff/pack/", "/jdk-diff/"));
  }
};
const expected = new Map<number, string>();
writeFileSync(join(work, "from.txt"), "0");
answers(must([`${jdk}/bin/java`, "-Dstdout.encoding=UTF-8", "-cp", "pack/server.jar", "JdkDiff"]), expected);
// Java's immutable sets iterate in a different order every run: an answer Java does not repeat cannot be compared.
const again = new Map<number, string>();
answers(must([`${jdk}/bin/java`, "-Dstdout.encoding=UTF-8", "-cp", "pack/server.jar", "JdkDiff"]), again);
const unstable = [...expected].filter(([i, java]) => again.get(i) !== java).map(([i]) => i);
for (const i of unstable) expected.delete(i);

const got = new Map<number, string>();
const started = Date.now();
let from = 0, runs = 0;
while (from < names.length && Date.now() - started < 95_000) {
  writeFileSync(join(work, "pack/from.txt"), String(from));
  const r = run([bin, "run-pack", "--pack", "pack", "--entry", "JdkDiff", "--jmods", `${jdk}/jmods`, "--aot-cache", "aot", "--no-weave"], 15_000);
  runs++;
  answers(r.out, got);
  if (r.out.includes("\n@end")) { from = names.length; break; }
  const last = [...r.out.matchAll(/^@(\d+)$/gm)].pop();
  if (!last) throw new Error(`jdk-diff: blood-jvm printed nothing from call ${from}\n${r.out.slice(-2000)}${r.err.slice(-2000)}`);
  const at = +last[1];
  if (!got.has(at)) got.set(at, `VM STOPPED: ${/PACK_BLOCKER (.*)/.exec(r.out)?.[1] ?? (r.code === null ? "hung" : `exit ${r.code}`)}`);
  from = at + 1;
}

const mods = new Map(report.answered.map((a) => [a.method, a.mods]));
// A written case is named `owner name`: it counts the most-called overload.
for (const a of report.answered) {
  const short = a.method.slice(0, a.method.lastIndexOf(" "));
  if (a.mods > (mods.get(short) ?? 0)) mods.set(short, a.mods);
}
const wrong = new Map<string, { mods: number; cases: { variant: string; java: string; blood: string }[] }>();
for (let i = 0; i < from; i++) {
  const java = expected.get(i), blood = got.get(i);
  if (java === undefined || java === blood) continue;
  const [method, variant] = [names[i].slice(0, names[i].lastIndexOf(" #")), names[i].slice(names[i].lastIndexOf("#"))];
  const entry = wrong.get(method) ?? wrong.set(method, { mods: mods.get(method) ?? 0, cases: [] }).get(method)!;
  entry.cases.push({ variant, java, blood: blood ?? "(no answer)" });
}
// JDKDIFF_SHOW=<part of a method name>: print where each of its answers first differs.
if (process.env.JDKDIFF_SHOW) for (const [method, w] of wrong) if (method.includes(process.env.JDKDIFF_SHOW)) for (const c of w.cases) {
  let at = 0;
  while (c.java[at] === c.blood[at]) at++;
  console.log(`${method} ${c.variant} @${at}\n  java  ${c.java.slice(Math.max(0, at - 80), at + 160)}\n  blood ${c.blood.slice(Math.max(0, at - 80), at + 160)}`);
}
const ranked = [...wrong].sort((a, b) => b[1].mods - a[1].mods || a[0].localeCompare(b[0]));
const stopped = ranked.filter(([, w]) => w.cases.some((c) => c.blood.startsWith("VM STOPPED")));
const clip = (answer: string, s = answer.replaceAll(homedir(), "~")) => (s.length > 120 ? `${s.slice(0, 117)}...` : s).replaceAll("`", "'");
writeFileSync(join(root, "docs/jdk-diff.md"), [
  "# Where blood-jvm answers a JDK call differently from Java",
  "",
  "Generated by `bun tools/jdk-diff.ts`. Do not edit; rerun it.",
  "",
  `${from} of ${names.length} calls compared (${new Set(names.map((n) => n.slice(0, n.lastIndexOf(" #")))).size} methods from \`mod-calls.json\` and the written cases in \`tools/probe/jdk-cases.txt\`):`,
  `**${ranked.length} methods answer differently**, ${stopped.length} of them stop the VM. Ranked by the number of mods that name the method.`,
  `${unstable.length} calls are left out because Java itself answers them differently from run to run.`,
  "",
  ...ranked.map(([method, w], i) => `${i + 1}. \`${method}\` — ${w.mods} mods; ${w.cases.length} case(s), e.g. ${w.cases[0].variant}: Java \`${clip(w.cases[0].java)}\`, blood-jvm \`${clip(w.cases[0].blood)}\``),
  "",
].join("\n"));
console.log(`${from}/${names.length} calls, ${ranked.length} methods differ (${stopped.length} stop the VM), ${runs} VM runs, ${((Date.now() - started) / 1000).toFixed(0)}s -> docs/jdk-diff.md`);
