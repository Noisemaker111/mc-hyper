// What is asked of a server about each thing on the list, in commands the game has: the recorder asks stock NeoForge
// and the scorer asks ours, the same commands in the same order.
import { gunzipSync } from "node:zlib";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import type { Rcon } from "./rcon.ts";
import { steady } from "./snbt.ts";
import { network } from "./network.ts";

/** `--mods a,b`: only the jars whose names start so, with what they require. */
export const FEW = process.argv.indexOf("--mods") < 0 ? undefined : process.argv[process.argv.indexOf("--mods") + 1]!.split(",");
/** `--only recipes,commands`: only those families, so that a few mods with much in them fit one sitting. */
export const ONLY = process.argv.indexOf("--only") < 0 ? undefined : process.argv[process.argv.indexOf("--only") + 1]!.split(",");
/** `--shard i/N`: only every Nth question (starting at i) of each selected family, so large families run in parallel. */
export const SHARD = (() => {
  const at = process.argv.indexOf("--shard");
  if (at < 0) return undefined;
  const [i, n] = process.argv[at + 1]!.split("/").map(Number);
  if (!Number.isInteger(i) || !Number.isInteger(n) || n! < 1 || i! < 0 || i! >= n!) throw new Error(`bad --shard ${process.argv[at + 1]}`);
  return { i: i!, n: n! };
})();
/** A few mods' answers are a builder's own, kept out of Git. */
export const RECORDED = FEW ? join(import.meta.dir, "../../.runs/atm10-few", FEW.join("+")) : join(import.meta.dir, "recorded");
export type Thing = { kind: string; name: string; more: string[] };
export const readList = (text: string): Thing[] => text.split("\n").filter(Boolean).map((l) => { const [kind, name, ...more] = l.split("\t"); return { kind: kind!, name: name!, more }; });
/** Minecraft's own commands, which the game's dispatcher holds beside the mods': the whole server's score asks for those. */
const GAMES_OWN = new Set(gunzipSync(readFileSync(join(import.meta.dir, "../server-numbers/recorded/list.tsv.gz"))).toString().split("\n").filter((l) => l.startsWith("command\t")).map((l) => l.split("\t")[1]!.split(" ")[0]!));
export const modded = (t: Thing) => t.kind !== "command" || !GAMES_OWN.has(t.name.split(" ")[0]!);
export const recordedList = () => readList(gunzipSync(readFileSync(join(RECORDED, "list.tsv.gz"))).toString()).filter(modded);

/** One cell of the stage: its commands, in the order of a batch. `read` answers are what is compared. */
type At = { x: number; z: number };
type Question = { thing: string; arrange: (a: At) => string[]; read: (a: At) => string[] };
/** `wait`: seconds between arranging a batch and reading it. `after`: game ticks that must have run by then. `ticks`: the game is held still and run exactly so far. */
/** `part`: the family it is asked with when `--only` names that one. */
export type Family = { part?: string; name: string; wait: number; after?: number; batch: number; dimension?: boolean; ticks?: number; direct?: (things: string[], rcon: Rcon) => Promise<[string, string[]][]>; questions: Question[] };

const Y = 100;
const at = (a: At, dy = 0, dx = 0, dz = 0) => `${a.x + dx} ${Y + dy} ${a.z + dz}`;
const near = (type: string, a: At) => `@e[type=${type},x=${a.x},y=${Y},z=${a.z},distance=..2.5,limit=1,sort=nearest]`;

/** Everything a server uses of each item or block (`/mhask facts`), as many names a command as a packet holds. */
const facts = (kind: "item" | "block") => async (things: string[], rcon: Rcon): Promise<[string, string[]][]> => {
  const out: [string, string[]][] = [];
  let ids: string[] = [], length = 0;
  const send = async () => {
    if (!ids.length) return;
    let said: string;
    try { said = await rcon.command(`mhask facts ${kind} ${ids.join(" ")}`); } catch (e) { throw new Stopped(things, (e as Error).message); }
    for (const entry of said.replaceAll("\n", "").split("|")) {
      const [name, ...fields] = entry.split("~");
      if (fields.length) out.push([`${kind}-facts/${name}`, fields]);
    }
    ids = [], length = 0;
  };
  for (const thing of things) {
    const id = thing.slice(thing.indexOf("/") + 1);
    if (length + id.length > 1200) await send();
    ids.push(id), length += id.length + 1;
  }
  await send();
  return out;
};

