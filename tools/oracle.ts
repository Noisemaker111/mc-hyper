// Parity oracle: does a server behave exactly like stock? A deterministic physics course (its own sealed box, frozen randomness,
// every entity summoned in one tick, full entity NBT captured at fixed tick offsets by scheduled functions) is run twice
// and compared bit for bit: entity state at each snapshot plus every block of the course after it settles.
//   bun tools/oracle.ts run --target T [--agent J] [--jvm-arg X]... [--name N]        -> .runs/oracle/<id>/snap.json
//   bun tools/oracle.ts compare A.json B.json                                          -> exit 1 on any difference
//   bun tools/oracle.ts prove --target T   stock vs stock must pass, stock vs injected collision bug must fail; writes results/
import { parseArgs } from "node:util";
import { mkdirSync, writeFileSync, readFileSync, readdirSync, existsSync, rmSync } from "node:fs";
import { join, basename } from "node:path";
import { TARGETS, type Target } from "./targets.ts";
import { ROOT, agentJar, asmJar, javaForMc } from "./lib/fetch.ts";
import { prepareServer, startServer } from "./lib/launch.ts";
import { readNbtFile, readRegion, sectionBlocks } from "./lib/nbt.ts";
import { main, type Run } from "./lib/run.ts";
import { RESULTS } from "./lib/machine.ts";

let run!: Run;
const log = (m: string) => run.log(m);
const OUT = join(ROOT, ".runs", "oracle");
export const SNAPS = [1, 5, 20, 60, 120, 200];
const Y0 = -60; // first air layer above the course floor (y -61), inside the sealed box courseBuild makes

// ---------------- the course ----------------
// Lanes run +X on slippery floors into walls; a gap lane tests fit (0.6-wide passes a 1-wide hole, 0.9 does not);
// a drop field lands bodies and falling blocks on partial shapes; a crowd field pushes boxes against each other.
/** `fill` split along z so no command exceeds the game's 32,768-block limit. */
function fillSplit(x1: number, y1: number, z1: number, x2: number, y2: number, z2: number, block: string): string[] {
  const per = Math.max(1, Math.floor(32768 / ((x2 - x1 + 1) * (y2 - y1 + 1))));
  const out: string[] = [];
  for (let z = z1; z <= z2; z += per) out.push(`fill ${x1} ${y1} ${z} ${x2} ${y2} ${Math.min(z2, z + per - 1)} ${block}`);
  return out;
}

