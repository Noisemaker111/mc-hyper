// Bot swarm process: N protocol bots that join, wait for "go" on stdin, then fly circles that stream chunks; prints
// one JSON line per second (bytes, packets, chunk latency, main-thread RTT, own CPU and event-loop lag) to --out.
// Usage: bun tools/bot/swarm.ts --port 25600 --version 1.21.1 [--forge] --count 20 --plan plan.json --out bots.jsonl
// Protocol on stdout: {"event":"spawned","bots":[{name,x,y,z}]} once all joined; reads "go" / "stop" lines on stdin.
import { Bot, discoverServerNeoforgeChannels } from "./bot.ts";
import { deserializeNfChannels, serializeNfChannels } from "./neoforge.ts";
import { harvestModsDir } from "./harvest.ts";
import { join } from "node:path";
import { parseArgs } from "node:util";
import { appendFileSync } from "node:fs";

const { values: a } = parseArgs({
  options: {
    host: { type: "string", default: "127.0.0.1" },
    port: { type: "string" },
    version: { type: "string" },
    forge: { type: "boolean", default: false },
    neoforge: { type: "boolean", default: false },
    "neoforge-channels": { type: "string" }, // JSON file from join-check (--channels-out): skip discovery, declare these
    "adhoc-channels": { type: "string", default: "" }, // comma-separated extra ad-hoc channel ids
    "pack-dir": { type: "string" }, // pack server folder: harvest optional-channel candidates from its mods/ before discovery
    count: { type: "string", default: "1" },
    plan: { type: "string" },
    out: { type: "string" },
    view: { type: "string", default: "10" },
    "chunks-per-tick": { type: "string", default: "25" },
    prefix: { type: "string", default: "mhb" },
    "join-gap-ms": { type: "string", default: "150" },
  },
});

export interface Plan { groups: { cx: number; cz: number }[]; flyY: number; speed: number; radii: number[]; steps?: { warmup: number; measure: number }; away?: boolean }
const plan: Plan = a.plan ? await Bun.file(a.plan).json() : { groups: [{ cx: 0, cz: 0 }], flyY: 300, speed: 0.5, radii: [32] };
const count = Number(a.count);
const out = a.out!;
const log = (m: string) => console.error(`[swarm] ${m}`);
const emit = (o: any) => process.stdout.write(JSON.stringify(o) + "\n");

const bots: Bot[] = [];
const path = (i: number) => {
  const g = plan.groups[i % plan.groups.length];
  const k = Math.floor(i / plan.groups.length);
  const r = plan.radii[k % plan.radii.length];
  const theta0 = (i * 2.399963) % (2 * Math.PI); // golden angle spread
  const dir = i % 2 ? 1 : -1;
  return { g, r, theta0, w: dir * plan.speed / r };
};

