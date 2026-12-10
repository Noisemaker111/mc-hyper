// World preparation for bench runs: a pregenerated template world per (target, seed, layout), copied fresh into every run,
// plus the bench datapack (one function per base that summons the scenario's entities on the surface in a fixed grid).
import { existsSync, mkdirSync, rmSync, cpSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { createHash } from "node:crypto";
import { ENTITY_MIX, type Scenario, type Target } from "../targets.ts";
import type { Rcon } from "./server.ts";

export const VIEW = 10;

export function layoutKey(t: Target, s: Scenario) {
  const h = createHash("sha1").update(JSON.stringify({ seed: t.seed, groups: s.groups, r: Math.max(...s.radii), view: VIEW, mods: t.mods ?? "" })).digest("hex");
  return `${t.id}-${h.slice(0, 10)}`;
}

/** Chunk area (inclusive) a base needs: everything any bot on its largest circle can see, plus 2 chunks. */
export function baseArea(s: Scenario, g: { cx: number; cz: number }) {
  const r = Math.max(...s.radii) + 16 * (VIEW + 2);
  return { x0: (g.cx - r) >> 4, z0: (g.cz - r) >> 4, x1: (g.cx + r) >> 4, z1: (g.cz + r) >> 4 };
}

/** forceload add for an area, split into <=256-chunk tiles (the command's limit). */
export function forceloadCmds(a: { x0: number; z0: number; x1: number; z1: number }, verb: "add" | "remove") {
  const out: string[] = [];
  for (let x = a.x0; x <= a.x1; x += 16)
    for (let z = a.z0; z <= a.z1; z += 16)
      out.push(`forceload ${verb} ${x * 16} ${z * 16} ${Math.min(a.x1, x + 15) * 16} ${Math.min(a.z1, z + 15) * 16}`);
  return out;
}

/** Waits until every chunk in the area answers `execute if loaded` (rcon), checking a shrinking set. */
export async function waitLoaded(rcon: Rcon, a: { x0: number; z0: number; x1: number; z1: number }, timeoutMs: number, log: (m: string) => void) {
  const todo: [number, number][] = [];
  for (let x = a.x0; x <= a.x1; x++) for (let z = a.z0; z <= a.z1; z++) todo.push([x, z]);
  const t0 = Date.now();
  let i = 0, lastLog = 0;
  while (i < todo.length) {
    const [x, z] = todo[i];
    if (/passed/i.test(await rcon.cmd(`execute if loaded ${x * 16 + 8} 64 ${z * 16 + 8}`))) { i++; continue; }
    if (Date.now() - t0 > timeoutMs) throw new Error(`chunks still not loaded after ${timeoutMs} ms: ${i}/${todo.length}`);
    if (Date.now() - lastLog > 10_000) { log(`  loaded ${i}/${todo.length} chunks`); lastLog = Date.now(); }
    await Bun.sleep(250);
  }
}

/** Datapack: function mchyper:spawn summons the scenario's mix in a grid on the surface around the execution position. */
export function writeDatapack(worldDir: string, s: Scenario) {
  const root = join(worldDir, "datapacks", "mchyper");
  rmSync(root, { recursive: true, force: true });
  const n = s.entitiesPerGroup;
  const lines: string[] = [];
  if (n > 0) {
    const side = Math.ceil(Math.sqrt(n));
    const spacing = 4;
    let i = 0;
    // deterministic interleave: entity k gets the type whose cumulative share covers (k * golden) mod 1
    for (let gx = 0; gx < side && i < n; gx++)
      for (let gz = 0; gz < side && i < n; gz++, i++) {
        const u = (i * 0.6180339887) % 1;
        let acc = 0, pick = ENTITY_MIX[0];
        for (const m of ENTITY_MIX) { acc += m[1]; if (u < acc) { pick = m; break; } }
        const dx = (gx - side / 2) * spacing, dz = (gz - side / 2) * spacing;
        const nbt = pick[2] ? pick[2].replace(/}$/, ",Tags:[\"mhb\"]}") : "{Tags:[\"mhb\"]}";
        lines.push(`execute positioned ~${dx} 0 ~${dz} positioned over motion_blocking_no_leaves run summon minecraft:${pick[0]} ~ ~ ~ ${nbt}`);
      }
  }
  for (const dir of ["function", "functions"]) {
    mkdirSync(join(root, "data", "mchyper", dir), { recursive: true });
    writeFileSync(join(root, "data", "mchyper", dir, "spawn.mcfunction"), lines.join("\n") + "\n");
  }
  writeFileSync(join(root, "pack.mcmeta"), JSON.stringify({ pack: { pack_format: 15, supported_formats: [15, 99], description: "mc-hyper bench" } }));
}

export function copyWorld(template: string, dest: string) {
  rmSync(dest, { recursive: true, force: true });
  cpSync(template, dest, { recursive: true });
}

export const templateDir = (cache: string, key: string) => join(cache, "worlds", key);
export const hasTemplate = (dir: string) => existsSync(join(dir, "world", "level.dat")) && existsSync(join(dir, "READY"));