function courseBuild(): string[] {
  const c: string[] = [];
  const y = Y0, f = Y0 - 1;
  // The course builds its own sealed box (stone shell, air inside, solid floor) instead of trusting the world type:
  // Forge 1.20.1 + mods generated normal terrain despite level-type=flat, so the course sat in deepslate caves with
  // lava lakes that flowed in on run-dependent timing. Inside the shell every run starts from the same blocks.
  c.push(...fillSplit(-5, -64, -5, 53, -45, 63, "minecraft:stone"), ...fillSplit(-4, Y0, -4, 52, -46, 62, "minecraft:air"));
  c.push(`fill -2 ${f} -2 50 ${f} 60 minecraft:smooth_stone`);
  // lane A (z 2..6) packed ice into a stone wall at x=41
  c.push(`fill 2 ${f} 2 40 ${f} 6 minecraft:packed_ice`, `fill 41 ${y} 1 41 ${y + 4} 7 minecraft:stone`, `fill 2 ${y} 1 40 ${y + 4} 1 minecraft:glass`, `fill 2 ${y} 7 40 ${y + 4} 7 minecraft:glass`);
  // lane B (z 10..14) blue ice with slab and stair bumps, glass wall at x=41
  c.push(`fill 2 ${f} 10 40 ${f} 14 minecraft:blue_ice`, `fill 41 ${y} 9 41 ${y + 4} 15 minecraft:glass`, `fill 2 ${y} 9 40 ${y + 4} 9 minecraft:glass`, `fill 2 ${y} 15 40 ${y + 4} 15 minecraft:glass`);
  c.push(`fill 15 ${y} 10 15 ${y} 14 minecraft:smooth_stone_slab[type=bottom]`, `fill 25 ${y} 10 25 ${y} 14 minecraft:oak_stairs[facing=east]`, `fill 33 ${y} 10 33 ${y} 14 minecraft:snow[layers=3]`);
  // lane C (z 18..22) wall at x=30 with a 1-wide, 2-high hole at z=20; end wall at x=41
  c.push(`fill 2 ${f} 18 40 ${f} 22 minecraft:packed_ice`, `fill 30 ${y} 18 30 ${y + 3} 22 minecraft:stone_bricks`, `fill 30 ${y} 20 30 ${y + 1} 20 minecraft:air`);
  c.push(`fill 41 ${y} 17 41 ${y + 4} 23 minecraft:stone`, `fill 2 ${y} 17 40 ${y + 4} 17 minecraft:glass`, `fill 2 ${y} 23 40 ${y + 4} 23 minecraft:glass`);
  // drop field (z 27..41, x 2..40): one partial shape per column
  const shapes = ["oak_fence", "smooth_stone_slab[type=bottom]", "oak_stairs[facing=north]", "anvil", "iron_bars", "chain", "honey_block", "soul_sand", "hopper", "cobblestone_wall", "oak_trapdoor[half=bottom]", "lantern", "cake", "end_rod", "lectern", "brewing_stand", "flower_pot", "grindstone", "bell", "campfire[lit=false]"];
  shapes.forEach((s, i) => c.push(`fill ${2 + i * 2} ${y} 27 ${2 + i * 2} ${y} 41 minecraft:${s}`));
  // crowd pit (x 44..47, z 44..47) walled 2 high; water channel (z 50..52) pushing +X into a wall at x=30
  c.push(`fill 43 ${y} 43 48 ${y + 1} 48 minecraft:stone`, `fill 44 ${y} 44 47 ${y + 1} 47 minecraft:air`);
  c.push(`fill 2 ${y} 49 30 ${y} 53 minecraft:stone`, `fill 3 ${y} 50 29 ${y} 52 minecraft:air`, `fill 3 ${y} 50 3 ${y} 52 minecraft:water`);
  return c;
}

