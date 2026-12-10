// Bench targets (server versions/loaders) and scenarios (bots, entities, timing). Add a target or scenario here only.
export interface Target {
  id: string;
  loader: "vanilla" | "forge";
  mc: string;
  forge?: string;
  protocol: string; // key in tools/bot/packets.json
  java: number;
  heapMb: number;
  mods?: string; // Modrinth lock file in tools/targets/
  seed: string;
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
  groups: { cx: number; cz: number }[];
  radii: number[];
  flyY: number;
  speed: number; // blocks per tick along the circle
  warmupS: number;
  measureS: number;
}

// Four bases 1 km apart: each bot circles one base, so chunks keep streaming and every base stays loaded.
const GROUPS = [{ cx: 0, cz: 0 }, { cx: 1024, cz: 0 }, { cx: 0, cz: 1024 }, { cx: 1024, cz: 1024 }];
const RADII = [24, 48, 72, 96];

export const SCENARIOS: Record<string, Scenario> = {
  idle: { id: "idle", bots: 0, entitiesPerGroup: 0, groups: GROUPS, radii: RADII, flyY: 150, speed: 0.5, warmupS: 30, measureS: 60 },
  load: { id: "load", bots: 20, entitiesPerGroup: 0, groups: GROUPS, radii: RADII, flyY: 150, speed: 0.5, warmupS: 30, measureS: 90 },
  heavy: { id: "heavy", bots: 80, entitiesPerGroup: 1300, groups: GROUPS, radii: RADII, flyY: 150, speed: 0.5, warmupS: 45, measureS: 120 },
  // Track 2's question: do getEntities / push dominate when mobs are crammed? 4 bases x 8 pens (3x3) x 150 animals on a
  // sky platform at y=200, 20 bots drifting slowly above them. maxEntityCramming 0 keeps pens full (a common farm-server setting).
  farm: { id: "farm", bots: 20, entitiesPerGroup: 0, farm: { pens: 8, perPen: 150, penSize: 3, y: 200 }, gamerules: { maxEntityCramming: 0 }, groups: GROUPS, radii: RADII, flyY: 215, speed: 0.1, warmupS: 45, measureS: 90 },
};

/** The summoned mix per group (vanilla ids every version 1.14+ has): passive herds, persistent hostiles, villagers. */
export const ENTITY_MIX: [string, number, string][] = [
  ["cow", 0.18, ""], ["sheep", 0.18, ""], ["pig", 0.14, ""], ["chicken", 0.14, ""],
  ["husk", 0.1, "{PersistenceRequired:1b}"], ["spider", 0.08, "{PersistenceRequired:1b}"], ["creeper", 0.08, "{PersistenceRequired:1b}"],
  ["villager", 0.1, "{PersistenceRequired:1b}"],
];
