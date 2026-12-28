// How much of what ATM10's mods registered does our server do as stock NeoForge does: the same commands to both, and the
// same answers. The most there is to reach is the list; a thing nobody has asked about does not count.
//   bun truth-pack/atm10/score.ts                 # build, start the pack on our server, ask, score by kind and by mod
//   bun truth-pack/atm10/score.ts --out <folder>  # also write score.json, badge.json and README.md there
import { spawnSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { gunzipSync } from "node:zlib";
import { CACHE } from "../../door-two/pack.ts";
import { jdk, ROOT } from "../../tools/lib/fetch.ts";
import { ask, families, recordedList, RECORDED, Stopped } from "./questions.ts";
import { folder, start } from "./server.ts";
import { judge } from "./judge.ts";

const argv = process.argv.slice(2), out = argv.indexOf("--out") < 0 ? undefined : argv[argv.indexOf("--out") + 1]!;
const work = join(ROOT, ".runs", "atm10-score"), server = join(work, "mchyper-blood");
mkdirSync(work, { recursive: true });
const must = (args: string[], cwd: string) => { if (spawnSync(args[0]!, args.slice(1), { cwd, stdio: "inherit" }).status !== 0) throw new Error(`${args.join(" ")} failed`); };
must(["blood", "pkg", "fetch"], ROOT);
must(["blood", "build", "mchyper_blood.main", "--dev", "--opt", "1", "--symbols", "-o", server], join(ROOT, "blood-server", "app"));

const list = recordedList(), all = families(list);
const stock = new Map(gunzipSync(readFileSync(join(RECORDED, "said.tsv.gz"))).toString().split("\n").filter(Boolean).map((l) => {
  const [thing, answers] = l.split("\t");
  return [thing!, JSON.parse(answers!) as (string | null)[]];
}));
const ours = new Map<string, string[]>(), RUNS = 4;
// A thing that takes the server down is wrong, and the rest are asked of a fresh one, a few times over.
const skip = new Set<string>(), stops: string[] = [];
for (let run = 1; run <= RUNS; run++) {
  const { dir, ports } = await folder("score"), log = join(work, `server${run}.log`);
  const running = await start([server, "--pack", dir, "--host", "127.0.0.1", "--port", String(ports.game), "--write-world", "--aot-cache", join(CACHE, "atm10-compiled")], dir, ports.rcon, log, 120, { ...process.env, JAVA_HOME: dirname(dirname(jdk(21))) });
  let done = false;
  try {
    await ask(running.rcon, all, 0, (thing, answers) => (ours.set(thing, answers), skip.add(thing)), (l) => console.log(l), skip);
    done = true;
  } catch (e) {
    if (!(e instanceof Stopped)) throw e;
    const why = `${e.thing}: ${e.message}${running.ended() ? ` (${running.ended()})` : ""}`;
    stops.push(why);
    console.log(`THE SERVER STOPPED ANSWERING after ${ours.size} things, at ${why}`);
    if (e.thing) skip.add(e.thing);
  } finally {
    await running.stop();
  }
  if (done) break;
}
if (!ours.size) throw new Error(`our server answered nothing: ${stops.join("; ")}`);

const { passed, parts, wrong, asked } = judge(list, stock, ours);
const result = { product: "Hyper MC ATM10", matched: passed.length, total: list.length, asked, parts, ...(stops.length && { stopped: stops }) };
for (const p of parts) console.log(`${p.name.padEnd(14)} ${String(p.matched).padStart(6)} match of ${String(p.asked).padStart(6)} asked of ${String(p.total).padStart(6)}`);
const mods = new Map<string, number>();
for (const thing of wrong) { const mod = /^[^/]+\/(?:[a-z]+ )?([a-z0-9_.-]+):/.exec(thing)?.[1] ?? "?"; mods.set(mod, (mods.get(mod) ?? 0) + 1); }
console.log(`asked and differing, by mod: ${[...mods].sort((a, b) => b[1] - a[1]).slice(0, 40).map(([m, n]) => `${m} ${n}`).join(", ")}`);
for (const thing of wrong.slice(0, 60)) console.log(`DIFFER ${thing}\n  stock ${JSON.stringify(stock.get(thing)).slice(0, 300)}\n  ours  ${JSON.stringify(ours.get(thing) ?? "no answer").slice(0, 300)}`);
console.log(`\n${result.matched} of ${result.total} things ATM10's mods registered match stock NeoForge; ${asked} have been asked about`);
writeFileSync(join(work, "ours.json"), JSON.stringify([...ours]));
if (out) {
  mkdirSync(out, { recursive: true });
  writeFileSync(join(out, "score.json"), JSON.stringify({ ...result, passed }, null, 1) + "\n");
  writeFileSync(join(out, "badge.json"), JSON.stringify({ schemaVersion: 1, label: "ATM10 matched", message: `${result.matched} of ${result.total}`, color: "blue" }) + "\n");
  const at = spawnSync("git", ["rev-parse", "HEAD"], { cwd: ROOT, encoding: "utf8" }).stdout.trim();
  writeFileSync(join(out, "README.md"), `# Hyper MC ATM10: ${result.matched} of ${result.total} things match stock NeoForge\n\nWritten by the atm10 workflow from \`truth-pack/atm10/score.ts\` at ${at}, ${new Date().toISOString().slice(0, 16).replace("T", " ")} UTC. Do not edit.${stops.length ? `\n\nThe server stopped answering at: ${stops.join("; ")}` : ""}\n\n| Kind | Matched | Asked | In the pack |\n|---|---|---|---|\n${parts.map((p) => `| ${p.name} | ${p.matched} | ${p.asked} | ${p.total} |`).join("\n")}\n`);
}
process.exit(0);