function courseEntities(): string[] {
  const out: string[] = [];
  let n = 0;
  const sum = (k: string, x: number, y: number, z: number, nbt: string) => out.push(`summon minecraft:${k} ${x.toFixed(2)} ${y.toFixed(2)} ${z.toFixed(2)} {${nbt},Tags:["p","p${n++}","k_${k}"]}`);
  const mob = `NoAI:1b,Silent:1b,PersistenceRequired:1b,Rotation:[0f,0f]`;
  // no zombies (they burn in daylight on a random roll) and no chickens (random egg timer)
  const kinds = [
    ["armor_stand", "Rotation:[0f,0f]"], ["item", `Item:{id:"minecraft:cobblestone",Count:1b,count:1},PickupDelay:32767s,Age:-32768s,Rotation:[0f,0f]`],
    ["minecart", "Rotation:[0f,0f]"], ["boat", "Rotation:[-90f,0f]"], ["falling_block", `BlockState:{Name:"minecraft:sand"},Time:1,Rotation:[0f,0f]`],
    ["pig", mob], ["creeper", mob], ["slime", `${mob},Size:0`], ["cow", mob], ["arrow", "pickup:0b,Rotation:[0f,0f]"],
  ];
  const speeds = [0.3, 0.8, 1.6, 3.2];
  // lanes A and B: each kind at each speed, spread across the lane width
  for (const lz of [3, 11])
    kinds.forEach(([k, nbt], ki) => speeds.forEach((v, si) => sum(k, 3 + si * 0.37, Y0 + (k === "arrow" ? 0.6 : 0.05), lz + (ki % 4) * 0.9 + 0.13, `${nbt},Motion:[${v}d,0d,0d]`)));
  // lane C: who fits through the 1-wide hole at x=30, z=20 (creeper 0.6 wide, pig 0.9, armor stand 0.5, minecart 0.98, golem 1.4)
  for (const [k, nbt] of [["creeper", mob], ["pig", mob], ["armor_stand", "Rotation:[0f,0f]"], ["minecart", "Rotation:[0f,0f]"], ["iron_golem", mob]])
    for (const dz of [-0.05, 0, 0.05]) sum(k, 4, Y0 + 0.05, 20.5 + dz, `${nbt},Motion:[1.2d,0d,0d]`);
  // drop field: bodies and falling blocks dropped from 9 blocks onto each shape at three offsets
  const droppers = [["armor_stand", "Rotation:[0f,0f]"], ["falling_block", `BlockState:{Name:"minecraft:gravel"},Time:1`], ["pig", mob], ["item", `Item:{id:"minecraft:stone",Count:1b,count:1},PickupDelay:32767s,Rotation:[0f,0f]`], ["slime", `${mob},Size:1`]];
  for (let col = 0; col < 20; col++)
    droppers.forEach(([k, nbt], di) => [0.2, 0.5, 0.85].forEach((off, oi) => sum(k, 2 + col * 2 + off, Y0 + 9, 28 + di * 3 + oi * 0.9, nbt)));
  // crowd pit: 16 pigs in a 4x4 pit, all starting almost on top of each other
  for (let i = 0; i < 16; i++) sum("pig", 46 + (i % 4) * 0.01, Y0 + 0.05, 46 + Math.floor(i / 4) * 0.01, mob);
  // water channel: items carried into the wall at x=30
  for (let i = 0; i < 6; i++) sum("item", 4 + i * 0.5, Y0 + 0.2, 51.5, `Item:{id:"minecraft:oak_log",Count:1b,count:1},PickupDelay:32767s,Rotation:[0f,0f]`);
  return out;
}

export function writeOraclePack(worldDir: string) {
  const root = join(worldDir, "datapacks", "mchyper_oracle");
  rmSync(root, { recursive: true, force: true });
  // The game drives the whole run in ticks and reports to the server log (`say`), which the tool waits on:
  // go (every tick until the box is loaded) -> begin: build, "built", spawn 100 ticks later (water and gravity settle)
  // -> snapshots at SNAPS -> 60 ticks after the last one (falling blocks landed) "settled" -> tool saves and stops.
  const corners = "if loaded -5 0 -5 if loaded 53 0 63 if loaded -5 0 63 if loaded 53 0 -5";
  const fns: Record<string, string[]> = {
    go: [`execute ${corners} run function mchyper:begin`, `execute unless data storage mchyper:ctl begun run schedule function mchyper:go 1t`],
    begin: ["data modify storage mchyper:ctl begun set value 1b", "function mchyper:build", "say mchyper-oracle built", "schedule function mchyper:spawn 100t"],
    build: courseBuild(),
    spawn: [...courseEntities(), ...SNAPS.map((t) => `schedule function mchyper:snap${t} ${t}t`), `schedule function mchyper:settled ${SNAPS.at(-1)! + 60}t`],
    settled: ["say mchyper-oracle settled"],
  };
  for (const t of SNAPS) fns[`snap${t}`] = [`data modify storage mchyper:snap t${t} set value []`, `execute as @e[tag=p] run data modify storage mchyper:snap t${t} append from entity @s`];
  for (const dir of ["function", "functions"]) {
    mkdirSync(join(root, "data", "mchyper", dir), { recursive: true });
    for (const [k, lines] of Object.entries(fns)) writeFileSync(join(root, "data", "mchyper", dir, `${k}.mcfunction`), lines.join("\n") + "\n");
  }
  writeFileSync(join(root, "pack.mcmeta"), JSON.stringify({ pack: { pack_format: 15, supported_formats: [15, 99], description: "mc-hyper parity oracle" } }));
  return fns.spawn.length - SNAPS.length - 1; // summon lines only
}

