// Parity oracle: does a server behave exactly like stock? A deterministic physics course (superflat, frozen randomness,
// every entity summoned in one tick, full entity NBT captured at fixed tick offsets by scheduled functions) is run twice
// and compared bit for bit: entity state at each snapshot plus every block of the course after it settles.
//   bun tools/oracle.ts run --target T [--agent J] [--jvm-arg X]... [--name N]        -> .runs/oracle/<id>/snap.json
//   bun tools/oracle.ts compare A.json B.json                                          -> exit 1 on any difference
//   bun tools/oracle.ts prove --target T   stock vs stock must pass, stock vs injected collision bug must fail; writes results/
import { parseArgs } from "node:util";
import { mkdirSync, writeFileSync, readFileSync, readdirSync, existsSync, rmSync } from "node:fs";
import { join, basename } from "node:path";
import { $ } from "bun";
import { TARGETS, type Target } from "./targets.ts";
import { ROOT, agentJar, asmJar } from "./lib/fetch.ts";
import { runCleanups } from "./lib/server.ts";
import { prepareServer, startServer, waitForQuietBox } from "./lib/launch.ts";
import { readNbtFile, readRegion, sectionBlocks } from "./lib/nbt.ts";

const log = (m: string) => console.error(`[oracle ${new Date().toLocaleTimeString("en-US", { hour12: false })}] ${m}`);
const OUT = join(ROOT, ".runs", "oracle");
const SNAPS = [1, 5, 20, 60, 120, 200];
const Y0 = -60; // first air layer above the default superflat (grass at -61)

// ---------------- the course ----------------
// Lanes run +X on slippery floors into walls; a gap lane tests fit (0.6-wide passes a 1-wide hole, 0.9 does not);
// a drop field lands bodies and falling blocks on partial shapes; a crowd field pushes boxes against each other.
function courseBuild(): string[] {
  const c: string[] = [];
  const y = Y0, f = Y0 - 1;
  c.push(`fill -2 ${f} -2 50 ${f} 60 minecraft:smooth_stone`, `fill -2 ${y} -2 50 ${y + 8} 60 minecraft:air`);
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
  const tag = () => `Tags:["p","p${n++}"]`;
  const mob = `NoAI:1b,Silent:1b,PersistenceRequired:1b,Rotation:[0f,0f]`;
  const kinds = [
    ["armor_stand", "Rotation:[0f,0f]"], ["item", `Item:{id:"minecraft:cobblestone",Count:1b,count:1},PickupDelay:32767s,Age:-32768s,Rotation:[0f,0f]`],
    ["minecart", "Rotation:[0f,0f]"], ["boat", "Rotation:[-90f,0f]"], ["falling_block", `BlockState:{Name:"minecraft:sand"},Time:1,Rotation:[0f,0f]`],
    ["pig", mob], ["zombie", mob], ["slime", `${mob},Size:0`], ["chicken", mob], ["arrow", "pickup:0b,Rotation:[0f,0f]"],
  ];
  const speeds = [0.3, 0.8, 1.6, 3.2];
  // lanes A and B: each kind at each speed, spread across the lane width
  for (const [lz, label] of [[3, "A"], [11, "B"]] as const)
    kinds.forEach(([k, nbt], ki) => speeds.forEach((v, si) => {
      const x = 3 + si * 0.37, z = lz + (ki % 4) * 0.9 + 0.13;
      out.push(`summon minecraft:${k} ${x.toFixed(2)} ${Y0 + (k === "arrow" ? 0.6 : 0.05)} ${z.toFixed(2)} {${nbt},Motion:[${v}d,0d,0d],${tag()}}`);
    }));
  // lane C: who fits through the 1-wide hole at x=30, z=20 (zombie 0.6 wide, pig 0.9, armor stand 0.5, minecart 0.98)
  for (const [k, nbt] of [["zombie", mob], ["pig", mob], ["armor_stand", "Rotation:[0f,0f]"], ["minecart", "Rotation:[0f,0f]"], ["chicken", mob]])
    for (const dz of [-0.05, 0, 0.05]) out.push(`summon minecraft:${k} 4 ${Y0 + 0.05} ${(20.5 + dz).toFixed(2)} {${nbt},Motion:[1.2d,0d,0d],${tag()}}`);
  // drop field: bodies and falling blocks dropped from 9 blocks onto each shape at three offsets
  const droppers = [["armor_stand", "Rotation:[0f,0f]"], ["falling_block", `BlockState:{Name:"minecraft:gravel"},Time:1`], ["pig", mob], ["item", `Item:{id:"minecraft:stone",Count:1b,count:1},PickupDelay:32767s,Rotation:[0f,0f]`], ["slime", `${mob},Size:1`]];
  for (let col = 0; col < 20; col++)
    droppers.forEach(([k, nbt], di) => [0.2, 0.5, 0.85].forEach((off, oi) => {
      out.push(`summon minecraft:${k} ${(2 + col * 2 + off).toFixed(2)} ${Y0 + 9} ${(28 + di * 3 + oi * 0.9).toFixed(2)} {${nbt},${tag()}}`);
    }));
  // crowd pit: 16 pigs in a 4x4 pit, all starting almost on top of each other
  for (let i = 0; i < 16; i++) out.push(`summon minecraft:pig ${(46 + (i % 4) * 0.01).toFixed(2)} ${Y0 + 0.05} ${(46 + Math.floor(i / 4) * 0.01).toFixed(2)} {${mob},${tag()}}`);
  // water channel: items and armor stands carried into the wall at x=30
  for (let i = 0; i < 6; i++) out.push(`summon minecraft:item ${4 + i * 0.5} ${Y0 + 0.2} 51.5 {Item:{id:"minecraft:oak_log",Count:1b,count:1},PickupDelay:32767s,Rotation:[0f,0f],${tag()}}`);
  return out;
}