export function families(list: Thing[]): Family[] {
  const of = (kind: string) => list.filter((t) => t.kind === kind);
  const blocks: Question[] = of("block").map((t) => ({
    thing: `block/${t.name}`,
    arrange: (a) => [`setblock ${at(a, -1)} minecraft:stone`, `setblock ${at(a)} ${t.name}`],
    read: (a) => [
      `execute if block ${at(a)} ${t.name}`,
      `data get block ${at(a)}`,
      // What it drops when broken, by its own loot table and code.
      "kill @e[type=minecraft:item]",
      `setblock ${at(a)} minecraft:air destroy`,
      "execute as @e[type=minecraft:item] run data get entity @s Item",
      "kill @e[type=minecraft:item]",
    ],
  }));
  const items: Question[] = of("item").map((t) => ({
    thing: `item/${t.name}`,
    arrange: (a) => [`summon minecraft:item ${at(a)} {NoGravity:1b,PickupDelay:32767,Item:{id:"${t.name}",count:1}}`],
    read: (a) => [`data get entity ${near("minecraft:item", a)} Item`],
  }));
  const creatures: Question[] = [...of("mob"), ...of("entity")].map((t) => ({
    thing: `${t.kind}/${t.name}`,
    arrange: (a) => [`summon ${t.name} ${at(a)} {NoAI:1b,NoGravity:1b,Silent:1b,PersistenceRequired:1b}`],
    read: (a) => [`data get entity ${near(t.name, a)}`],
  }));
  const crafts: Question[] = [], cooks: Question[] = [], recipes: Question[] = [];
  const COOKERS: Record<string, string> = { "minecraft:smelting": "minecraft:furnace", "minecraft:blasting": "minecraft:blast_furnace", "minecraft:smoking": "minecraft:smoker" };
  for (const t of of("recipe")) {
    const [type = "", grid = ""] = t.more, thing = `recipe/${t.name}`;
    // What no block of the game takes is asked of the recipe itself (ask/Asker.java).
    if (!grid || (type !== "minecraft:crafting" && !COOKERS[type])) {
      recipes.push({ thing, arrange: () => [], read: () => [`mhask recipe ${t.name}`] });
      continue;
    }
    const put = grid.split(",").map((g) => g.split("=") as [string, string]);
    if (type === "minecraft:crafting") crafts.push({
      thing,
      // A crafter drops what it makes into the barrel it faces, when redstone reaches it.
      arrange: (a) => [`setblock ${at(a, 0, 0, -1)} minecraft:barrel`, `setblock ${at(a)} minecraft:crafter[orientation=north_up]`,
        ...put.map(([slot, item]) => `item replace block ${at(a)} container.${slot} with ${item}`), `setblock ${at(a, 0, 1)} minecraft:redstone_block`],
      read: (a) => [`data get block ${at(a, 0, 0, -1)} Items`],
    });
    else cooks.push({
      thing,
      arrange: (a) => [`setblock ${at(a)} ${COOKERS[type]}`, `item replace block ${at(a)} container.0 with ${put[0]![1]}`, `item replace block ${at(a)} container.1 with minecraft:coal`],
      read: (a) => [`data get block ${at(a)} Items`],
    });
  }
  // A block that ticks: filled through the ports every mod shares, left to run, and read back.
  const machines: Question[] = of("machine").map((t) => ({
    thing: `machine/${t.name}`,
    arrange: (a) => [`setblock ${at(a, -1)} minecraft:stone`, `setblock ${at(a)} ${t.name}`, `mhask feed ${at(a)}`],
    read: (a) => [`mhask holds ${at(a)}`, `data get block ${at(a)}`],
  }));
  const dimensions: Question[] = of("dimension").map((t) => {
    const inside = (line: string) => `execute in ${t.name} run ${line}`;
    return {
      thing: `dimension/${t.name}`,
      arrange: () => [inside("forceload add 0 0"), inside("setblock 8 200 8 minecraft:stone")],
      read: () => [inside("execute if block 8 200 8 minecraft:stone"), ...[-60, -32, 0, 32, 63, 64, 96, 128].flatMap((y) => ["air", "stone", "water"].map((b) => inside(`execute if block 8 ${y} 8 minecraft:${b}`)))],
    };
  });
  // A line that takes arguments is typed by ask/Asker.java, which knows what each one takes.
  const commands: Question[] = of("command").filter((t) => !/^(stop|neoforge (tps|tracking|memory|dump)|spark|c2me|observable)\b/.test(t.name)).map((t) => ({
    thing: `command/${t.name}`, arrange: () => [], read: () => [t.name.includes("<") ? `mhask try ${t.name}` : t.name],
  }));
  return ([
    ...(["item", "block"] as const).map((kind) => ({ name: `${kind}-facts`, part: `${kind}s`, wait: 0, batch: 500, direct: facts(kind), questions: of(kind).map((t) => ({ thing: `${kind}-facts/${t.name}`, arrange: () => [], read: () => [] })) })),
    { name: "blocks", wait: 1, batch: 64, questions: blocks },
    { name: "items", wait: 0.25, batch: 256, questions: items },
    { name: "creatures", wait: 0.5, batch: 64, questions: creatures },
    { name: "crafting", wait: 1, after: 8, batch: 64, questions: crafts },
    { name: "cooking", wait: 12, after: 240, batch: 256, questions: cooks },
    { name: "recipes", wait: 0, batch: 256, questions: recipes },
    { name: "machines", wait: 5, ticks: 60, batch: 64, questions: machines },
    { name: "network", wait: 0, batch: 100_000, direct: network, questions: of("network").map((t) => ({ thing: `network/${t.name}`, arrange: () => [], read: () => [] })) },
    { name: "dimensions", wait: 5, batch: 1, dimension: true, questions: dimensions },
    { name: "commands", wait: 0, batch: 64, questions: commands },
  ] as Family[])
    .filter((f) => !ONLY || ONLY.includes(f.name) || ONLY.includes(f.part ?? ""))
    .map((f) => (SHARD ? { ...f, questions: f.questions.filter((_, idx) => idx % SHARD.n === SHARD.i) } : f));
}