/** Console commands that freeze the world's randomness around the course, then the one that starts it (the course
 * reports "mchyper-oracle built" and "mchyper-oracle settled" in the log). Shared with tools/warmstart, which runs the
 * course on a restored server. */
export const ORACLE_SETUP = [...["doMobSpawning false", "randomTickSpeed 0", "doDaylightCycle false", "doWeatherCycle false", "doFireTick false", "doPatrolSpawning false", "doTraderSpawning false", "doInsomnia false", "doWardenSpawning false"].map((g) => `gamerule ${g}`), "forceload add -16 -16 63 63"];
export const ORACLE_GO = "function mchyper:go";

// ---------------- one oracle run ----------------
async function runOracle(t: Target, name: string, agent: string | undefined, jvmArgs: string[], noWait: boolean) {
  const prep = await prepareServer(t);
  await run.lease({ wait: !noWait });
  const id = `${new Date().toISOString().replace(/[-:]/g, "").replace(/\..*/, "").replace("T", "-")}-${t.id}-${name}`;
  const dir = join(OUT, id);
  mkdirSync(join(dir, "world", "datapacks"), { recursive: true });
  const nEnt = writeOraclePack(join(dir, "world"));
  const s = await startServer(run, {
    id: `oracle-${id}`, t, prep, dir, probeOut: join(dir, "probe.jsonl"), cpus: 4,
    extraJvm: [...(agent ? [`-javaagent:${agent}`] : []), ...jvmArgs],
    properties: { "level-type": "minecraft:flat", "generate-structures": false, "spawn-monsters": false, "spawn-animals": false, "spawn-npcs": false, "view-distance": 4, "simulation-distance": 4, "region-file-compression": "deflate" },
  });
  try {
    const rc = s.rcon!;
    for (const c of ORACLE_SETUP) log(`${id}: ${await rc.cmd(c)}`);
    await rc.cmd(ORACLE_GO);
    log(await s.waitLog(/mchyper-oracle built/, 120_000));
    log(await s.waitLog(/mchyper-oracle settled/, 180_000));
    await rc.cmd("save-all flush");
  } finally {
    await s.stop();
  }
  const storage = join(dir, "world", "data", "command_storage_mchyper.dat");
  if (!existsSync(storage)) throw new Error(`no snapshot storage in ${dir}; see ${s.logPath}`);
  const snap = snapshot(dir);
  snap.meta = { id, target: t.id, name, agent: agent ? basename(agent) : null, jvmArgs, summoned: nEnt };
  writeFileSync(join(dir, "snap.json"), JSON.stringify(snap, (_k, v) => (typeof v === "bigint" ? `${v}L` : ArrayBuffer.isView(v) ? Array.from(v as any, (x: any) => (typeof x === "bigint" ? `${x}L` : x)) : v)));
  rmSync(join(dir, "libraries"), { force: true, recursive: true });
  rmSync(join(dir, "mods"), { force: true, recursive: true });
  log(`snapshot: ${Object.keys(snap.entities).length} snapshots, ${Object.values<any>(snap.entities).at(-1) ? Object.keys(Object.values<any>(snap.entities).at(-1)).length : 0} entities at t${SNAPS.at(-1)}, ${Object.keys(snap.blocks).length} non-air blocks -> ${join(dir, "snap.json")}`);
  return join(dir, "snap.json");
}

