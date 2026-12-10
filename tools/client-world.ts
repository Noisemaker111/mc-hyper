// Client bench world: the camera-path datapack (written per version's pack format) and a seeded world made by the real dedicated server.
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { inflateRawSync } from "node:zlib";
import { CACHE, IS_WIN } from "./client-fetch.ts";
import { scoped } from "./client-launch.ts";

/**
 * One camera-path segment. Moves are per tick and relative; holds keep the camera still so meshing settles and shots compare.
 * run: commands on the segment's first tick; later: [tick offset, command]; shotAt: the checkpoint shot parity compares;
 * shots: extra shots inside the segment (pop-in convergence against shotAt); pos: block x/z the segment teleports the camera to
 * (world pregeneration covers it); popin: report time-to-drawn from the terrain upload bytes.
 */
export type Seg = {
  name: string; ticks: number; move?: [number, number, number, number, number]; shotAt?: number; run?: string[];
  later?: [number, string][]; shots?: { at: number; label: string }[]; pos?: [number, number]; popin?: boolean;
};

export type Path = { scene: string; start: [number, number, number, number, number]; segs: Seg[]; forceload?: [number, number, number, number][] };

/** Where heavy scenes happen. The village comes from the server's own `locate` on this seed; null = the seed has none nearby. */
export type Sites = { village: [number, number] | null };

/** Every mob in our scenes carries this tag; everything else (world-gen animals, villagers) is killed each tick so all configs see one scene. */
const TAG = "hyper";
const MOB_NBT = `NoAI:1b,NoGravity:1b,Silent:1b,PersistenceRequired:1b,Invulnerable:1b,Tags:["${TAG}"]`;

