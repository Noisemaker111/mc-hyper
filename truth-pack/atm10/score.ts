// How much of what ATM10's mods registered does our server do as stock NeoForge does: the same commands to both, and the
// same answers. The most there is to reach is the list; a thing nobody has asked about does not count.
//   bun truth-pack/atm10/score.ts                 # build, start the pack on our server, ask, score by kind and by mod
//   bun truth-pack/atm10/score.ts --out <folder>  # also write score.json, marks.tsv.gz, badge.json and README.md there
//   bun truth-pack/atm10/score.ts --keep <file>   # hold the answers there, and ask only what it does not have
//   bun truth-pack/atm10/score.ts --only <families> # ask those only and leave the answers in .runs/atm10-score/
//   bun truth-pack/atm10/score.ts --join <folder>   # ask nothing: judge the answers of several such parts together
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { gunzipSync, gzipSync } from "node:zlib";
import { CACHE } from "../../door-two/pack.ts";
import { jdk, ROOT } from "../../tools/lib/fetch.ts";
import { families, recordedList, RECORDED } from "./questions.ts";
import { asker, folder, start } from "./server.ts";
import { judge } from "./judge.ts";
import { game } from "./network.ts";

const argv = process.argv.slice(2), after = (flag: string) => (argv.indexOf(flag) < 0 ? undefined : argv[argv.indexOf(flag) + 1]!);
const out = after("--out"), join_ = after("--join"), keep = after("--keep"), bin = after("--bin");
const work = join(ROOT, ".runs", "atm10-score"), server = bin ?? join(work, "mchyper-blood");
mkdirSync(work, { recursive: true });
const must = (args: string[], cwd: string) => { if (spawnSync(args[0]!, args.slice(1), { cwd, stdio: "inherit" }).status !== 0) throw new Error(`${args.join(" ")} failed`); };
if (!join_ && !bin) {
  must(["blood", "pkg", "fetch"], ROOT);
  must(["blood", "build", "mchyper_blood.main", "--dev", "--opt", "1", "--symbols", "-o", server], join(ROOT, "blood-server", "app"));
}

const list = recordedList(), all = families(list);
const stock = new Map(["said.tsv.gz", "facts.tsv.gz"].filter((f) => existsSync(join(RECORDED, f))).flatMap((f) => gunzipSync(readFileSync(join(RECORDED, f))).toString().split("\n").filter(Boolean)).map((l) => {
  const [thing, answers] = l.split("\t");
  return [thing!, JSON.parse(answers!) as (string | null)[]];
}));
const ours = new Map<string, string[]>(), stops: string[] = [];
if (join_) {
  for (const part of new Bun.Glob("**/ours.json").scanSync({ cwd: join_, absolute: true })) {
    for (const [thing, answers] of JSON.parse(readFileSync(part, "utf8")) as [string, string[]][]) ours.set(thing, answers);
    const stopped = join(dirname(part), "stops.json");
    if (existsSync(stopped)) stops.push(...(JSON.parse(readFileSync(stopped, "utf8")) as string[]));
  }
} else {
  // Held answers are of these very sources: whoever keeps them says when they are stale (atm10.yml).
  const held = keep && existsSync(keep) ? (JSON.parse(readFileSync(keep, "utf8")) as { ours: [string, string[]][]; stops: string[] }) : undefined;
  for (const [thing, answers] of held?.ours ?? []) ours.set(thing, answers);
  const save = () => { if (keep) writeFileSync(keep, JSON.stringify({ ours: [...ours], stops: asking.stops })); };
  // A join stalls our server for longer than a drop is waited for, so one player asks at a time: another's join would hide it.
  game.players = 1;
  // A thing that takes the server down is wrong, and the rest are asked of a fresh one.
  let runs = 0;
  const asking = asker(async () => {
    const { dir, ports } = await folder("score"), log = join(work, `server${++runs}.log`);
    return start(["nice", "-n", "5", server, "--pack", dir, "--host", "127.0.0.1", "--port", String(ports.game), "--write-world", "--aot-cache", join(CACHE, "atm10-compiled")], dir, ports.rcon, log, 120, { ...process.env, JAVA_HOME: dirname(dirname(jdk(21))) });
  }, Date.now() + 250 * 60_000, held?.stops);
  try {
    await asking.ask(all, 0, ours, (l) => { console.log(l); save(); });
  } finally {
    save();
    await asking.stop();
  }
  stops.push(...asking.stops);
  writeFileSync(join(work, "stops.json"), JSON.stringify(stops));
}
if (!ours.size) throw new Error(`our server answered nothing: ${stops.join("; ")}`);

