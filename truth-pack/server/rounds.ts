// The rounds of play the pack holds. A round is one or more sessions on one world, the server
// stopped and started between them; a session is one client, or two at once.
/** `commands`: what commands answer is asked for. Elsewhere they only set the scene. */
export type Round = { world: "base" | "flat" | "unlit" | "new"; sessions: string[][]; chunks?: boolean; join?: boolean; saves?: boolean; socket?: boolean; commands?: boolean };

const once = (mode: string): Round => ({ world: "base", sessions: [[mode]] });
const reopened = (mode: string, verify = "verify"): Round => ({ world: "base", sessions: [[mode], [verify]], saves: true });

export const ROUNDS: Record<string, Round> = {
  join: { world: "base", sessions: [["world"]], chunks: true, join: true },
  light: { world: "unlit", sessions: [["settle"], ["world"]], chunks: true },
  terrain: { world: "new", sessions: [["world"]], chunks: true },
  flat: { world: "flat", sessions: [["flat-build"], ["flat"]], chunks: true },
  move: once("move"),
  play: reopened("play"),
  craft: reopened("craft"),
  smith: reopened("smith"),
  books: reopened("books"),
  nether: reopened("nether", "verify-nether"),
  end: reopened("end", "verify-end"),
  portal: once("portal"),
  rules: { world: "flat", sessions: [["rules"]], commands: true },
  // Played over TCP and RCON in real time; every other round is played in memory, as fast as it goes.
  socket: { world: "base", sessions: [["socket"]], socket: true, commands: true },
  duo: { world: "base", sessions: [["duo-a", "duo-b"]] },
  ...Object.fromEntries(["gear", "mobs", "blows", "shield", "hands", "linger", "crossbow", "trident", "survival", "redstone", "comparator", "fluids",
    "inventory", "animals", "farm", "build", "sleep"].map((mode) => [mode, once(mode)])),
};

export const PLAYERS = ["StockBot", "StockPal"];

/** How every server folder is set up, stock's when it was recorded and MC Hyper's when it is scored. */
export const PROPERTIES: Record<string, string> = {
  "view-distance": "4", "simulation-distance": "4", difficulty: "peaceful", gamemode: "survival", "spawn-protection": "0",
  "online-mode": "false", "enforce-secure-profile": "false", "level-seed": "1211", motd: "truth", "max-players": "20", "allow-flight": "true",
};
