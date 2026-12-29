// Bench targets (server versions/loaders) and scenarios (bots, entities, timing). Add a target or scenario here only.
// A pack target is dynamic: `--target pack:<dir>` or `--target pack:<name>=<url>` (the chunks.ts spellings) resolves
// through tools/lib/pack.ts to whatever server folder that names — loader and Minecraft version come from the pack's
// own loader args file, never from its name.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { resolvePack, packLaunchInfo } from "./lib/pack.ts";
import type { BaseSpec } from "./base/plan.ts";

export interface Target {
  id: string;
  loader: "vanilla" | "forge" | "neoforge";
  mc: string;
  forge?: string;
  protocol: string; // key in tools/bot/packets.json
  java: number;
  heapMb: number;
  mods?: string; // Modrinth lock file in tools/targets/ (static targets); for packs, the pack spec (world-template hash input)
  seed: string;
  pack?: string; // pack targets only: the argument after `pack:`
  packSrc?: string; // pack targets only: the resolved installed server folder
}

/** A bench target by name (`vanilla-1.21.1`) or pack spec (`pack:<dir>`, `pack:<name>=<url>`). Pack targets fail
 * closed: a tweaker-era (pre-1.13) Forge pack has no forceload/datapack scenario support, and a pack whose Minecraft
 * version or bot protocol table cannot be determined is not guessed at. */
export async function resolveTarget(spec: string, opts: { java?: number } = {}): Promise<Target> {
  const known = TARGETS[spec];
  if (known) return known;
  if (!spec.startsWith("pack:")) throw new Error(`unknown target ${spec}; targets: ${Object.keys(TARGETS).join(", ")}, or pack:<dir> / pack:<name>=<url>`);
  const arg = spec.slice("pack:".length);
  if (!arg) throw new Error("pack target needs a server folder or <name>=<url>: pack:<dir> / pack:<name>=<url>");
  const src = await resolvePack(arg, { java: opts.java });
  const info = await packLaunchInfo(src, { java: opts.java });
  if (info.gen !== "forceload") throw new Error(`${spec}: tweaker-era Forge packs have no forceload / execute-if-loaded, so bench scenarios cannot run on them (chunks.ts /forge-gen packs are not bench targets)`);
  if (!info.mc) throw new Error(`${spec} (${src}): cannot determine the Minecraft version (no --fml.mcVersion in the loader args file and no minecraft server jar under libraries/); refusing to guess a bot protocol`);
  if (!Object.hasOwn(JSON.parse(readFileSync(join(import.meta.dir, "bot", "packets.json"), "utf8")), info.mc))
    throw new Error(`${spec}: no bot packet table for Minecraft ${info.mc} (run bun tools/bot/gen-packets.ts ${info.mc} first)`);
  const id = `pack-${info.labelBase.replace(/[^A-Za-z0-9._-]+/g, "-")}`;
  return { id, loader: info.loader, mc: info.mc, protocol: info.mc, java: info.javaMajor, heapMb: info.heapMb ?? 8192, seed: "mchyper", pack: arg, packSrc: src, mods: `pack:${arg}` };
}

export const TARGETS: Record<string, Target> = {
  "vanilla-1.21.1": { id: "vanilla-1.21.1", loader: "vanilla", mc: "1.21.1", protocol: "1.21.1", java: 21, heapMb: 6144, seed: "mchyper" },
  "forge-1.20.1": { id: "forge-1.20.1", loader: "forge", mc: "1.20.1", forge: "47.4.28", protocol: "1.20.1", java: 17, heapMb: 8192, mods: "forge-1.20.1.mods.json", seed: "mchyper" },
};

export interface Scenario {
  id: string;
  bots: number;
  entitiesPerGroup: number; // summoned (persistent) on top of whatever the world spawns naturally
  farm?: { pens: number; perPen: number; penSize: number; y: number }; // per base: walled pens on a sky platform, crammed
  gamerules?: Record<string, string | number | boolean>;
  // a lived-in base (tools/base/plan.ts) built into the template world at the first group's centre, force-loaded, with
  // scripted player actions while measuring; sizes are knobs (bench.ts --base pipes=4000,drawers=1700,...)
  base?: BaseSpec;
  groups: { cx: number; cz: number }[];
  radii: number[];
  flyY: number;
  speed: number; // blocks per tick along the circle
  warmupS: number;
  measureS: number;
  // Lock-step: every bot takes one step a server tick, over land that is loaded before anyone moves, and the run measures this
  // many ticks after `warmup` more. A slow side and a fast side then get the same moves, chunks and mob ticks; what differs is what they cost.
  steps?: { warmup: number; measure: number };
  // Straight away from each other over land nobody has seen, instead of in circles. A lock-step run then ends once every bot has all the land around it.
  away?: boolean;
}