export class Stopped extends Error {
  constructor(readonly stage: string[], why: string) { super(why); }
}

const clear = [`fill -2 ${Y - 1} -2 62 ${Y + 2} 62 minecraft:air`, "kill @e[type=!minecraft:player]"];
// Blocks whose genuine mod behavior respawns at the same cell on destroy or overwrites neighboring cells: ask them alone, last.
const ISOLATE_LAST = new Set([
  "block/draconicevolution:chaos_crystal",
  "block/draconicevolution:chaos_crystal_part",
  "block/draconicevolution:comet_spawner",
]);

/**
 * Asks every question and hands each thing's answers to `said` as they come. `shift` moves the stage, so that a second
 * asking stands elsewhere. Things in `skip` are left out, and things in `alone` are asked one at a time, first. When the
 * server stops answering it throws a `Stopped` that names the things that stood on the stage.
 */
export async function ask(rcon: Rcon, all: Family[], shift: number, said: (thing: string, answers: string[]) => void, log: (line: string) => void, skip: ReadonlySet<string> = new Set(), alone: ReadonlySet<string> = new Set()) {
  let stage: string[] = [];
  const of = async (line: string) => {
    try { return await rcon.command(line); } catch (e) { throw new Stopped(stage, (e as Error).message); }
  };
  const gametime = async () => Number(/\d+/.exec(await of("time query gametime"))![0]);
  /** A slow server has not run its ticks in so many seconds: what is arranged is read once the ticks themselves ran. */
  const ticked = async (from: number, ticks: number) => {
    for (let now = await gametime(), moved = Date.now(); now - from < ticks; await Bun.sleep(200)) {
      const next = await gametime();
      if (next > now) (now = next), (moved = Date.now());
      else if (Date.now() - moved > 120_000) throw new Stopped(stage, "the game stopped ticking");
    }
  };
  for (const line of ["gamerule spawnChunkRadius 8", "forceload add -16 -16 80 80", "gamerule doMobSpawning false", "gamerule doDaylightCycle false", "gamerule doWeatherCycle false", "gamerule randomTickSpeed 0", "gamerule sendCommandFeedback true"]) await of(line);
  for (const family of all) {
    const from = performance.now();
    let n = 0;
    const questions = family.questions.filter((q) => !skip.has(q.thing));
    const single = questions.filter((q) => alone.has(q.thing) && !ISOLATE_LAST.has(q.thing));
    const tail = questions.filter((q) => ISOLATE_LAST.has(q.thing));
    const rest = questions.filter((q) => !alone.has(q.thing) && !ISOLATE_LAST.has(q.thing));
    const batches = single.map((q) => [q]);
    for (let first = 0; first < rest.length; first += family.batch) batches.push(rest.slice(first, first + family.batch));
    for (const q of tail) batches.push([q]);
    for (const [at_, batch] of batches.entries()) {
      stage = batch.map((q) => q.thing);
      if (family.direct) {
        for (const [thing, answers] of await family.direct(stage, rcon)) said(thing, answers), n++;
        continue;
      }
      const side = Math.ceil(Math.sqrt(family.batch));
      const cell = (i: number) => ({ x: (i % side) * 4 + shift, z: Math.floor(i / side) * 4 + shift });
      let arranged = false;
      if (family.ticks) await of("tick freeze");
      for (const [i, q] of batch.entries()) for (const line of q.arrange(cell(i))) (arranged = true), await of(line);
      const due = family.ticks ?? family.after, from = due ? await gametime() : 0;
      if (family.ticks) await of(`tick step ${family.ticks}`);
      await Bun.sleep(family.wait * 1000);
      if (due) await ticked(from, due);
      const independent = !arranged && !due && family.wait === 0;
      for (const [i, q] of batch.entries()) {
        if (independent) stage = [q.thing];
        const answers: string[] = [];
        for (const line of q.read(cell(i))) answers.push(steady(await of(line)));
        said(q.thing, answers), n++;
      }
      if (!family.dimension) for (const line of clear) await of(line);
      if (family.ticks) await of("tick unfreeze");
      if (at_ && at_ % 20 === 0) log(`${family.name}: ${n} of ${questions.length}`);
    }
    log(`${family.name}: ${n} asked in ${((performance.now() - from) / 1000).toFixed(0)} s`);
  }
}
