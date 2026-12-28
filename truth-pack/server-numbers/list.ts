/**
 * The list: everything the 1.21.1 server has, as `ask/AskList.java` read it from the server's own classes and data, and what
 * this repository says it has of it. A claim is only that: the `@derived` note over a function that names the vanilla one, a
 * packet's number, a rule that is read somewhere. What is right is for the answers to say (score.ts).
 */
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { gunzipSync } from "node:zlib";

export const ROOT = join(import.meta.dir, "../..");
export type Thing = { kind: string; name: string; where: string };
export const things = (): Thing[] => gunzipSync(readFileSync(join(import.meta.dir, "recorded/list.tsv.gz"))).toString().trimEnd().split("\n")
  .map((l) => { const [kind, name, where] = l.split("\t"); return { kind: kind!, name: name!, where: where! }; });

/** Whether our sources say they do a thing. */
export function claims(): (t: Thing) => boolean {
  const text = new Map<string, string>();
  for (const dir of ["blood-server/mc-proto", "blood-server/mc-world", "blood-server/mc-tick", "blood-worldgen"])
    for (const f of new Bun.Glob("**/*.blood").scanSync(join(ROOT, dir))) if (!f.endsWith("_tests.blood")) text.set(`${dir}/${f}`, readFileSync(join(ROOT, dir, f), "utf8"));
  const derived = new Set<string>(), classes = new Set<string>(), packets = new Set<string>();
  let hand = "", commands = "";
  for (const [f, t] of text) {
    for (const m of t.matchAll(/@derived (net\/minecraft\/[\w/$.<>]+)/g)) { derived.add(m[1]!); classes.add(m[1]!.split(".")[0]!.split("$")[0]!); }
    for (const m of t.matchAll(/const ([CS])2[SC]_\w+: i32 = 0x([0-9a-fA-F]+)/g)) packets.add(`${m[1] === "C" ? "to-server" : "to-client"} ${parseInt(m[2]!, 16)}`);
    if (f.includes("1211") || t.slice(0, 400).includes("GENERATED")) continue;
    if (/command/.test(f)) commands += t;
    if (!f.endsWith("game_rules.blood")) hand += t;
  }
  const quoted = new Set([...hand.matchAll(/"(?:minecraft:)?([a-zA-Z_]+)"/g)].map((m) => m[1]!));
  const says = (word: string) => quoted.has(word);
  const ordered = new Set([...commands.matchAll(/"([a-z-]+)"/g), ...hand.matchAll(/== "([a-z-]+)"/g)].map((m) => m[1]!));
  const constant = (name: string) => hand.includes(`MOB_KIND_${name.toUpperCase()}`);
  return ({ kind, name, where }) => {
    const first = name.split(" ")[0]!;
    if (kind === "packet") return name.startsWith("play/") ? packets.has(`${name.split("/")[1]} ${name.split(" ")[1]}`) : true;
    if (kind === "command") return ordered.has(first);
    if (kind === "game-rule") return says(name);
    if (kind === "recipe" || kind === "loot-table") return true; // both are read whole from the game's own data
    if (kind === "block" || kind === "item") return true; // every one is in the tables of states and items
    if (kind === "brewing") return derived.has(where);
    if (kind === "enchantment" || kind === "enchantment-effect" || kind === "effect" || kind === "effect-attribute") return says(first);
    if (kind === "goal" || kind === "spawn") return constant(kind === "spawn" ? name.split(" ")[2]! : first) && (kind === "spawn" ? derived.has("net/minecraft/world/level/NaturalSpawner.spawnCategoryForPosition") : derived.has(where) || classes.has(where));
    if (kind === "entity" || kind === "attribute") return constant(first) || says(first);
    if (kind.startsWith("entity-")) return (constant(first) || says(first)) && derived.has(where);
    if (kind === "block-entity" || kind === "block-entity-tick") return classes.has(where);
    return derived.has(where);
  };
}

/**
 * Whether what we have of a thing is called by the server when it runs: `uncalled` when every function of ours that names the
 * deciding vanilla method is one the compiler finds no way to from the server's `main`, `called` when there is a way to one of
 * them (that it is taken for this very thing is not shown), and `unknown` when no function names that method.
 */
export function reach(): (t: Thing) => "called" | "uncalled" | "unknown" {
  const blood = [join(homedir(), ".blood/bin/blood"), Bun.which("blood")].find((f) => f && existsSync(f));
  if (!blood) throw new Error("no blood compiler in ~/.blood/bin or on PATH");
  const r = spawnSync(blood, ["lint", "--dead", "--entry", "mchyper_blood.main"], { cwd: join(ROOT, "blood-server"), encoding: "utf8", maxBuffer: 1 << 28, timeout: 600_000 });
  // `  <name>  <file>:<line> (<n> lines)`: a definition from its notes on, both those nothing uses and those only tests do.
  const dead = new Map<string, [number, number][]>();
  for (const m of r.stdout.matchAll(/^  \S.*?  (\S+\.blood):(\d+) \((\d+) lines?\)/gm)) dead.set(m[1]!, [...(dead.get(m[1]!) ?? []), [Number(m[2]), Number(m[2]) + Number(m[3])]]);
  if (!/^(dead: |no dead )/m.test(r.stdout)) throw new Error(`the compiler does not say what the server calls (${r.status ?? "out of time"}):\n${(r.stdout + r.stderr).slice(-2000)}`);
  const called = new Map<string, boolean>();
  for (const dir of ["blood-server", "blood-worldgen", "blood-overworld"])
    for (const f of new Bun.Glob("**/*.blood").scanSync(join(ROOT, dir))) {
      if (f.endsWith("_tests.blood")) continue;
      const ranges = [...dead].filter(([d]) => `${dir}/${f}`.endsWith(d)).flatMap(([, spans]) => spans);
      readFileSync(join(ROOT, dir, f), "utf8").split("\n").forEach((line, i) => {
        for (const m of line.matchAll(/net\/minecraft\/[\w/$.<>]+/g)) if (line.includes("@derived") && m[0].includes("."))
          called.set(m[0], called.get(m[0]) || !ranges.some(([from, to]) => i + 1 >= from && i + 1 < to));
      });
    }
  return ({ where }) => (called.has(where) ? (called.get(where) ? "called" : "uncalled") : "unknown");
}

if (import.meta.main) {
  const has = claims(), kinds = new Map<string, { all: number; ours: number; missing: string[] }>(), family = process.argv[2];
  for (const t of things()) {
    if (family && t.kind !== family) continue;
    const k = kinds.get(t.kind) ?? { all: 0, ours: 0, missing: [] };
    kinds.set(t.kind, k);
    k.all++;
    if (has(t)) k.ours++; else k.missing.push(`${t.name}  (${t.where})`);
  }
  let all = 0, ours = 0;
  for (const [kind, k] of [...kinds].sort((a, b) => b[1].missing.length - a[1].missing.length)) {
    all += k.all; ours += k.ours;
    console.log(`${kind.padEnd(34)} ${String(k.ours).padStart(5)} of ${String(k.all).padStart(5)} claimed`);
    if (family) for (const m of k.missing) console.log(`  not here: ${m}`);
  }
  console.log(`\n${ours} of ${all} things the server has are claimed by our sources; how many are right is for score.ts to say`);
}