export function snapshot(dir: string): any {
  const storage: any = readNbtFile(join(dir, "world", "data", "command_storage_mchyper.dat"));
  const contents = storage.data?.contents?.["mchyper:snap"] ?? storage.data?.contents?.snap ?? Object.values(storage.data?.contents ?? {})[0];
  const entities: Record<string, Record<string, any>> = {};
  for (const [k, list] of Object.entries<any>(contents ?? {})) {
    const byTag: Record<string, any> = {};
    for (const e of list) { const tag = (e.Tags as string[]).find((x) => /^p\d+$/.test(x))!; byTag[tag] = e; }
    entities[k] = byTag;
  }
  const blocks: Record<string, string> = {};
  for (const f of readdirSync(join(dir, "world", "region"))) {
    for (const [ck, chunk] of readRegion(join(dir, "world", "region", f))) {
      const [cx, cz] = ck.split(",").map(Number);
      if (cx < -1 || cx > 3 || cz < -1 || cz > 3) continue;
      for (const sec of (chunk as any).sections ?? []) {
        if (sec.Y !== -4) continue; // y -64..-49 holds the whole course
        const bl = sectionBlocks(sec);
        if (!bl) continue;
        for (let i = 0; i < 4096; i++) {
          const b = bl[i];
          if (b === "minecraft:air") continue;
          const x = cx * 16 + (i & 15), z = cz * 16 + ((i >> 4) & 15), y = -64 + (i >> 8);
          if (y < Y0 - 1) continue;
          if (x < -4 || x > 52 || z < -4 || z > 62) continue; // only inside the sealed box; outside is the world's own terrain
          blocks[`${x},${y},${z}`] = b;
        }
      }
    }
  }
  return { entities, blocks };
}

// ---------------- compare ----------------
// Fields that legitimately differ between two identical runs (identity, wall-clock, per-JVM counters).
const IGNORE = new Set(["UUID", "UUIDMost", "UUIDLeast", "Brain", "Paper.Origin", "Paper.OriginWorld", "Spigot.ticksLived", "WorldUUIDMost", "WorldUUIDLeast"]);
// Lists the game saves from hash maps (attribute order is identity-hash order, different every JVM): compared as sets.
const UNORDERED = /^(attributes|Attributes|modifiers|Modifiers|active_effects|ActiveEffects)$/;

function flatten(o: any, prefix = "", out: Record<string, any> = {}) {
  if (o && typeof o === "object" && !Array.isArray(o)) {
    for (const [k, v] of Object.entries(o)) {
      if (IGNORE.has(k)) continue;
      const val = UNORDERED.test(k) && Array.isArray(v) ? [...v].sort((x: any, y: any) => String(x?.id ?? x?.Name ?? JSON.stringify(x)).localeCompare(String(y?.id ?? y?.Name ?? JSON.stringify(y)))) : v;
      flatten(val, prefix ? `${prefix}.${k}` : k, out);
    }
  } else if (Array.isArray(o)) o.forEach((v, i) => flatten(v, `${prefix}[${i}]`, out));
  else out[prefix] = o;
  return out;
}
const kindOf = (e: any) => (e?.Tags as string[] | undefined)?.find((x) => x.startsWith("k_"))?.slice(2) ?? "?";