const { marks, whole, parts, wrong } = judge(list, stock, ours, new Set(stops.map((s) => s.slice(0, s.indexOf(": ")))));
// What an item or block differs in, and how many differ in that alone: the causes, by what each would free.
for (const kind of ["item", "block"]) {
  const any = new Map<string, number>(), alone = new Map<string, number>(), example = new Map<string, string>();
  for (const [thing, answers] of ours) {
    const want = thing.startsWith(`${kind}-facts/`) ? stock.get(thing) : undefined;
    if (!want) continue;
    const off = want.flatMap((a, i) => (a === null || a.startsWith("class=") || answers[i] === a ? [] : [a.slice(0, a.indexOf("="))]));
    for (const field of off) any.set(field, (any.get(field) ?? 0) + 1), example.set(field, example.get(field) ?? `${thing}: stock ${want.find((a) => a?.startsWith(`${field}=`))?.slice(0, 200)} ours ${answers.find((a) => a.startsWith(`${field}=`))?.slice(0, 200)}`);
    if (off.length === 1) alone.set(off[0]!, (alone.get(off[0]!) ?? 0) + 1);
  }
  for (const [field, n] of [...any].sort((a, b) => b[1] - a[1])) console.log(`${kind} ${field}: ${n} differ, ${alone.get(field) ?? 0} in that alone; ${example.get(field)}`);
}
const result = { product: "Hyper MC ATM10", ...whole, parts, ...(stops.length && { stopped: stops }) };
for (const p of parts) console.log(`${p.name.padEnd(14)} ${String(p.matched).padStart(6)} match, ${String(p.differs).padStart(6)} differ, ${String(p.unasked).padStart(6)} unasked of ${String(p.total).padStart(6)}`);
const mods = new Map<string, number>();
for (const thing of wrong) { const mod = /^[^/]+\/(?:[a-z]+ )?([a-z0-9_.-]+):/.exec(thing)?.[1] ?? "?"; mods.set(mod, (mods.get(mod) ?? 0) + 1); }
console.log(`not matching, by mod: ${[...mods].sort((a, b) => b[1] - a[1]).slice(0, 40).map(([m, n]) => `${m} ${n}`).join(", ")}`);
for (const thing of wrong.filter((t) => ours.has(t)).slice(0, 60)) console.log(`DIFFER ${thing}\n  stock ${JSON.stringify(stock.get(thing) ?? "its blocks differ").slice(0, 400)}\n  ours  ${JSON.stringify(ours.get(thing)).slice(0, 400)}`);
console.log(`\n${whole.matched} of ${whole.total} things ATM10's mods registered match stock NeoForge; ${whole.differs} differ, ${whole.unasked} unasked`);
writeFileSync(join(work, "ours.json"), JSON.stringify([...ours]));
if (out) {
  mkdirSync(out, { recursive: true });
  writeFileSync(join(out, "score.json"), JSON.stringify(result, null, 2) + "\n");
  writeFileSync(join(out, "marks.tsv.gz"), gzipSync(marks.map((m) => `${m.mark}\t${m.kind}\t${m.name}`).join("\n") + "\n"));
  writeFileSync(join(out, "badge.json"), JSON.stringify({ schemaVersion: 1, label: "ATM10 matched", message: `${whole.matched} of ${whole.total}`, color: "blue" }) + "\n");
  const at = spawnSync("git", ["rev-parse", "HEAD"], { cwd: ROOT, encoding: "utf8" }).stdout.trim();
  writeFileSync(join(out, "README.md"), `# Hyper MC ATM10: ${whole.matched} of ${whole.total} things match stock NeoForge\n\nWritten by the atm10 workflow from \`truth-pack/atm10/score.ts\` at ${at}, ${new Date().toISOString().slice(0, 16).replace("T", " ")} UTC. Do not edit.${stops.length ? `\n\nThe server stopped answering at: ${stops.join("; ")}` : ""}\n\n| Kind | Matched | There | Differs | Unasked | In the pack |\n|---|---|---|---|---|---|\n${parts.map((p) => `| ${p.name} | ${p.matched} | ${p.present} | ${p.differs} | ${p.unasked} | ${p.total} |`).join("\n")}\n`);
}
process.exit(0);