// Set before any bot exists: the server's clock reaches the first bot while the others still join.
let moving = false, goAt = 0, placed = false, steps = 0;
let joinErrors = 0;
// NeoForge servers negotiate channels from the client's own registrations; learn this server's
// mandatory set with probe connections first, then every bot declares the same list.
const channelsFile = a["neoforge-channels"] ? await Bun.file(a["neoforge-channels"]).json() : undefined;
const candidates = a["pack-dir"] && !channelsFile ? harvestModsDir(join(a["pack-dir"], "mods")) : undefined;
if (candidates) log(`harvested ${candidates.length} candidate channels from ${join(a["pack-dir"], "mods")}`);
const neoforgeChannels = channelsFile ? deserializeNfChannels(channelsFile.channels) : a.neoforge ? await discoverServerNeoforgeChannels(a.host!, Number(a.port), a.version!, log, candidates) : undefined;
const adhocChannels = [...(channelsFile?.adhoc ?? []), ...String(a["adhoc-channels"]).split(",").filter(Boolean)];
const makeBot = (i: number) => {
  const b = new Bot({ host: a.host!, port: Number(a.port), name: `${a.prefix}_${i}`, version: a.version!, forge: a.forge, neoforge: neoforgeChannels, adhocChannels, viewDistance: Number(a.view), chunksPerTick: Number(a["chunks-per-tick"]), log: i === 0 ? log : undefined });
  if (i === 0 && plan.steps) b.o.onPlay = (name) => { if (name === "action_bar") step(); };
  b.onClose = (reason) => { if (reason !== "swarm stop") log(`${b.o.name} closed: ${reason}`); };
  b.start().catch((e) => { joinErrors++; log(`${b.o.name} connect failed: ${e.message}`); b.close(`connect failed: ${e.message}`); });
  return b;
};
const waitSpawned = async () => {
  const t0 = Date.now();
  while (bots.some((b) => !b.spawned && !b.closed)) {
    if (Date.now() - t0 > 180_000) { log("timed out waiting for bots to spawn"); break; }
    await Bun.sleep(50);
  }
};
for (let i = 0; i < count; i++) {
  bots.push(makeBot(i));
  await Bun.sleep(Number(a["join-gap-ms"]));
}
await waitSpawned();
// A server joining many bots at once drops some to its keepalive timeout while their configuration tasks queue
// on the main thread (a modpack's per-bot registry sync is seconds of main-thread work). Those bots are dead
// connections, not scenario results: reconnect them in later, quieter waves (same slot/name) before reporting.
for (let round = 1; round <= 3; round++) {
  const retry = bots.flatMap((b, i) => (b.closed ? [i] : []));
  if (!retry.length) break;
  log(`respawn round ${round}: reconnecting ${retry.length} dropped bots`);
  for (const i of retry) {
    bots[i] = makeBot(i);
    await Bun.sleep(Number(a["join-gap-ms"]));
  }
  await waitSpawned();
}
const live = bots.filter((b) => b.spawned && !b.closed);
log(`${live.length}/${count} bots spawned (${joinErrors} connect errors)`);
emit({
  event: "spawned",
  // The channel set these bots declared, when NeoForge discovery ran (absent when loaded from --neoforge-channels):
  // bench.ts caches it per pack so later runs skip discovery.
  ...(neoforgeChannels && !channelsFile ? { neoforge: serializeNfChannels(neoforgeChannels) } : {}),
  adhocChannels: [...new Set(adhocChannels)],
  bots: bots.map((b, i) => {
    const p = path(i);
    return { name: b.o.name, ok: b.spawned && !b.closed, x: p.g.cx + p.r * Math.cos(p.theta0), y: plan.flyY, z: p.g.cz + p.r * Math.sin(p.theta0), reason: b.closeReason };
  }),
});

/** Lock-step (plan.steps): everything the bots received so far, told at the measured part's two ends. */
const received = () => bots.reduce((t, b) => ({ chunks: t.chunks + b.stats.chunks, packets: t.packets + b.stats.packetsIn }), { chunks: 0, packets: 0 });
function step() {
  if (!moving || !plan.steps) return;
  const last = plan.steps.warmup + plan.steps.measure, waiting = () => bots.reduce((n, b) => n + b.waiting, 0);
  const tell = () => emit({ event: "step", steps, ...received(), waiting: waiting() });
  if (plan.away && steps === last) { if (waiting() === 0) { tell(); moving = false; } return; } // all have flown; the land they flew to is still being made
  advance(++steps);
  if (steps === plan.steps.warmup || (steps === last && !plan.away)) tell();
}
if (plan.steps) {
  const settle = setInterval(() => { // nobody moves until everyone has the chunks around them
    if (moving) return clearInterval(settle);
    const waiting = bots.reduce((n, b) => n + (b.spawned && !b.closed ? b.waiting : 0), 0);
    if (placed && waiting === 0) { clearInterval(settle); emit({ event: "settled", ...received() }); }
  }, 250);
}

const parked = new Set<string>();
const stdinLines = (async () => {
  const dec = new TextDecoder();
  let carry = "";
  for await (const chunk of Bun.stdin.stream()) {
    const lines = (carry + dec.decode(chunk)).split("\n");
    carry = lines.pop()!;
    for (const l of lines) {
      if (l.trim() === "go") { moving = true; goAt = performance.now(); log("moving"); }
      if (l.trim() === "placed") placed = true;
      if (l.trim() === "stop") { shutdown(); }
      // scripted players (bench lived-in base): `park <name>` stops a bot's circle so the bench can /tp it to a block;
      // `click <name> <x> <y> <z> <face>` right-clicks that block face with the main hand
      const w = l.trim().split(/\s+/);
      if (w[0] === "park") parked.add(w[1]);
      if (w[0] === "click") {
        const b = bots.find((x) => x.o.name === w[1]);
        const ok = b?.useItemOn(Number(w[2]), Number(w[3]), Number(w[4]), Number(w[5]));
        emit({ event: "clicked", name: w[1], ok: !!ok });
      }
    }
  }
  shutdown();
})();