/** Compares two snapshots; tags in `mask` (entities stock itself does not reproduce) are skipped. */
export function compare(aFile: string | any, bFile: string | any, mask: Set<string> = new Set()) {
  const A = typeof aFile === "string" ? JSON.parse(readFileSync(aFile, "utf8")) : aFile, B = typeof bFile === "string" ? JSON.parse(readFileSync(bFile, "utf8")) : bFile;
  const diffs: { where: string; field: string; a: any; b: any }[] = [];
  const differingTags = new Set<string>(), comparedTags = new Set<string>(), kindsDiffering = new Map<string, number>();
  let maxPosDelta = 0, entitiesDiffering = 0, compared = 0;
  for (const snapKey of new Set([...Object.keys(A.entities), ...Object.keys(B.entities)])) {
    const ea = A.entities[snapKey] ?? {}, eb = B.entities[snapKey] ?? {};
    for (const tag of new Set([...Object.keys(ea), ...Object.keys(eb)])) {
      if (mask.has(tag)) continue;
      compared++; comparedTags.add(tag);
      let differs = false;
      if (!ea[tag] || !eb[tag]) { diffs.push({ where: `${snapKey}/${tag} ${kindOf(ea[tag] ?? eb[tag])}`, field: "(exists)", a: !!ea[tag], b: !!eb[tag] }); differs = true; }
      else {
        const fa = flatten(ea[tag]), fb = flatten(eb[tag]);
        for (const k of new Set([...Object.keys(fa), ...Object.keys(fb)])) {
          if (fa[k] === fb[k]) continue;
          differs = true;
          diffs.push({ where: `${snapKey}/${tag} ${kindOf(ea[tag])}`, field: k, a: fa[k], b: fb[k] });
          if (/^Pos\[\d\]$/.test(k) && typeof fa[k] === "number" && typeof fb[k] === "number") maxPosDelta = Math.max(maxPosDelta, Math.abs(fa[k] - fb[k]));
        }
      }
      if (differs) { entitiesDiffering++; if (!differingTags.has(tag)) kindsDiffering.set(kindOf(ea[tag] ?? eb[tag]), (kindsDiffering.get(kindOf(ea[tag] ?? eb[tag])) ?? 0) + 1); differingTags.add(tag); }
    }
  }
  let blockDiffs = 0;
  for (const k of new Set([...Object.keys(A.blocks), ...Object.keys(B.blocks)])) if (A.blocks[k] !== B.blocks[k]) { blockDiffs++; if (blockDiffs <= 20) diffs.push({ where: `block ${k}`, field: "state", a: A.blocks[k] ?? "air", b: B.blocks[k] ?? "air" }); }
  const fields = new Map<string, number>();
  for (const d of diffs) { const f = d.field.replace(/\[\d+\]/g, "[]"); fields.set(f, (fields.get(f) ?? 0) + 1); }
  return {
    same: diffs.length === 0, a: A.meta, b: B.meta, masked: mask.size, entitiesCompared: comparedTags.size, entitiesDiffering: differingTags.size,
    entityStatesCompared: compared, entityStatesDiffering: entitiesDiffering, blocksCompared: Object.keys(A.blocks).length, blockDiffs, maxPosDelta,
    kindsDiffering: Object.fromEntries(kindsDiffering), differingTags: [...differingTags],
    fieldsDiffering: Object.fromEntries([...fields.entries()].sort((x, y) => y[1] - x[1]).slice(0, 20)), examples: diffs.slice(0, 12),
  };
}

function printCompare(label: string, c: ReturnType<typeof compare>) {
  console.log(`${label}: ${c.same ? "SAME" : "DIFFERENT"} — ${c.entitiesDiffering}/${c.entitiesCompared} entities differ (${c.masked} masked), ${c.blockDiffs}/${c.blocksCompared} blocks differ, max |Δpos| ${c.maxPosDelta.toPrecision(3)}`);
  if (!c.same) {
    console.log(`  kinds: ${JSON.stringify(c.kindsDiffering)}  fields: ${JSON.stringify(c.fieldsDiffering).slice(0, 300)}`);
    for (const d of c.examples.slice(0, 4)) console.log(`  ${d.where} ${d.field}: ${JSON.stringify(d.a)} vs ${JSON.stringify(d.b)}`);
  }
}

const maskFile = (t: Target) => join(ROOT, "results", `oracle-mask-${t.id}.json`); // committed input, read from the checkout
const loadMask = (t: Target) => new Set<string>(existsSync(maskFile(t)) ? JSON.parse(readFileSync(maskFile(t), "utf8")).masked : []);