/** The base path: settle at spawn, fly 600 blocks (chunk streaming), hold, pan 270 degrees (culling), hold, 256 mobs. */
export function benchPath(holdTicks: number): Path {
  const shot = holdTicks - 40; // two seconds before the hold ends; the harness grabs again 1.5 s later to prove it settled
  return {
    scene: "base",
    start: [0.5, 150, 0.5, 0, 20], // above the highest terrain on the path (y 133), so the view is open play-like terrain, not cave interiors
    segs: [
      { name: "settle", ticks: holdTicks * 2, shotAt: holdTicks * 2 - 40, pos: [0, 0] }, // world load + first meshing of every visible section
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

// Sky sites for built scenes (y 190-206, above any terrain near spawn; forceloaded from tick 1 so fills and summons land in loaded chunks).
const STORAGE: [number, number] = [-300, -300];
const FARM: [number, number] = [300, -300];
const NEW_TERRAIN: [number, number] = [4000, 0];

/**
 * Heavy scenes after the base path: teleport into never-seen terrain (every chunk enters range at once: time until drawn),
 * fly 32 blocks/s (elytra with rockets) and stop (backlog drain), a generated village, a storage room of ~2,600 block entities,
 * and mob farms of 1,000 and 3,000 mixed mobs in view.
 */
export function heavyPath(holdTicks: number, sites: Sites): Path {
  const base = benchPath(holdTicks);
  const H = holdTicks;
  const steps = [10, 20, 40, 80]; // 0.5, 1, 2, 4 s after the segment starts
  const popShots = (name: string) => steps.map((at) => ({ at, label: `${name}.t${at}` }));
  const [nx, nz] = NEW_TERRAIN;
  const farm = mobBlock(...FARM, 30, 25, 18);
  const segs: Seg[] = [
    ...base.segs,
    // No kill here: /kill plays death animations and poof particles; the base path's mobs just unload 4,000 blocks behind the camera.
    // Three holds long, because at render distance 32 the server's chunk sending is what paces the fill.
    // Two steps, like the village: `positioned over` reads an unloaded chunk's height as the world floor, so the first teleport goes
    // to a fixed height (that starts the chunk loads, and the pop-in clock), and 10 ticks later the camera drops to 30 above the ground.
    {
      name: "tp-new", ticks: 3 * H, pos: NEW_TERRAIN, popin: true, shots: popShots("tp-new"), shotAt: 3 * H - 40,
      run: [`tp @a ${nx}.5 200 ${nz}.5 0 20`],
      later: [[10, `execute positioned ${nx}.5 0 ${nz}.5 positioned over motion_blocking run tp @a ~ ~30 ~ 0 20`]],
    },
    { name: "fast-fly", ticks: 400, move: [0, 0, 1.6, 0, 0] },
    { name: "stop-fast", ticks: 2 * H, popin: true, shots: popShots("stop-fast"), shotAt: 2 * H - 40 },
  ];
  if (sites.village) {
    const [vx, vz] = sites.village;
    segs.push({
      name: "hold-village", ticks: H + 40, pos: [vx, vz], shotAt: H, run: [`tp @a ${vx}.5 220 ${vz}.5 0 60`],
      // The heightmap is read once the chunk is loaded: 30 up and 30 back from the village centre, looking at it.
      later: [[20, `execute positioned ${vx}.5 0 ${vz}.5 positioned over motion_blocking run tp @a ~ ~30 ~-30 facing ~ ~ ~`]],
    });
  }
  segs.push(
    { name: "hold-storage", ticks: H + 20, pos: STORAGE, shotAt: H - 20, run: [...storageRoom(...STORAGE), `tp @a ${STORAGE[0] + 0.5} 206 ${STORAGE[1] - 5.5} 0 35`] },
    // 3,000 = the 1,000 already there plus 2,000 more rows behind them (no kill: no death animations or particles in the window).
    { name: "hold-mobs1000", ticks: H + 20, pos: FARM, shotAt: H - 20, run: [`tp @a ${FARM[0] + 0.5} 200 ${FARM[1] + 0.5} 0 0`, ...farm.slice(0, 1000)] },
    { name: "hold-mobs3000", ticks: H + 20, shotAt: H - 20, run: farm.slice(1000) },
  );
  const sq = ([x, z]: [number, number]): [number, number, number, number] => [x - 40, z - 40, x + 40, z + 80];
  return { scene: "heavy", start: base.start, segs, forceload: [sq(STORAGE), sq(FARM)] };
}

/** A storage room on a stone floor: 21 rows x 41 x 3 high of block entities that have renderers (chests, shulkers, pots, skulls), aisles between rows. */
function storageRoom(x: number, z: number): string[] {
  const kinds = ["chest", "ender_chest", "white_shulker_box", "decorated_pot", "skeleton_skull", "trapped_chest"];
  const out = [`fill ${x - 20} 190 ${z + 8} ${x + 20} 190 ${z + 48} stone`];
  for (let r = 0; r <= 20; r++) out.push(`fill ${x - 20} 191 ${z + 8 + 2 * r} ${x + 20} 193 ${z + 8 + 2 * r} ${kinds[r % kinds.length]}`);
  return out;
}

/**
 * nx wide x nz deep x 4 layers of mixed still mobs in front of a camera at (x, 200, z) looking +z; spacing clears every hitbox so none
 * push. Ordered nearest row first, so any prefix is a smaller farm in the same place.
 */
function mobBlock(x: number, z: number, nx: number, nz: number, z0: number): string[] {
  const kinds = ["cow", "pig", "sheep", "chicken", "villager", "creeper", "wolf"];
  const out: string[] = [];
  let k = 0;
  for (let j = 0; j < nz; j++) for (let l = 0; l < 4; l++) for (let i = 0; i < nx; i++) {
    const kind = kinds[k++ % kinds.length];
    const px = (x + 0.5 + (i - (nx - 1) / 2) * 1.3).toFixed(2), py = (196.7 + l * 2.1).toFixed(2), pz = (z + 0.5 + z0 + j * 1.3).toFixed(2);
    out.push(`summon ${kind} ${px} ${py} ${pz} {${MOB_NBT}${kind === "sheep" ? ",Color:0b" : ""}}`);
  }
  return out;
}

function entityGrid(nx: number, nz: number): string[] {
  const out: string[] = [];
  for (let i = 0; i < nx; i++) for (let j = 0; j < nz; j++) {
    const kind = (i + j) % 2 ? "minecraft:villager" : "minecraft:cow";
    out.push(`execute as @a at @s run summon ${kind} ^${(i - nx / 2) * 1.5} ^-4 ^${6 + j * 1.5} {${MOB_NBT}}`);
  }
  return out;
}

export function pathTicks(p: Path): number {
  return p.segs.reduce((n, s) => n + s.ticks, 0);
}

/** Labels of every shot a path takes: checkpoint (shotAt, compared across configs) and pop-in steps (compared to their own checkpoint). */
export function shotLabels(p: Path): { checkpoints: string[]; steps: { label: string; seg: string }[] } {
  return {
    checkpoints: p.segs.filter((s) => s.shotAt !== undefined).map((s) => s.name),
    steps: p.segs.flatMap((s) => (s.shots ?? []).map((x) => ({ label: x.label, seg: s.name }))),
  };
}

/** Chunks the camera can have in range anywhere on the path: a square of rd + pad chunks around every camera x/z (sampled every 8 blocks). */
export function coverage(p: Path, rd: number, pad = 3): Set<string> {
  const pts: [number, number][] = [];
  let [x, , z] = p.start;
  for (const s of p.segs) {
    if (s.pos) [x, z] = s.pos;
    pts.push([x, z]);
    if (s.name === "hold-village" && s.pos) pts.push([s.pos[0], s.pos[1] - 30]);
    if (s.move) {
      const [dx, , dz] = s.move;
      const n = Math.max(1, Math.ceil((Math.hypot(dx, dz) * s.ticks) / 8));
      for (let i = 1; i <= n; i++) pts.push([x + (dx * s.ticks * i) / n, z + (dz * s.ticks * i) / n]);
      x += dx * s.ticks;
      z += dz * s.ticks;
    }
  }
  const out = new Set<string>();
  const r = rd + pad;
  for (const [px, pz] of pts) {
    const cx = Math.floor(px / 16), cz = Math.floor(pz / 16);
    for (let i = -r; i <= r; i++) for (let j = -r; j <= r; j++) out.add(`${cx + i},${cz + j}`);
  }
  return out;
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

function packMeta([major, minor]: [number, number], description: string): string {
  const pack = major >= 82 ? { description, min_format: [major, minor], max_format: [major, minor] } : { description, pack_format: major };
  return JSON.stringify({ pack }, null, 1);
}

/** Writes the datapack into world/datapacks/hyper.Functions go in both function/ and functions/ so old and new versions load them. */
export function writeDatapack(world: string, path: Path, format: [number, number]) {
  const root = join(world, "datapacks", "hyper");
  rmSync(root, { recursive: true, force: true });
  mkdirSync(root, { recursive: true });
  writeFileSync(join(root, "pack.mcmeta"), packMeta(format, "MC Hyper client bench camera path"));

  const [x, y, z, yaw, pitch] = path.start;
  const tick: string[] = [
    "execute if entity @a run scoreboard players add #t hyper 1",
    `execute if score #t hyper matches 1 run gamemode spectator @a`,
    `execute if score #t hyper matches 1 run tp @a ${x} ${y} ${z} ${yaw} ${pitch}`,
    `execute if score #t hyper matches 1 run time set 6000`,
    `execute if score #t hyper matches 1 run weather clear`,
    // Every other mob (world-gen animals and villagers in newly loaded chunks) dies each tick, so all configs see the same scene.
    `kill @e[type=!minecraft:player,tag=!${TAG}]`,
  ];
  for (const [x1, z1, x2, z2] of path.forceload ?? []) tick.push(`execute if score #t hyper matches 1 run forceload add ${x1} ${z1} ${x2} ${z2}`);
  // One-off commands go into one function per tick (hyper:at/<tick>), so the tick function stays a few lines however big a scene is.
  const once = new Map<number, string[]>();
  const at = (tk: number, c: string) => once.set(tk, [...(once.get(tk) ?? []), c]);
  let t = 1;
  for (const s of path.segs) {
    at(t, `say hyper:seg:${s.name}`);
    for (const c of s.run ?? []) at(t, c);
    for (const [dt, c] of s.later ?? []) at(t + dt, c);
    if (s.move) {
      const [dx, dy, dz, dyaw, dpitch] = s.move;
      const r = (v: number) => (v === 0 ? "~" : `~${v}`);
      tick.push(`execute if score #t hyper matches ${t + 1}..${t + s.ticks} as @a at @s run tp @s ${r(dx)} ${r(dy)} ${r(dz)} ${r(dyaw)} ${r(dpitch)}`);
    }
    for (const x of s.shots ?? []) at(t + x.at, `say hyper:cp:${x.label}`);
    if (s.shotAt !== undefined) at(t + s.shotAt, `say hyper:cp:${s.name}`);
    t += s.ticks;
  }
  at(t, "say hyper:end");
  for (const tk of [...once.keys()].sort((p, q) => p - q)) tick.push(`execute if score #t hyper matches ${tk} run function hyper:at/${tk}`);
  const load = ["scoreboard objectives add hyper dummy", "scoreboard players set #t hyper 0"];
  for (const dir of ["function", "functions"]) {
    mkdirSync(join(root, "data", "hyper", dir, "at"), { recursive: true });
    writeFileSync(join(root, "data", "hyper", dir, "tick.mcfunction"), tick.join("\n") + "\n");
    writeFileSync(join(root, "data", "hyper", dir, "load.mcfunction"), load.join("\n") + "\n");
    for (const [tk, cs] of once) writeFileSync(join(root, "data", "hyper", dir, "at", `${tk}.mcfunction`), cs.join("\n") + "\n");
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

/**
 * Creates a world with the real dedicated server (no client, no GPU, so it runs anywhere in the pool): sets gamerules, asks the server
 * where the nearest village is, builds the path for those sites, then forceloads every chunk the camera can have in range at render
 * distance rd (plus padding) in row batches and waits until each batch is fully loaded (`execute if loaded`) before releasing it.
 * Runs then stream the saved chunks from disk, so pop-in measures loading and meshing, not world generation.
 */
export async function pregenWorld(opts: {
  java: string; serverJar: string; dir: string; seed: string; port: number; rd: number; cores: number; memGB: number; format: [number, number];
  path: (sites: Sites) => Path; log: (s: string) => void;
}): Promise<{ world: string; sites: Sites; chunks: number; secs: number }> {
  const { dir, log } = opts;
  const t0 = Date.now();
  rmSync(dir, { recursive: true, force: true });
  const world = join(dir, "world");
  mkdirSync(world, { recursive: true });
  writeFileSync(join(dir, "eula.txt"), "eula=true\n");
  writeFileSync(join(dir, "server.properties"), [
    `level-seed=${opts.seed}`, `server-port=${opts.port}`, "server-ip=127.0.0.1", "online-mode=false", "gamemode=spectator", "spawn-protection=0",
    "view-distance=8", "simulation-distance=5", "level-name=world", "max-players=1", "motd=mc-hyper client bench",
    "sync-chunk-writes=false", "enable-query=false", "enable-rcon=false", `query.port=${opts.port}`,
    // Offline pregeneration: a tick that stalls for a minute while thousands of chunks unload and save is fine; the watchdog would kill it.
    "max-tick-time=-1",
  ].join("\n") + "\n");
  const p = scoped({
    cmd: [opts.java, `-Xmx${Math.max(2, opts.memGB - 2)}G`, `-XX:ActiveProcessorCount=${opts.cores}`, "-jar", opts.serverJar, "--nogui"],
    cwd: dir, env: {}, cores: opts.cores, memGB: opts.memGB, unit: `hyper-worldgen-${process.pid}`, stdin: "pipe",
  });
  const out = Bun.file(join(dir, "server-stdout.log")).writer();
  const waiters: { re: RegExp; ok: (m: RegExpExecArray) => void }[] = [];
  const reader = (async () => {
    const dec = new TextDecoder();
    let buf = "";
    for await (const chunk of p.proc.stdout as ReadableStream<Uint8Array>) {
      buf += dec.decode(chunk);
      let nl;
      while ((nl = buf.indexOf("\n")) >= 0) {
        const line = buf.slice(0, nl);
        buf = buf.slice(nl + 1);
        if (!/ has \d+ \[hypergen\]/.test(line)) out.write(line + "\n"); // batch polls would be thousands of lines
        for (let i = 0; i < waiters.length; i++) {
          const m = waiters[i].re.exec(line);
          if (m) {
            waiters.splice(i, 1)[0].ok(m);
            break;
          }
        }
      }
    }
  })();
  const stdin = p.proc.stdin as import("bun").FileSink;
  const send = (...cmds: string[]) => {
    stdin.write(cmds.join("\n") + "\n");
    stdin.flush();
  };
  const died = p.proc.exited.then(async (c): Promise<never> => {
    await reader;
    out.flush();
    // The log stays on the machine that ran it (often a pool VM that is deleted next), so the error carries its tail.
    const tail = readFileSync(join(dir, "server-stdout.log"), "utf8").split("\n").filter((l) => !/^WARNING|^\s*$/.test(l)).slice(-25).join("\n");
    throw new Error(`world server exited ${c}; last log lines:\n${tail}`);
  });
  died.catch(() => {});
  /** The first stdout line matching re; register before sending the command that prints it. Rejects if the server dies first. */
  const next = (re: RegExp): Promise<RegExpExecArray> => Promise.race([new Promise<RegExpExecArray>((ok) => waiters.push({ re, ok })), died]);

  try {
    await next(/Done \(/);
    for (const [oldName, newName, v] of GAMERULES) {
      if (oldName !== "-") send(`gamerule ${oldName} ${v}`);
      send(`gamerule ${newName} ${v}`);
    }
    // The old-name half of the gamerules errors; wait past those lines so no later waiter takes an error meant for them.
    const rulesDone = next(/hyper-rules-done/);
    send("time set 6000", "weather clear", "say hyper-rules-done");
    await rulesDone;
    const loc = next(/nearest .* is at \[(-?\d+), ~, (-?\d+)\]|Could not find/);
    send("locate structure #minecraft:village");
    const lm = await loc;
    const sites: Sites = { village: lm[1] !== undefined ? [+lm[1], +lm[2]] : null };
    log(`village: ${sites.village ? sites.village.join(", ") : "none found"}`);
    const cover = coverage(opts.path(sites), opts.rd);

    // Row runs of at most 256 chunks (forceload's limit); each batch gets a function counting its chunks not yet fully loaded.
    const rows = new Map<number, number[]>();
    for (const k of cover) {
      const [cx, cz] = k.split(",").map(Number);
      rows.set(cz, [...(rows.get(cz) ?? []), cx]);
    }
    const batches: { z: number; x1: number; x2: number }[] = [];
    for (const [z, xs] of [...rows].sort((a, b) => a[0] - b[0])) {
      xs.sort((a, b) => a - b);
      let s0 = xs[0];
      for (let i = 1; i <= xs.length; i++) {
        if (i === xs.length || xs[i] !== xs[i - 1] + 1 || xs[i] - s0 >= 256) {
          batches.push({ z, x1: s0, x2: xs[i - 1] });
          s0 = xs[i];
        }
      }
    }
    const pack = join(world, "datapacks", "hypergen");
    const fdir = join(pack, "data", "hypergen", "function");
    mkdirSync(fdir, { recursive: true });
    writeFileSync(join(pack, "pack.mcmeta"), packMeta(opts.format, "mc-hyper pregeneration"));
    writeFileSync(join(fdir, "ping.mcfunction"), "say hypergen-ready\n");
    batches.forEach((b, i) => {
      const lines = [`scoreboard players set #b${i} hypergen 0`];
      for (let x = b.x1; x <= b.x2; x++) lines.push(`execute unless loaded ${x * 16} 0 ${b.z * 16} run scoreboard players add #b${i} hypergen 1`);
      writeFileSync(join(fdir, `b${i}.mcfunction`), lines.join("\n") + "\n");
    });
    send("scoreboard objectives add hypergen dummy");
    const reloaded = next(/hypergen-ready/);
    send("reload", "function hypergen:ping");
    // reload finishes asynchronously; the ping is retried until the pack's function answers.
    for (let ok = false; !ok;) {
      ok = await Promise.race([reloaded.then(() => true), next(/Unknown function|hypergen-ready/).then(() => false)]);
      if (!ok) send("function hypergen:ping");
    }
    log(`pregenerating ${cover.size} chunks (rd ${opts.rd} + 3) in ${batches.length} forceload batches`);
    const WINDOW = 16;
    let nextB = 0, done = 0, lastLog = Date.now();
    const active: number[] = [];
    const area = (b: (typeof batches)[number]) => `${b.x1 * 16} ${b.z * 16} ${b.x2 * 16} ${b.z * 16}`;
    while (done < batches.length) {
      while (active.length < WINDOW && nextB < batches.length) {
        send(`forceload add ${area(batches[nextB])}`);
        active.push(nextB++);
      }
      // One poll round: each active batch reports its missing chunks; the server answers in order, one line per batch.
      const answers = active.map((i) => next(new RegExp(`#b${i} has (\\d+) \\[hypergen\\]`)));
      send(...active.flatMap((i) => [`function hypergen:b${i}`, `scoreboard players get #b${i} hypergen`]));
      const missing = (await Promise.all(answers)).map((m) => +m[1]);
      const finished = active.filter((_, k) => missing[k] === 0);
      for (const i of finished) {
        send(`forceload remove ${area(batches[i])}`);
        active.splice(active.indexOf(i), 1);
        done++;
      }
      if (Date.now() - lastLog > 15_000) {
        lastLog = Date.now();
        log(`  pregen ${done}/${batches.length} batches, ${Math.round((Date.now() - t0) / 1000)} s`);
      }
      // Nothing finished this round: the poll itself paces the loop (one server round-trip), no timer needed.
    }
    const saved = next(/Saved the game|ThreadedAnvilChunkStorage: All dimensions are saved|All dimensions are saved/);
    send("forceload remove all", "scoreboard objectives remove hypergen", "save-all flush");
    await saved;
    send("stop");
    const code = await p.proc.exited;
    await reader;
    if (code !== 0) throw new Error(`world server exited ${code} at stop; see ${join(dir, "server-stdout.log")}`);
    rmSync(pack, { recursive: true, force: true });
    const secs = Math.round((Date.now() - t0) / 1000);
    log(`world ready: ${cover.size} chunks in ${secs} s`);
    return { world, sites, chunks: cover.size, secs };
  } finally {
    out.end();
    p.stop();
  }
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