// movement: every 50 ms each bot advances along its circle at plan.speed blocks per tick
let lastTick = performance.now();
const lag: number[] = [];
const mover = setInterval(() => {
  const now = performance.now();
  lag.push(now - lastTick - 50);
  lastTick = now;
  if (!moving || plan.steps) return;
  advance((now - goAt) / 50); // ticks since go
}, 50);

function advance(t: number) {
  for (let i = 0; i < bots.length; i++) {
    const b = bots[i];
    if (!b.spawned || b.closed || parked.has(b.o.name)) continue;
    const p = path(i);
    const th = plan.away ? p.theta0 : p.theta0 + p.w * t, r = plan.away ? p.r + plan.speed * t : p.r;
    const x = p.g.cx + r * Math.cos(th), z = p.g.cz + r * Math.sin(th);
    const yaw = plan.away ? (Math.atan2(-Math.cos(th), Math.sin(th)) * 180) / Math.PI : (Math.atan2(Math.sin(th) * p.w, Math.cos(th) * p.w) * 180) / Math.PI;
    b.moveTo(x, plan.flyY, z, yaw);
  }
}

// main-thread round trip: each bot asks once per second, staggered
let pingIdx = 0;
const pinger = setInterval(() => {
  const n = Math.max(1, Math.ceil(bots.length / 10));
  for (let k = 0; k < n; k++) bots[(pingIdx++) % bots.length]?.ping();
}, 100);

let lastCpu = process.cpuUsage();
let prev = { bytesIn: 0, bytesOut: 0, packetsIn: 0, packetsOut: 0, chunks: 0 };
const reporter = setInterval(() => {
  const agg = { bytesIn: 0, bytesOut: 0, packetsIn: 0, packetsOut: 0, chunks: 0 };
  const chunkLat: number[] = [], rtt: number[] = [];
  let online = 0, deaths = 0;
  for (const b of bots) {
    const s = b.snapshot();
    agg.bytesIn += s.bytesIn; agg.bytesOut += s.bytesOut; agg.packetsIn += s.packetsIn; agg.packetsOut += s.packetsOut; agg.chunks += s.chunks;
    for (const v of s.chunkLatMs) chunkLat.push(Math.round(v));
    for (const v of s.rttMs) rtt.push(Math.round(v * 10) / 10);
    deaths += s.deaths;
    if (b.spawned && !b.closed) online++;
  }
  const cpu = process.cpuUsage(lastCpu);
  lastCpu = process.cpuUsage();
  const line = {
    ts: Date.now(), moving, online,
    bytesIn: agg.bytesIn - prev.bytesIn, bytesOut: agg.bytesOut - prev.bytesOut,
    packetsIn: agg.packetsIn - prev.packetsIn, packetsOut: agg.packetsOut - prev.packetsOut,
    chunks: agg.chunks - prev.chunks, chunkLatMs: chunkLat, rttMs: rtt, deaths,
    cpuUs: cpu.user + cpu.system, loopLagMaxMs: Math.round(Math.max(0, ...lag)), rssMb: Math.round(process.memoryUsage().rss / 2 ** 20),
  };
  lag.length = 0;
  prev = agg;
  appendFileSync(out, JSON.stringify(line) + "\n");
}, 1000);

let down = false;
function shutdown() {
  if (down) return;
  down = true;
  setTimeout(() => process.exit(0), 200); // first: a bot whose close throws must not keep the swarm alive
  clearInterval(mover); clearInterval(pinger); clearInterval(reporter);
  for (const b of bots) { try { b.close("swarm stop"); } catch (e) { log(`${b.o.name} close: ${e}`); } }
}
process.on("SIGTERM", shutdown);
process.on("SIGINT", shutdown);
await stdinLines;