// ---------------- main ----------------
// Only when run as a tool: tools/warmstart imports the course and the comparison.
if (import.meta.main) {
  const { values: a, positionals } = parseArgs({
    allowPositionals: true,
    options: { target: { type: "string", default: "vanilla-1.21.1" }, agent: { type: "string" }, "jvm-arg": { type: "string", multiple: true, default: [] }, name: { type: "string", default: "stock" }, eps: { type: "string", default: "0.03" }, heap: { type: "string" } /* MB: a smaller heap for smoke checks on small runners */, "no-wait": { type: "boolean", default: false } },
  });
  const cmd = positionals[0];
  const usage = "usage: oracle.ts run|compare|prove [--target T]";
  const target = () => { const t = TARGETS[a.target!]; return t && a.heap ? { ...t, heapMb: Number(a.heap) } : t; };
  await main(`oracle-${cmd ?? "usage"}`, () => {
    if (!["run", "compare", "prove"].includes(cmd)) throw new Error(usage);
    const t = target();
    if (!t) throw new Error(`unknown target ${a.target}; targets: ${Object.keys(TARGETS).join(", ")}`);
    if (cmd === "compare") return { files: positionals.slice(1, 3).map((f) => ({ path: f, what: "snapshot", fix: "run oracle.ts run first" })) };
    return { vanilla: [t.mc], jdks: [17, javaForMc(t.mc)], diskGb: 2, memGb: Math.ceil(t.heapMb / 1024) + 2 };
  }, async (r) => {
    run = r;
    const t = target()!;
    const nw = a["no-wait"]!;
    if (cmd === "run") await runOracle(t, a.name!, a.agent, a["jvm-arg"]!, nw);
    else if (cmd === "compare") { const c = compare(positionals[1], positionals[2], loadMask(t)); printCompare("compare", c); return c.same ? 0 : 1; }
    else if (cmd === "prove") {
      // 1) learn which entities stock itself does not reproduce (stock-1 vs stock-2), 2) check that mask on a held-out
      // third stock run, 3) the injected collision bug must still show on what remains.
      const inject = await agentJar("inject", "mchyper.inject.Inject", [await asmJar()]);
      const s1 = await runOracle(t, "stock-1", undefined, [], nw);
      const s2 = await runOracle(t, "stock-2", undefined, [], nw);
      const s3 = await runOracle(t, "stock-3", undefined, [], nw);
      const bug = await runOracle(t, `bug-eps${a.eps}`, `${inject}=eps=${a.eps}`, [], nw);
      const learn = compare(s1, s2);
      const mask = new Set(learn.differingTags);
      const held1 = compare(s1, s3, mask), held2 = compare(s2, s3, mask), caught = compare(s1, bug, mask), caughtRaw = compare(s1, bug);
      printCompare("stock-1 vs stock-2 (learn noise)", learn);
      printCompare("stock-1 vs stock-3 (held out, masked)", held1);
      printCompare("stock-2 vs stock-3 (held out, masked)", held2);
      printCompare(`stock-1 vs bug eps=${a.eps} (masked)`, caught);
      const verdict = held1.same && held2.same && !caught.same ? "PROVEN" : "NOT PROVEN";
      console.log(`oracle ${verdict}: ${caught.entitiesCompared} deterministic entities + ${caught.blocksCompared} blocks; held-out stock ${held1.same && held2.same ? "passes" : "FAILS"}, injected bug ${caught.same ? "MISSED" : `caught (${caught.entitiesDiffering} entities)`}`);
      const day = new Date().toISOString().slice(0, 10);
      writeFileSync(maskFile(t), JSON.stringify({ target: t.id, learnedFrom: [learn.a.id, learn.b.id], masked: [...mask].sort(), kinds: learn.kindsDiffering }, null, 1) + "\n");
      const file = join(RESULTS, `oracle-proof-${t.id}-${day}-eps${a.eps}.jsonl`);
      const strip = (c: any) => ({ ...c, differingTags: c.differingTags.length });
      writeFileSync(file, [{ type: "oracle-proof", target: t.id, verdict, eps: Number(a.eps), snapshotsTicks: SNAPS }, { type: "learn", ...strip(learn) }, { type: "held-out-1", ...strip(held1) }, { type: "held-out-2", ...strip(held2) }, { type: "bug-masked", ...strip(caught) }, { type: "bug-unmasked", ...strip(caughtRaw) }].map((x) => JSON.stringify(x)).join("\n") + "\n");
      log(`wrote ${file}`);
      return verdict === "PROVEN" ? 0 : 1;
    }
  });
}