function writeOraclePack(worldDir: string) {
  const root = join(worldDir, "datapacks", "mchyper_oracle");
  rmSync(root, { recursive: true, force: true });
  const fns: Record<string, string[]> = {
    build: courseBuild(),
    spawn: [...courseEntities(), ...SNAPS.map((t) => `schedule function mchyper:snap${t} ${t}t`)],
  };
  for (const t of SNAPS) fns[`snap${t}`] = [`data modify storage mchyper:snap t${t} set value []`, `execute as @e[tag=p] run data modify storage mchyper:snap t${t} append from entity @s`];
  for (const dir of ["function", "functions"]) {
    mkdirSync(join(root, "data", "mchyper", dir), { recursive: true });
    for (const [k, lines] of Object.entries(fns)) writeFileSync(join(root, "data", "mchyper", dir, `${k}.mcfunction`), lines.join("\n") + "\n");
  }
  writeFileSync(join(root, "pack.mcmeta"), JSON.stringify({ pack: { pack_format: 15, supported_formats: [15, 99], description: "mc-hyper parity oracle" } }));
  return fns.spawn.length - SNAPS.length;
}

// ---------------- one oracle run ----------------
async function runOracle(t: Target, name: string, agent: string | undefined, jvmArgs: string[], noWait: boolean) {
  const prep = await prepareServer(t);
  await waitForQuietBox(log, noWait);
  const id = `${new Date().toISOString().replace(/[-:]/g, "").replace(/\..*/, "").replace("T", "-")}-${t.id}-${name}`;
  const dir = join(OUT, id);
  mkdirSync(join(dir, "world", "datapacks"), { recursive: true });
  const nEnt = writeOraclePack(join(dir, "world"));
  const s = await startServer({
    id: `oracle-${id}`, t, prep, dir, probeOut: join(dir, "probe.jsonl"), cpus: 4,
    extraJvm: [...(agent ? [`-javaagent:${agent}`] : []), ...jvmArgs],
    properties: { "level-type": "minecraft:flat", "generate-structures": false, "spawn-monsters": false, "spawn-animals": false, "spawn-npcs": false, "view-distance": 4, "simulation-distance": 4, "region-file-compression": "deflate" },
  });
  try {
    const rc = s.rcon!;
    for (const g of ["doMobSpawning false", "randomTickSpeed 0", "doDaylightCycle false", "doWeatherCycle false", "doFireTick false", "doPatrolSpawning false", "doTraderSpawning false", "doInsomnia false", "doWardenSpawning false"]) await rc.cmd(`gamerule ${g}`);
    log(`${id}: ${await rc.cmd("forceload add -16 -16 63 63")}`);
    for (let i = 0; i < 600 && !/passed/.test(await rc.cmd("execute if loaded 56 0 56")); i++) await Bun.sleep(100);
    log(`build: ${(await rc.cmd("function mchyper:build")).trim()}`);
    // let water and gravity blocks settle before the course starts: 100 ticks, counted by a scheduled function
    await rc.cmd("schedule function mchyper:spawn 100t");
    for (let i = 0; i < 1200 && !/passed/.test(await rc.cmd(`execute if data storage mchyper:snap t${SNAPS.at(-1)}`)); i++) await Bun.sleep(100);
    const settle = 60; // ticks after the last snapshot before blocks are read (falling blocks have landed)
    await Bun.sleep(settle * 50 + 1000);
    await rc.cmd("save-all flush");
  } finally {
    await s.stop();
  }
  const storage = join(dir, "world", "data", "command_storage_mchyper.dat");
  if (!existsSync(storage)) throw new Error(`no snapshot storage in ${dir}; see ${join(dir, "console.log")}`);
  const snap = snapshot(dir);
  snap.meta = { id, target: t.id, name, agent: agent ? basename(agent) : null, jvmArgs, summoned: nEnt };
  writeFileSync(join(dir, "snap.json"), JSON.stringify(snap, (_k, v) => (typeof v === "bigint" ? `${v}L` : ArrayBuffer.isView(v) ? Array.from(v as any, (x: any) => (typeof x === "bigint" ? `${x}L` : x)) : v)));
  rmSync(join(dir, "libraries"), { force: true, recursive: true });
  rmSync(join(dir, "mods"), { force: true, recursive: true });
  log(`snapshot: ${Object.keys(snap.entities).length} snapshots, ${Object.values<any>(snap.entities).at(-1) ? Object.keys(Object.values<any>(snap.entities).at(-1)).length : 0} entities at t${SNAPS.at(-1)}, ${Object.keys(snap.blocks).length} non-air blocks -> ${join(dir, "snap.json")}`);
  return join(dir, "snap.json");
}