// Four bases 1 km apart: each bot circles one base, so chunks keep streaming and every base stays loaded.
const GROUPS = [{ cx: 0, cz: 0 }, { cx: 1024, cz: 0 }, { cx: 0, cz: 1024 }, { cx: 1024, cz: 1024 }];
const RADII = [24, 48, 72, 96];

export const SCENARIOS: Record<string, Scenario> = {
  // the smallest real case (CI, tools/job.ts smoke recipes): one base, 2 bots, seconds of measuring
  smoke: { id: "smoke", bots: 2, entitiesPerGroup: 20, groups: [{ cx: 0, cz: 0 }], radii: [16], flyY: 150, speed: 0.5, warmupS: 5, measureS: 10 },
  idle: { id: "idle", bots: 0, entitiesPerGroup: 0, groups: GROUPS, radii: RADII, flyY: 150, speed: 0.5, warmupS: 30, measureS: 60 },
  load: { id: "load", bots: 20, entitiesPerGroup: 0, groups: GROUPS, radii: RADII, flyY: 150, speed: 0.5, warmupS: 30, measureS: 90 },
  heavy: { id: "heavy", bots: 80, entitiesPerGroup: 1300, groups: GROUPS, radii: RADII, flyY: 150, speed: 0.5, warmupS: 45, measureS: 120 },
  // Many players' worth of tracking, mobs and chunk sending around one base, on normal threads and the real clock; small enough that a 66-mod server boots, warms and is measured in one go.
  crowd: { id: "crowd", bots: 20, entitiesPerGroup: 1300, groups: [{ cx: 0, cz: 0 }], radii: RADII, flyY: 150, speed: 0.5, warmupS: 0, measureS: 0, steps: { warmup: 60, measure: 300 } },
  // Six players exploring: what making new land costs a server, and how long players wait for it.
  explore: { id: "explore", bots: 6, entitiesPerGroup: 0, groups: [{ cx: 0, cz: 0 }], radii: [24], flyY: 150, speed: 1, warmupS: 0, measureS: 0, steps: { warmup: 60, measure: 300 }, away: true },
  // Track 2's question: do getEntities / push dominate when mobs are crammed? 4 bases x 8 pens (3x3) x 150 animals on a
  // sky platform at y=200, 20 bots drifting slowly above them. maxEntityCramming 0 keeps pens full (a common farm-server setting).
  farm: { id: "farm", bots: 20, entitiesPerGroup: 0, farm: { pens: 8, perPen: 150, penSize: 3, y: 200 }, gamerules: { maxEntityCramming: 0 }, groups: GROUPS, radii: RADII, flyY: 215, speed: 0.1, warmupS: 45, measureS: 90 },
  // What real ATM10 servers lag from (docs/real-lag.md): a built base. Pipez network (A), Functional Storage drawer wall
  // behind an AE2 storage bus with an import bus holding an item that fits nowhere (B), mobs and dropped gear (E), with a
  // pipe placed and broken at the network's far end, an AE2 insert and a bot right-clicking the controller in turn.
  // 10 bots circle above it; the base is force-loaded, as a chunk loader keeps a real one ticking.
  "lived-in": {
    id: "lived-in", bots: 10, entitiesPerGroup: 0, groups: [{ cx: 0, cz: 0 }], radii: [32, 64, 96], flyY: 240, speed: 0.3, warmupS: 60, measureS: 180,
    base: { y: 200, pipes: 2000, extractors: 150, destinations: 300, drawers: 800, mobs: 800, items: 2500, actions: { everyS: 4, windowS: 3 } },
  },
};

/** The summoned mix per group (vanilla ids every version 1.14+ has): passive herds, persistent hostiles, villagers. */
export const ENTITY_MIX: [string, number, string][] = [
  ["cow", 0.18, ""], ["sheep", 0.18, ""], ["pig", 0.14, ""], ["chicken", 0.14, ""],
  ["husk", 0.1, "{PersistenceRequired:1b}"], ["spider", 0.08, "{PersistenceRequired:1b}"], ["creeper", 0.08, "{PersistenceRequired:1b}"],
  ["villager", 0.1, "{PersistenceRequired:1b}"],
];
