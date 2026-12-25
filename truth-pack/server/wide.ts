// The rounds beyond vanilla 1.21.1: other releases, clients of other releases, modded and plugin servers.
export type Family = "versions" | "clients" | "mods" | "plugins";
/** `stack` is the server's folder (stacks.json). A client round has no recording of its own: `of` names the
 * round whose player it plays into the 1.21.1 folder, asking only for what that release and 1.21.1 both do. */
export type Wide = { family: Family; stack: string; client: string; script: "vanilla" | "modded" | "plugins"; sessions: 1 | 2; of?: string };

const RELEASES = ["1.8.9", "1.12.2", "1.16.5", "1.18.2", "1.20.1", "1.21.1", "1.21.4", "1.21.11", "26.4.1"];
export const HOME = "1.21.1";
const dashed = (v: string) => v.replaceAll(".", "-");
export const versionRound = (v: string) => `version-${dashed(v)}`;

export const WIDE: Record<string, Wide> = {
  ...Object.fromEntries(RELEASES.map((v): [string, Wide] => [versionRound(v), { family: "versions", stack: `vanilla-${v}`, client: v, script: "vanilla", sessions: 2 }])),
  ...Object.fromEntries(RELEASES.filter((v) => v !== HOME).map((v): [string, Wide] => [`client-${dashed(v)}`, { family: "clients", stack: `vanilla-${HOME}`, client: v, script: "vanilla", sessions: 2, of: versionRound(v) }])),
  fabric: { family: "mods", stack: "fabric-1.21.1", client: HOME, script: "modded", sessions: 2 },
  // The few mods door two starts with.
  "fabric-few": { family: "mods", stack: "fabric-few-1.21.1", client: HOME, script: "modded", sessions: 2 },
  neoforge: { family: "mods", stack: "neoforge-1.21.1", client: HOME, script: "modded", sessions: 2 },
  forge: { family: "mods", stack: "forge-1.20.1", client: "1.20.1", script: "modded", sessions: 2 },
  paper: { family: "plugins", stack: "paper-1.21.1", client: HOME, script: "plugins", sessions: 2 },
};

/** A wide round's server settings; the flat world's name changed twice. */
export const settings = (protocol: number, family: Family): Record<string, string | number | boolean> => ({
  "level-type": protocol < 393 ? "FLAT" : protocol < 759 ? "flat" : "minecraft\\:flat", "generate-structures": false, "level-seed": 1211, "view-distance": 4, "simulation-distance": 4,
  difficulty: "easy", // Grief Prevention lets nobody build on unclaimed land of a creative server.
  gamemode: family === "plugins" ? "survival" : "creative", "spawn-protection": 0, "spawn-monsters": false, "spawn-animals": false, "spawn-npcs": false, "online-mode": false, "enforce-secure-profile": false,
  "allow-flight": true, motd: "truth", "max-players": 20, "network-compression-threshold": -1, "max-tick-time": -1, "enable-command-block": false,
});