function snapshot(dir: string): any {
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

function flatten(o: any, prefix = "", out: Record<string, any> = {}) {
  if (o && typeof o === "object" && !Array.isArray(o)) { for (const [k, v] of Object.entries(o)) if (!IGNORE.has(k)) flatten(v, prefix ? `${prefix}.${k}` : k, out); }
  else if (Array.isArray(o)) o.forEach((v, i) => flatten(v, `${prefix}[${i}]`, out));
  else out[prefix] = o;
  return out;
}

export function compare(aFile: string, bFile: string) {
  const A = JSON.parse(readFileSync(aFile, "utf8")), B = JSON.parse(readFileSync(bFile, "utf8"));
  const diffs: { where: string; field: string; a: any; b: any }[] = [];
  let maxPosDelta = 0, entitiesDiffering = 0, compared = 0;
  for (const snapKey of new Set([...Object.keys(A.entities), ...Object.keys(B.entities)])) {
    const ea = A.entities[snapKey] ?? {}, eb = B.entities[snapKey] ?? {};
    for (const tag of new Set([...Object.keys(ea), ...Object.keys(eb)])) {
      compared++;
      if (!ea[tag] || !eb[tag]) { diffs.push({ where: `${snapKey}/${tag}`, field: "(exists)", a: !!ea[tag], b: !!eb[tag] }); entitiesDiffering++; continue; }
      const fa = flatten(ea[tag]), fb = flatten(eb[tag]);
      let differs = false;
      for (const k of new Set([...Object.keys(fa), ...Object.keys(fb)])) {
        if (fa[k] === fb[k]) continue;
        differs = true;
        diffs.push({ where: `${snapKey}/${tag} ${ea[tag].id}`, field: k, a: fa[k], b: fb[k] });
        if (/^Pos\[\d\]$/.test(k) && typeof fa[k] === "number" && typeof fb[k] === "number") maxPosDelta = Math.max(maxPosDelta, Math.abs(fa[k] - fb[k]));
      }
      if (differs) entitiesDiffering++;
    }
  }
  let blockDiffs = 0;
  for (const k of new Set([...Object.keys(A.blocks), ...Object.keys(B.blocks)])) if (A.blocks[k] !== B.blocks[k]) { blockDiffs++; if (blockDiffs <= 20) diffs.push({ where: `block ${k}`, field: "state", a: A.blocks[k] ?? "air", b: B.blocks[k] ?? "air" }); }
  const fields = new Map<string, number>();
  for (const d of diffs) { const f = d.field.replace(/\[\d+\]/g, "[]"); fields.set(f, (fields.get(f) ?? 0) + 1); }
  return {
    same: diffs.length === 0, a: A.meta, b: B.meta, entityStatesCompared: compared, entityStatesDiffering: entitiesDiffering, blocksCompared: Object.keys(A.blocks).length, blockDiffs, maxPosDelta,
    fieldsDiffering: Object.fromEntries([...fields.entries()].sort((x, y) => y[1] - x[1])), examples: diffs.slice(0, 12),
  };
}

function printCompare(c: ReturnType<typeof compare>) {
  console.log(`${c.same ? "SAME" : "DIFFERENT"}: ${c.a.name} vs ${c.b.name} — ${c.entityStatesDiffering}/${c.entityStatesCompared} entity states differ, ${c.blockDiffs}/${c.blocksCompared} blocks differ, max |Δpos| ${c.maxPosDelta.toPrecision(3)}`);
  if (!c.same) {
    console.log(`  fields: ${JSON.stringify(c.fieldsDiffering).slice(0, 400)}`);
    for (const d of c.examples.slice(0, 6)) console.log(`  ${d.where} ${d.field}: ${JSON.stringify(d.a)} vs ${JSON.stringify(d.b)}`);
  }
}

// ---------------- main ----------------
const { values: a, positionals } = parseArgs({
  allowPositionals: true,
  options: { target: { type: "string", default: "vanilla-1.21.1" }, agent: { type: "string" }, "jvm-arg": { type: "string", multiple: true, default: [] }, name: { type: "string", default: "stock" }, eps: { type: "string", default: "0.03" }, "no-wait": { type: "boolean", default: false } },
});
const cmd = positionals[0];
try {
  const t = TARGETS[a.target!];
  if (cmd === "run") await runOracle(t, a.name!, a.agent, a["jvm-arg"]!, a["no-wait"]!);
  else if (cmd === "compare") { const c = compare(positionals[1], positionals[2]); printCompare(c); process.exitCode = c.same ? 0 : 1; }
  else if (cmd === "prove") {
    const inject = await agentJar("inject", "mchyper.inject.Inject", [await asmJar()]);
    const s1 = await runOracle(t, "stock-1", undefined, [], a["no-wait"]!);
    const s2 = await runOracle(t, "stock-2", undefined, [], a["no-wait"]!);
    const bug = await runOracle(t, `bug-eps${a.eps}`, `${inject}=eps=${a.eps}`, [], a["no-wait"]!);
    const ss = compare(s1, s2), sb = compare(s1, bug);
    printCompare(ss); printCompare(sb);
    const verdict = ss.same && !sb.same ? "PROVEN" : "NOT PROVEN";
    console.log(`oracle ${verdict}: stock-vs-stock ${ss.same ? "passes" : "FAILS"}, injected bug ${sb.same ? "MISSED" : "caught"}`);
    const file = join(ROOT, "results", `oracle-proof-${t.id}-${new Date().toISOString().slice(0, 10)}-eps${a.eps}.jsonl`);
    writeFileSync(file, [{ type: "oracle-proof", target: t.id, verdict, eps: Number(a.eps), snapshotsTicks: SNAPS }, { type: "stock-vs-stock", ...ss }, { type: "stock-vs-bug", ...sb }].map((x) => JSON.stringify(x)).join("\n") + "\n");
    log(`wrote ${file}`);
    process.exitCode = verdict === "PROVEN" ? 0 : 1;
  } else throw new Error("usage: oracle.ts run|compare|prove");
} catch (e: any) {
  console.error(`oracle failed: ${e.stack ?? e}`);
  process.exitCode = 1;
} finally {
  await runCleanups();
}
