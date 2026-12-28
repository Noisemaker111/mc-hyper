// What stock 1.21.1 writes for an old world against what it writes for the same world after the Blood server
// converted it, and what the Blood server itself saved against what it was given.
//   bun blood-server/upgrade/compare.ts stock <old world> <dir>    stock 1.21.1's own upgrade of a copy, saved in <dir>/world
//   bun blood-server/upgrade/compare.ts diff <world> <world>       every block entity, entity, player and saved file
import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync } from "node:fs";
import { basename, join } from "node:path";
import { inflateSync } from "node:zlib";
import { canon, fileNbt, type Nbt } from "../../truth-pack/server/facts.ts";
import { boot, join_, properties } from "./worlds.ts";

type Tag = { [k: string]: Nbt };
const DIMS = ["", "DIM-1", "DIM1"];

function* chunks(dir: string): Generator<Tag> {
  if (!existsSync(dir)) return;
  for (const file of readdirSync(dir).filter((f) => f.endsWith(".mca"))) {
    const bytes = readFileSync(join(dir, file));
    if (bytes.length < 8192) continue;
    for (let slot = 0; slot < 1024; slot++) {
      const loc = bytes.readUInt32BE(slot * 4);
      if (!loc) continue;
      const at = (loc >>> 8) * 4096, length = bytes.readUInt32BE(at), kind = bytes[at + 4], data = bytes.subarray(at + 5, at + 4 + length);
      yield fileNbt(kind === 2 ? inflateSync(data) : Buffer.from(data));
    }
  }
}

/** Everything a world holds beside its blocks, each under a name that is the same in both worlds. */
export function things(world: string): Map<string, Tag> {
  const out = new Map<string, Tag>();
  const entity = (dim: string, e: Tag) => out.set(`entity ${dim} ${e.id} ${canon(e.UUID ?? e.Pos)}`, e);
  for (const dim of DIMS) {
    for (const root of chunks(join(world, dim, "region"))) {
      const level = (root.Level ?? root) as Tag;
      for (const b of (level.block_entities ?? []) as Tag[]) out.set(`block_entity ${dim} ${b.x},${b.y},${b.z}`, b);
      for (const e of (level.entities ?? []) as Tag[]) entity(dim, e);
    }
    for (const root of chunks(join(world, dim, "entities"))) for (const e of (root.Entities ?? []) as Tag[]) entity(dim, e);
  }
  for (const [folder, what] of [["playerdata", "player"], ["data", "saved"]]) {
    const dir = join(world, folder);
    if (existsSync(dir)) for (const f of readdirSync(dir).filter((f) => f.endsWith(".dat"))) out.set(`${what} ${f}`, fileNbt(readFileSync(join(dir, f))));
  }
  const level = fileNbt(readFileSync(join(world, "level.dat"))).Data as Tag;
  if (level.Player) out.set("player level.dat", level.Player as Tag);
  return out;
}

function differences(a: Nbt | undefined, b: Nbt | undefined, path: string, into: [string, string, string][]) {
  const show = (v: Nbt | undefined) => (v === undefined ? "nothing" : canon(v).slice(0, 160));
  if (a === undefined || b === undefined || typeof a !== typeof b || Array.isArray(a) !== Array.isArray(b)) { if (show(a) !== show(b)) into.push([path, show(a), show(b)]); return; }
  if (Array.isArray(a)) {
    let other = b as Nbt[];
    // An entity's attributes are written in the order of a hash of objects, which no two runs share.
    if (path === ".attributes") [a, other] = [a, other].map((l) => l.toSorted((x, y) => canon(x).localeCompare(canon(y)))) as [Nbt[], Nbt[]];
    for (let i = 0; i < Math.max(a.length, other.length); i++) differences(a[i], other[i], `${path}[]`, into);
  } else if (typeof a === "object") {
    for (const k of new Set([...Object.keys(a), ...Object.keys(b as Tag)])) differences(a[k], (b as Tag)[k], `${path}.${k}`, into);
  } else if (a !== b) into.push([path, show(a), show(b)]);
}

/** How many stacks of items a tag holds, however deep. */
const stacksIn = (v: Nbt): number => Array.isArray(v) ? v.reduce<number>((n, x) => n + stacksIn(x), 0)
  : typeof v === "object" ? Object.values(v).reduce<number>((n, x) => n + stacksIn(x), typeof v.id === "string" && ("count" in v || "Count" in v) ? 1 : 0) : 0;

export function diff(left: string, right: string) {
  const a = things(left), b = things(right);
  const count = (m: Map<string, Tag>, what: string) => [...m.keys()].filter((k) => k.startsWith(what)).length;
  for (const what of ["block_entity", "entity", "player", "saved"]) console.log(`${what}: ${count(a, what)} and ${count(b, what)}`);
  console.log(`item stacks: ${[...a.values()].reduce((n, t) => n + stacksIn(t), 0)} and ${[...b.values()].reduce((n, t) => n + stacksIn(t), 0)}`);
  const grouped = new Map<string, { n: number; eg: string }>();
  let same = 0;
  for (const key of new Set([...a.keys(), ...b.keys()])) {
    const found: [string, string, string][] = [];
    const of = a.get(key) ?? b.get(key)!;
    differences(a.get(key), b.get(key), "", found);
    if (!found.length) same++;
    for (const [path, x, y] of found) {
      const group = `${key.split(" ")[0]} ${of.id ?? ""} ${path}`;
      const g = grouped.get(group) ?? grouped.set(group, { n: 0, eg: `${key}: ${x} | ${y}` }).get(group)!;
      g.n++;
    }
  }
  console.log(`${same} of ${new Set([...a.keys(), ...b.keys()]).size} things are the same; ${grouped.size} kinds of difference`);
  for (const [group, { n, eg }] of [...grouped].sort((x, y) => y[1].n - x[1].n).slice(0, 80)) console.log(`${n}x ${group}   e.g. ${eg.slice(0, 300)}`);
  return grouped.size;
}

/** Stock 1.21.1 loads and saves a copy of a world, with time stopped. Not `--forceUpgrade`: that runs some fixers on
 * entities twice (a donkey's chest moves two slots too far, an arrow loses its potion colour). */
export async function stock(old: string, dir: string) {
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  cpSync(old, join(dir, "world"), { recursive: true });
  rmSync(join(dir, "world/session.lock"), { force: true });
  const port = 29000 + Math.floor(Math.random() * 3000);
  properties(dir, "1.21.1", port);
  const server = await boot("1.21.1", dir);
  await server.command("tick freeze");
  await server.command("forceload add -64 -64 80 80");
  const me = await join_("1.21.1", port, server);
  await Bun.sleep(8000);
  await server.command("save-all flush");
  await server.said(/Saved the game/);
  me.close?.();
  await Bun.sleep(1000);
  await server.stop();
}

if (import.meta.main) {
  const [what, a, b] = process.argv.slice(2);
  if (what === "stock") await stock(a, b);
  else diff(a, b);
  process.exit(0);
}
