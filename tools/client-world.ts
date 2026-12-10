// Client bench world: the camera-path datapack (written per version's pack format) and a seeded world made by the real dedicated server.
import { cpSync, existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { inflateRawSync } from "node:zlib";
import { CACHE, IS_WIN } from "./client-fetch.ts";
import { scoped } from "./client-launch.ts";

/** One camera-path segment. Moves are per tick and relative; holds keep the camera still so meshing settles and shots compare. */
export type Seg = { name: string; ticks: number; move?: [number, number, number, number, number]; shotAt?: number; run?: string[] };

export type Path = { start: [number, number, number, number, number]; segs: Seg[] };

/** The fixed path: settle at spawn, fly 600 blocks (chunk streaming), hold, pan 270 degrees (culling), hold. */
export function benchPath(holdTicks: number): Path {
  const shot = holdTicks - 40; // two seconds before the hold ends; the harness grabs again 1.5 s later to prove it settled
  return {
    start: [0.5, 150, 0.5, 0, 20], // above the highest terrain on the path (y 133), so the view is open play-like terrain, not cave interiors
    segs: [
      { name: "settle", ticks: holdTicks * 2, shotAt: holdTicks * 2 - 40 }, // world load + first meshing of every visible section
      { name: "fly", ticks: 600, move: [0, 0, 1, 0, 0] },
      { name: "hold-far", ticks: holdTicks, shotAt: shot },
      { name: "pan", ticks: 180, move: [0, 0, 0, 1.5, 0] },
      { name: "hold-pan", ticks: holdTicks, shotAt: shot },
      // 256 still mobs in a 16x16 grid in front of the camera (local ^ coordinates, NoAI so they never move or fall):
      // entity rendering is the cost terrain-only paths miss.
      { name: "entities", ticks: holdTicks, shotAt: shot, run: entityGrid(16, 16) },
    ],
  };
}

function entityGrid(nx: number, nz: number): string[] {
  const out: string[] = [];
  for (let i = 0; i < nx; i++) for (let j = 0; j < nz; j++) {
    const kind = (i + j) % 2 ? "minecraft:villager" : "minecraft:cow";
    out.push(`execute as @a at @s run summon ${kind} ^${(i - nx / 2) * 1.5} ^-4 ^${6 + j * 1.5} {NoAI:1b,Silent:1b,PersistenceRequired:1b,Invulnerable:1b}`);
  }
  return out;
}

export function pathTicks(p: Path): number {
  return p.segs.reduce((n, s) => n + s.ticks, 0);
}

/** Reads one entry from a zip/jar without unpacking it. */
export async function readZipEntry(zip: string, name: string): Promise<Uint8Array | null> {
  const b = new Uint8Array(await Bun.file(zip).arrayBuffer());
  const dv = new DataView(b.buffer);
  let eocd = b.length - 22;
  while (eocd >= 0 && dv.getUint32(eocd, true) !== 0x06054b50) eocd--;
  if (eocd < 0) throw new Error(`${zip} is not a zip`);
  const count = dv.getUint16(eocd + 10, true);
  let o = dv.getUint32(eocd + 16, true);
  for (let i = 0; i < count; i++) {
    const method = dv.getUint16(o + 10, true), csize = dv.getUint32(o + 20, true);
    const nlen = dv.getUint16(o + 28, true), xlen = dv.getUint16(o + 30, true), clen = dv.getUint16(o + 32, true);
    const local = dv.getUint32(o + 42, true);
    const n = new TextDecoder().decode(b.subarray(o + 46, o + 46 + nlen));
    if (n === name) {
      const start = local + 30 + dv.getUint16(local + 26, true) + dv.getUint16(local + 28, true);
      const data = b.subarray(start, start + csize);
      return method === 0 ? data : new Uint8Array(inflateRawSync(data));
    }
    o += 46 + nlen + xlen + clen;
  }
  return null;
}

/** Data pack format from the game's own version.json (both the old integer and the newer major/minor shapes). */
export async function dataPackFormat(clientJar: string): Promise<[number, number]> {
  const raw = await readZipEntry(clientJar, "version.json");
  if (!raw) return [4, 0]; // 1.13-1.14 era jars have no version.json
  const v = JSON.parse(new TextDecoder().decode(raw));
  const pv = v.pack_version;
  if (typeof pv === "number") return [pv, 0];
  if (pv?.data_major !== undefined) return [pv.data_major, pv.data_minor ?? 0];
  return [pv?.data ?? 4, 0];
}

/** Writes the datapack into world/datapacks/hyper. Functions go in both function/ and functions/ so old and new versions load them. */
export function writeDatapack(world: string, path: Path, format: [number, number]) {
  const root = join(world, "datapacks", "hyper");
  rmSync(root, { recursive: true, force: true });
  const [major, minor] = format;
  const pack = major >= 82
    ? { pack: { description: "MC Hyper client bench camera path", min_format: [major, minor], max_format: [major, minor] } }
    : { pack: { description: "MC Hyper client bench camera path", pack_format: major } };
  mkdirSync(root, { recursive: true });
  writeFileSync(join(root, "pack.mcmeta"), JSON.stringify(pack, null, 1));

  const [x, y, z, yaw, pitch] = path.start;
  const tick: string[] = [
    "execute if entity @a run scoreboard players add #t hyper 1",
    `execute if score #t hyper matches 1 run gamemode spectator @a`,
    `execute if score #t hyper matches 1 run tp @a ${x} ${y} ${z} ${yaw} ${pitch}`,
    `execute if score #t hyper matches 1 run time set 6000`,
    `execute if score #t hyper matches 1 run weather clear`,
  ];
  let t = 1;
  for (const s of path.segs) {
    tick.push(`execute if score #t hyper matches ${t} run say hyper:seg:${s.name}`);
    for (const c of s.run ?? []) tick.push(`execute if score #t hyper matches ${t} run ${c}`);
    if (s.move) {
      const [dx, dy, dz, dyaw, dpitch] = s.move;
      const r = (v: number) => (v === 0 ? "~" : `~${v}`);
      tick.push(`execute if score #t hyper matches ${t + 1}..${t + s.ticks} as @a at @s run tp @s ${r(dx)} ${r(dy)} ${r(dz)} ${r(dyaw)} ${r(dpitch)}`);
    }
    if (s.shotAt !== undefined) tick.push(`execute if score #t hyper matches ${t + s.shotAt} run say hyper:cp:${s.name}`);
    t += s.ticks;
  }
  tick.push(`execute if score #t hyper matches ${t} run say hyper:end`);
  // Every other mob (world-gen animals in newly loaded chunks) dies each tick, so all configs see the same scene; the entity segment keeps its own.
  const keep = (() => {
    let u = 1;
    for (const s of path.segs) {
      if (s.run?.length) return `${u}..${u + s.ticks - 1}`;
      u += s.ticks;
    }
    return null;
  })();
  tick.splice(1, 0, keep ? `execute unless score #t hyper matches ${keep} run kill @e[type=!minecraft:player]` : "kill @e[type=!minecraft:player]");
  const load = ["scoreboard objectives add hyper dummy", "scoreboard players set #t hyper 0"];
  for (const dir of ["function", "functions"]) {
    mkdirSync(join(root, "data", "hyper", dir), { recursive: true });
    writeFileSync(join(root, "data", "hyper", dir, "tick.mcfunction"), tick.join("\n") + "\n");
    writeFileSync(join(root, "data", "hyper", dir, "load.mcfunction"), load.join("\n") + "\n");
    mkdirSync(join(root, "data", "minecraft", "tags", dir), { recursive: true });
    writeFileSync(join(root, "data", "minecraft", "tags", dir, "tick.json"), JSON.stringify({ values: ["hyper:tick"] }));
    writeFileSync(join(root, "data", "minecraft", "tags", dir, "load.json"), JSON.stringify({ values: ["hyper:load"] }));
  }
}

// Gamerules for a still world, under both the pre-1.21.11 names and the newer ids; the unknown half just errors in the console.
const GAMERULES = [
  ["doDaylightCycle", "advance_time", "false"], ["doWeatherCycle", "advance_weather", "false"],
  ["doMobSpawning", "spawn_mobs", "false"], ["randomTickSpeed", "random_tick_speed", "0"],
  ["doFireTick", "fire_spread_radius_around_player", "0"], ["doPatrolSpawning", "spawn_patrols", "false"],
  ["doTraderSpawning", "spawn_wandering_traders", "false"], ["doInsomnia", "spawn_phantoms", "false"],
  ["doWardenSpawning", "spawn_wardens", "false"], ["-", "spawn_monsters", "false"],
];

/** Creates world/ with the real dedicated server (port from the client-bench range), sets gamerules, stops it cleanly. */
export async function createWorld(opts: { java: string; serverJar: string; dir: string; seed: string; port: number; datapack: (world: string) => void; log: (s: string) => void }): Promise<string> {
  const { dir } = opts;
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(join(dir, "world"), { recursive: true });
  opts.datapack(join(dir, "world"));
  writeFileSync(join(dir, "eula.txt"), "eula=true\n");
  writeFileSync(join(dir, "server.properties"), [
    `level-seed=${opts.seed}`, `server-port=${opts.port}`, "online-mode=false", "gamemode=spectator", "spawn-protection=0",
    "view-distance=8", "simulation-distance=5", "level-name=world", "max-players=1", "motd=mc-hyper client bench",
    "sync-chunk-writes=false", "enable-query=false", "enable-rcon=false", `query.port=${opts.port}`,
  ].join("\n") + "\n");
  const p = scoped({
    cmd: [opts.java, "-Xmx2G", "-jar", opts.serverJar, "--nogui"], cwd: dir, env: {}, cores: 2, memGB: 3,
    unit: `hyper-worldgen-${process.pid}`, stdin: "pipe",
  });
  const out = Bun.file(join(dir, "server-stdout.log")).writer();
  let done = false;
  const reader = (async () => {
    const dec = new TextDecoder();
    let buf = "";
    for await (const chunk of p.proc.stdout as ReadableStream<Uint8Array>) {
      out.write(chunk);
      buf += dec.decode(chunk);
      let nl;
      while ((nl = buf.indexOf("\n")) >= 0) {
        const line = buf.slice(0, nl);
        buf = buf.slice(nl + 1);
        if (!done && /Done \(/.test(line)) {
          done = true;
          const stdin = p.proc.stdin as import("bun").FileSink;
          for (const [oldName, newName, v] of GAMERULES) {
            if (oldName !== "-") stdin.write(`gamerule ${oldName} ${v}\n`);
            stdin.write(`gamerule ${newName} ${v}\n`);
          }
          stdin.write("time set 6000\nweather clear\nsave-all flush\nstop\n");
          stdin.flush();
        }
      }
    }
  })();
  const code = await p.proc.exited;
  await reader;
  out.end();
  p.stop();
  if (!done || code !== 0) throw new Error(`world server exited ${code} before finishing; see ${join(dir, "server-stdout.log")}`);
  opts.log(`world created (seed ${opts.seed})`);
  return join(dir, "world");
}

export function worldCacheDir(version: string, seed: string): string {
  return join(CACHE, "worlds", `${version}-seed${seed}`);
}

export function copyWorld(src: string, dst: string) {
  rmSync(dst, { recursive: true, force: true });
  cpSync(src, dst, { recursive: true });
  for (const f of ["session.lock"]) rmSync(join(dst, f), { force: true });
}

export const SEP = IS_WIN ? ";" : ":";
export { existsSync };
