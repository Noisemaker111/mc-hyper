// Records a player's session on a modded 1.21.1 server run by real Java, then plays the same packets to the same
// pack with no Java and compares what each server sent back.
//   bun tools/pack-session.ts record <port> <rcon port> <out.json.gz>              play the script, keep both directions
//   bun tools/pack-session.ts replay <port> <rcon port> <out.json.gz> <recording>  send the recorded client packets, keep the answers
//   bun tools/pack-session.ts compare <blood> <java> <java> [java...]              what differs, beyond what the Java runs vary among themselves
// The server needs `online-mode=false`, RCON on (its port is the last thing a starting server opens) and the player
// `DoorBot` in `ops.json`. Java runs with `-XX:-FlightRecorder`: `/jfr` drives the JVM's own profiler. A replay sends the recorded bytes and
// makes up only what a protocol answer must quote: keep-alive and ping ids, teleport ids.
import { connect, type Socket } from "node:net";
import { readFileSync, writeFileSync } from "node:fs";
import { gzipSync, gunzipSync } from "node:zlib";
import { Framer, Reader, Writer, offlineUuid } from "./bot/proto.ts";
import table from "./bot/packets.json";

const PLAYER = "DoorBot";
const states = table["1.21.1"].states as Record<string, { toClient: Record<string, number>; toServer: Record<string, number> }>;
const names = (state: string) => new Map(Object.entries(states[state].toClient).map(([n, id]) => [id, n]));
const incoming: Record<string, Map<number, string>> = { login: names("login"), configuration: names("configuration"), play: names("play") };
const out = (state: string, name: string) => {
  const id = states[state].toServer[name];
  if (id === undefined) throw new Error(`no packet ${state}/${name}`);
  return id;
};

type Sent = { name: string; body: string };
type Step = { name: string; sent: Sent[]; ticks: number; got: { state: string; name: string; body: string }[] };
type Session = { steps: Step[] };

const body = (f: (w: Writer) => Writer) => f(new Writer()).done();
const command = (text: string): Sent => ({ name: "chat_command", body: body((w) => w.str(text)).toString("hex") });
const position = (x: number, y: number, z: number) => ((BigInt(x) & 0x3ffffffn) << 38n) | ((BigInt(z) & 0x3ffffffn) << 12n) | (BigInt(y) & 0xfffn);
/** The player's hand on the block at x y z, on its `face` (1 is the top). */
const useOn = (x: number, y: number, z: number, face: number, sequence: number): Sent => ({
  name: "block_place",
  body: body((w) => w.varInt(0).i64(BigInt.asIntN(64, position(x, y, z))).varInt(face).f32(0.5).f32(face === 1 ? 1 : 0.5).f32(0.5).bool(false).varInt(sequence)).toString("hex"),
});
const held = (slot: number): Sent => ({ name: "held_item_slot", body: Buffer.from([0, slot]).toString("hex") });
const close = (window: number): Sent => ({ name: "close_window", body: Buffer.from([window]).toString("hex") });

// Everything happens on a platform in the air at spawn, in a frozen world that runs only the ticks a step asks for,
// so what both servers do follows from the packets.
const script: { name: string; send: Sent[]; ticks?: number }[] = [
  { name: "stage", send: ["tick freeze", "time set 6000", "weather clear", "gamemode creative", "tp @s 8.5 200 8.5 0 90", "fill 0 199 0 15 199 15 minecraft:stone", "fill 0 200 0 15 210 15 minecraft:air", "kill @e[type=!player]"].map(command), ticks: 5 },
  { name: "fabric-api: convention tags and commands", send: ["give @s minecraft:iron_ingot 3", "execute if items entity @s container.* #c:ingots", "execute if items entity @s container.* #c:gems", "clear @s", "fabric_test_unknown"].map(command) },
  { name: "waystones: take one", send: [command("item replace entity @s hotbar.0 with waystones:waystone"), command("item replace entity @s hotbar.1 with waystones:warp_stone"), command("tp @s 5.5 200 5.5 0 45")] },
  { name: "waystones: put it down", send: [held(0), useOn(5, 199, 8, 1, 1)], ticks: 5 },
  { name: "waystones: what it made", send: ["execute if block 5 200 8 waystones:waystone[half=lower]", "execute if block 5 201 8 waystones:waystone[half=upper]", "execute if data block 5 200 8 UUID", "data get block 5 200 8 id"].map(command) },
  { name: "waystones: use it", send: [close(1), held(2), useOn(5, 200, 8, 2, 2)], ticks: 5 },
  { name: "waystones: break it", send: [close(1), close(2), command("setblock 5 200 8 minecraft:air"), command("execute if block 5 201 8 minecraft:air")], ticks: 5 },
  { name: "clumps: orbs of different worth join", send: ["summon minecraft:experience_orb 12.5 200.2 12.5 {Value:3s,UUID:[I;1,1,1,1]}", "summon minecraft:experience_orb 12.5 200.2 12.5 {Value:7s,UUID:[I;1,1,1,2]}", "summon minecraft:experience_orb 12.5 200.2 12.5 {Value:17s,UUID:[I;1,1,1,3]}", "summon minecraft:experience_orb 12.5 200.2 12.5 {Value:37s,UUID:[I;1,1,1,4]}"].map(command), ticks: 60 },
  { name: "clumps: how many are left", send: ["execute if entity @e[type=minecraft:experience_orb]", "execute as @e[type=minecraft:experience_orb] run data get entity @s clumpedMap", "execute as @e[type=minecraft:experience_orb] run data get entity @s Value"].map(command) },
  { name: "clumps: one touch gives them all", send: ["gamemode survival", "experience set @s 0 levels", "experience set @s 0 points", "tp @s 12.5 200 12.5"].map(command), ticks: 10 },
  { name: "clumps: what the player got", send: ["experience query @s levels", "experience query @s points", "execute if entity @e[type=minecraft:experience_orb]", "gamemode creative", "tp @s 5.5 200 5.5"].map(command) },
  { name: "let me despawn: a zombie picks up a sword", send: ["gamerule mobGriefing true", "summon minecraft:zombie 12.5 200 3.5 {CanPickUpLoot:1b,IsBaby:0b,NoAI:0b,UUID:[I;2,2,2,1],ArmorItems:[{},{},{},{id:\"minecraft:stone\",count:1}]}", "summon minecraft:item 12.5 200 3.5 {Item:{id:\"minecraft:diamond_sword\",count:1},PickupDelay:0s,UUID:[I;2,2,2,2]}"].map(command), ticks: 10 },
  { name: "let me despawn: it may still despawn", send: ["data get entity 00000002-0000-0002-0000-000200000001 HandItems[0].id", "data get entity 00000002-0000-0002-0000-000200000001 PersistenceRequired", "kill 00000002-0000-0002-0000-000200000001"].map(command), ticks: 25 },
  { name: "ferritecore: block states", send: ["setblock 2 200 2 minecraft:redstone_wire", "setblock 3 200 2 minecraft:lever[face=floor,facing=north,powered=true]", "setblock 2 200 3 minecraft:oak_stairs[facing=east]", "setblock 2 200 4 minecraft:oak_stairs[facing=north]", "setblock 8 200 2 minecraft:oak_fence", "setblock 9 200 2 minecraft:oak_fence", "execute if block 2 200 2 minecraft:redstone_wire[east=side,power=15]", "execute if block 8 200 2 minecraft:oak_fence[east=true,west=false]"].map(command), ticks: 4 },
  { name: "vanilla: water flows, sand falls, a chest keeps", send: ["setblock 8 203 12 minecraft:sand", "setblock 11 200 8 minecraft:water", "setblock 14 200 14 minecraft:chest{Items:[{Slot:4b,id:\"waystones:waystone\",count:2}]}", "data get block 14 200 14 Items"].map(command), ticks: 40 },
  { name: "vanilla: what they became", send: ["execute if block 8 200 12 minecraft:sand", "execute if block 12 200 8 minecraft:water", "execute if block 14 200 8 minecraft:water", "data get block 14 200 14 Items[0]"].map(command) },
  { name: "clean up", send: ["fill 0 200 0 15 210 15 minecraft:air"].map(command), ticks: 5 },
  { name: "thaw", send: ["tick unfreeze"].map(command) },
];

class Client {
  private socket?: Socket;
  private state = "login";
  private framer: Framer;
  private wake: () => void = () => {};
  private dead: Error | null = null;
  private fence = 0;
  private fenced = "";
  gametime = 0;
  got: Step["got"] = [];
  /** What this client answered while joining, to be recorded; a replay gives the recorded bytes instead. */
  joined: Sent[] = [];
  playing = false;

  constructor(private replayed?: Sent[]) {
    this.framer = new Framer((id, r) => this.take(id, r.rest()));
  }

  async join(port: number, rcon: number) {
    const open = (to: number) => new Promise<Socket | Error>((done) => {
      const s = connect({ host: "127.0.0.1", port: to }, () => done(s));
      s.once("error", done);
    });
    for (const end = Date.now() + 255_000; ; await Bun.sleep(200)) {
      const ready = await open(rcon);
      if (!(ready instanceof Error)) { ready.destroy(); break; }
      if (Date.now() > end) throw ready;
    }
    const socket = await open(port);
    if (socket instanceof Error) throw socket;
    this.socket = socket;
    socket.setNoDelay(true);
    const fail = (e: Error) => { this.dead ??= e; this.wake(); };
    socket.on("error", fail);
    socket.on("close", () => fail(new Error("the server closed the connection")));
    socket.on("data", (d: Buffer) => { try { this.framer.feed(d); } catch (e) { fail(e as Error); } this.wake(); });
    this.raw(0, body((w) => w.varInt(767).str("127.0.0.1").u16(25565).varInt(2)));
    this.raw(0, body((w) => w.str(PLAYER).push(offlineUuid(PLAYER))));
    await this.until(() => this.playing, 60_000, "to join");
  }

  private raw(id: number, data: Buffer) { this.socket!.write(this.framer.frame(id, data)); }

  send(state: string, s: Sent) { this.raw(out(state, s.name), Buffer.from(s.body, "hex")); }

  /** Something the client says of its own accord while joining. */
  private say(name: string, make: () => Buffer) {
    const s = this.replayed ? this.replayed.shift() : { name, body: make().toString("hex") };
    if (!s || s.name !== name) throw new Error(`the recording has ${s?.name ?? "nothing"} where this server wants ${name}`);
    this.joined.push(s);
    this.send(this.state, s);
  }

  private take(id: number, data: Buffer) {
    const state = this.state;
    const name = incoming[state].get(id);
    if (!name) throw new Error(`unknown ${state} packet 0x${id.toString(16)}`);
    const r = new Reader(data);
    if (state === "login") {
      if (name === "compress") this.framer.threshold = r.varInt();
      else if (name === "success") {
        this.raw(out("login", "login_acknowledged"), Buffer.alloc(0));
        this.state = "configuration";
      } else if (name === "login_plugin_request") this.raw(out("login", "login_plugin_response"), body((w) => w.varInt(r.varInt()).bool(false)));
      else throw new Error(`${name}: ${data.toString("utf8").slice(0, 600)}`);
      return;
    }
    if (name === "keep_alive" || name === "ping") {
      this.raw(out(state, name === "ping" ? "pong" : name), data);
      return;
    }
    if (name === "disconnect" || name === "kick_disconnect") throw new Error(`disconnected: ${data.toString("latin1").replace(/[^\x20-\x7e]+/g, " ").slice(0, 900)}`);
    if (state === "play") {
      if (name === "position") {
        r.off = 33;
        this.raw(out("play", "teleport_confirm"), body((w) => w.varInt(r.varInt())));
        return;
      }
      if (name === "system_chat") {
        const text = chat(data);
        if (text.includes("fence-")) { this.fenced = /fence-\d+/.exec(text)![0]; return; }
        const time = /commands\.time\.query\((\d+)\)/.exec(text);
        if (time) { this.gametime = Number(time[1]); return; }
      }
    }
    this.got.push({ state, name, body: data.toString("hex") });
    if (state === "configuration") {
      if (name === "custom_payload") {
        const channel = r.str();
        if (channel === "minecraft:register") {
          this.say("custom_payload", () => body((w) => w.str("minecraft:register").push(Buffer.from(["fabric:registry/sync/direct", ...r.rest().toString("latin1").split("\0")].join("\0"), "latin1"))));
        } else if (channel === "fabric:registry/sync/direct" && r.left === 0) this.say("custom_payload", () => body((w) => w.str("fabric:registry/sync/complete")));
        else if (channel === "c:version") this.say("custom_payload", () => body((w) => w.str("c:version").varInt(1).varInt(1)));
        else if (channel === "fabric:accepted_attachments_v1") this.say("custom_payload", () => body((w) => w.str(channel).varInt(0)));
        else if (channel === "fabric:custom_ingredient_sync") this.say("custom_payload", () => body((w) => w.str(channel).varInt(1).varInt(0)));
        else if (channel === "c:register") this.say("custom_payload", () => data);
      } else if (name === "select_known_packs") this.say("select_known_packs", () => body((w) => w.varInt(0)));
      else if (name === "finish_configuration") {
        this.say("settings", () => body((w) => w.str("en_us").u8(4).varInt(0).bool(true).u8(127).varInt(1).bool(false).bool(true)));
        this.raw(out("configuration", "finish_configuration"), Buffer.alloc(0));
        this.state = "play";
      }
    } else if (name === "chunk_batch_finished") this.raw(out("play", "chunk_batch_received"), body((w) => w.f32(20)));
    else if (name === "login") this.playing = true;
  }

  async until(ok: () => boolean, ms: number, what: string) {
    const end = Date.now() + ms;
    while (!ok()) {
      if (this.dead) throw this.dead;
      const left = end - Date.now();
      if (left <= 0) throw new Error(`waited ${ms / 1000} s ${what}; last packets: ${this.got.slice(-8).map((g) => `${g.name} ${g.body.slice(0, 80)}`).join(", ")}`);
      await new Promise<void>((done) => {
        const t = setTimeout(done, left);
        this.wake = () => { clearTimeout(t); done(); };
      });
    }
  }

  /** Every command so far has run and the tick it ran in has been sent. */
  async settle() {
    for (let i = 0; i < 3; i++) {
      const mark = `fence-${++this.fence}`;
      this.send("play", command(`tellraw @s "${mark}"`));
      await this.until(() => this.fenced === mark, 60_000, `for ${mark}`);
    }
  }

  /** Run `n` ticks of the frozen world, or let that many pass in a running one. */
  async run(n: number, frozen = true) {
    const time = async () => { this.send("play", command("time query gametime")); await this.settle(); return this.gametime; };
    const end = (await time()) + n;
    if (frozen) this.send("play", command(`tick step ${n}`));
    while ((await time()) < end) await Bun.sleep(50);
  }

  close() { this.socket?.destroy(); }
}

/** A tag of network NBT as a plain value. */
function tag(r: Reader, type: number): unknown {
  const text = () => { const n = r.bytes(2).readUInt16BE(0); return r.bytes(n).toString("utf8"); };
  const many = <T>(f: () => T) => Array.from({ length: r.i32() }, f);
  switch (type) {
    case 1: return r.i8();
    case 2: return r.bytes(2).readInt16BE(0);
    case 3: return r.i32();
    case 4: return String(r.i64());
    case 5: return r.f32();
    case 6: return r.f64();
    case 7: return many(() => r.i8());
    case 8: return text();
    case 9: { const of = r.u8(); return many(() => tag(r, of)); }
    case 10: {
      const o: Record<string, unknown> = {};
      for (let t = r.u8(); t; t = r.u8()) { const k = text(); o[k] = tag(r, t); }
      return o;
    }
    case 11: return many(() => r.i32());
    case 12: return many(() => String(r.i64()));
  }
  throw new Error(`NBT tag ${type}`);
}

/** A chat component as text: its words, or its translation key and what fills it. */
function words(c: unknown): string {
  if (Array.isArray(c)) return c.map(words).join("");
  if (typeof c !== "object" || c === null) return String(c);
  const o = c as Record<string, unknown>;
  const own = o.translate ? `${o.translate}(${((o.with as unknown[]) ?? []).map(words).join(", ")})` : o.text !== undefined ? String(o.text) : words(o[""] ?? "");
  return own + (Array.isArray(o.extra) ? o.extra.map(words).join("") : "");
}
const chat = (data: Buffer) => { const r = new Reader(data); return words(tag(r, r.u8())); };

async function play(port: number, rcon: number, recording?: Session): Promise<Session> {
  const steps: Step[] = [];
  const c = new Client(recording ? [...recording.steps[0].sent] : undefined);
  await c.join(port, rcon);
  await c.run(10, false); // the player's own first updates belong to the join
  await c.settle();
  const finish = (name: string, sent: Sent[], ticks: number) => {
    steps.push({ name, sent, ticks, got: c.got });
    c.got = [];
    console.log(`  ${name}: ${steps.at(-1)!.got.length} packets back`);
  };
  finish("join", c.joined, 0);
  const plan = recording ? recording.steps.slice(1) : script.map((s) => ({ name: s.name, sent: s.send, ticks: s.ticks ?? 0 }));
  for (const s of plan) {
    for (const p of s.sent) c.send("play", p);
    await c.settle();
    if (s.ticks) await c.run(s.ticks);
    await c.settle();
    finish(s.name, s.sent, s.ticks);
  }
  c.close();
  return { steps };
}

const load = (path: string): Session => JSON.parse(gunzipSync(readFileSync(path)).toString());

/** What each step showed the player: one line per packet, or per block, tag and entity it tells of. Entity ids become
 * the entity's UUID (or, for an orb, its turn). Left out are the clock, and the animals that wander where the player
 * stands: only the player and what the script summoned count. Nor do blocks away from the script's chunk 0, 0 above
 * y 190: how far leaves had fallen and cave water had run when the world froze differs between Java's runs. Chunks are kept apart, since servers stream them when
 * they get to it. */
function facts(session: Session) {
  const who = new Map<number, string>();
  const chunks = new Map<string, Set<string>>();
  let orbs = 0;
  const steps = session.steps.map((step) => ({
    name: step.name,
    facts: step.got.flatMap(({ state, name, body }) => {
      const data = Buffer.from(body, "hex");
      const r = new Reader(data);
      const entity = () => { const id = r.varInt(); return who.get(id) ?? `#${id}`; };
      if (name === "map_chunk") {
        const at = `${r.i32()} ${r.i32()}`;
        chunks.set(at, (chunks.get(at) ?? new Set()).add(body));
        return [];
      }
      if (name === "login") {
        who.set(r.i32(), PLAYER);
        const hard = r.u8(); // the dimensions come out of a hash set, in no order
        return [`login ${hard} ${Array.from({ length: r.varInt() }, () => r.str()).sort().join(" ")} ${r.rest().toString("hex")}`];
      }
      if (name === "update_time" || name === "bundle_delimiter" || name.startsWith("chunk_batch_")) return [];
      const block = (x: number, y: number, z: number, state: number) =>
        x >= 0 && x < 16 && z >= 0 && z < 16 && y > 190 ? [`block ${x} ${y} ${z} is ${state}`] : [];
      if (name === "update_light" && (r.varInt() || r.varInt())) return [];
      if (name === "block_change") {
        const at = r.i64();
        return block(Number(at >> 38n), Number(BigInt.asIntN(12, at)), Number(BigInt.asIntN(26, at >> 12n)), r.varInt());
      }
      if (name === "multi_block_change") {
        const at = r.i64();
        const [x, y, z] = [Number(at >> 42n) * 16, Number(BigInt.asIntN(20, at)) * 16, Number(BigInt.asIntN(22, at >> 20n)) * 16];
        return Array.from({ length: r.varInt() }, () => {
          let v = 0n;
          for (let shift = 0n, b = 128; b & 128; shift += 7n) { b = r.u8(); v |= BigInt(b & 127) << shift; }
          return block(x + Number((v >> 8n) & 15n), y + Number(v & 15n), z + Number((v >> 4n) & 15n), Number(v >> 12n));
        }).flat();
      }
      if (name === "spawn_entity") {
        const id = r.varInt();
        const uuid = r.uuid().toString("hex");
        if (!/^0000000[12]0000000[12]0000000[12]/.test(uuid)) return [];
        who.set(id, uuid);
        return [`${name} ${who.get(id)} ${r.rest().toString("hex")}`];
      }
      if (name === "spawn_entity_experience_orb") {
        const id = r.varInt();
        who.set(id, `orb ${++orbs}`);
        return [`${name} orb ${r.rest().toString("hex")}`];
      }
      if (name === "entity_destroy") return Array.from({ length: r.varInt() }, () => `${name} ${entity()}`).filter((f) => !f.includes("#"));
      if (name === "entity_update_attributes") {
        const of = entity(); // a set again: one line per attribute
        if (of.startsWith("#")) return [];
        return Array.from({ length: r.varInt() }, () => {
          const id = r.varInt();
          const base = r.f64();
          const modifiers = Array.from({ length: r.varInt() }, () => `${r.str()} ${r.f64()} ${r.u8()}`).sort();
          return `${name} ${of} ${id} is ${base} ${modifiers.join(" ")}`;
        });
      }
      if (name === "entity_status") { const id = r.i32(); return who.has(id) ? [`${name} ${who.get(id)} ${r.rest().toString("hex")}`] : []; }
      if (/^(entity_|rel_entity_move$|animation$|damage_event$|hurt_animation$|collect$|set_passengers$|remove_entity_effect$)/.test(name)) {
        const of = entity();
        if (of.startsWith("#")) return [];
        return [`${name} ${of} ${name === "collect" ? `by ${(entity(), entity())}` : r.rest().toString("hex")}`];
      }
      if (name === "system_chat") return [`${name} ${chat(data)}`];
      if (name === "tags") {
        const out: string[] = [];
        for (let n = r.varInt(); n; n--) {
          const registry = r.str();
          for (let k = r.varInt(); k; k--) out.push(`tags ${registry} ${r.str()} ${Array.from({ length: r.varInt() }, () => r.varInt()).join(" ")}`);
        }
        return out;
      }
      // What a mod's packet or a block entity holds may be random (a waystone's name); that it was sent is not.
      if (name === "custom_payload") return [`${name} ${body}`, `${name}_on ${r.str()}`];
      if (name === "tile_entity_data") return [`${name} ${body}`, `${name}_at ${body.slice(0, 18)}`];
      return [`${state === "play" ? "" : `${state} `}${name} ${body}`];
    }),
  }));
  // Which of a tick's commands a block's first look falls between is timing: a step counts by how it leaves each block.
  for (const step of steps) {
    const last = new Map<string, number>();
    const block = (f: string) => (f.startsWith("block ") ? f.slice(0, f.indexOf(" is ")) : "");
    step.facts.forEach((f, i) => { if (block(f)) last.set(block(f), i); });
    step.facts = step.facts.filter((f, i) => !block(f) || last.get(block(f)) === i);
  }
  return { steps, chunks };
}

const count = (list: string[]) => list.reduce((m, f) => m.set(f, (m.get(f) ?? 0) + 1), new Map<string, number>());
const kind = (fact: string) => fact.split(" ")[0] === "configuration" ? fact.split(" ").slice(0, 2).join(" ") : fact.split(" ")[0];
const brief = (fact: string) => (fact.length > 190 ? `${fact.slice(0, 190)}… (${fact.length})` : fact);

/** Java's runs say what the session decides and what is left to chance: whatever every one of them sent, the server
 * without Java must send too, and of the kinds of packet they all sent alike in a step it may send nothing more. */
function compare(blood: Session, java: Session[]): boolean {
  const c = facts(blood);
  const runs = java.map(facts);
  const a = runs[0];
  let held = 0;
  let wrong = 0;
  let moved = 0;
  // A packet on the border of two steps counts for either, as long as the whole session has it as often as Java's.
  const per = (run: typeof c) => run.steps.map((step) => count(step.facts));
  const [mine, theirs] = [per(c), runs.map(per)];
  const total = (steps: Map<string, number>[], f: string) => steps.reduce((n, m) => n + (m.get(f) ?? 0), 0);
  const beside = (steps: Map<string, number>[], i: number, f: string) => [i - 1, i + 1].some((k) => steps[k]?.has(f));
  const settle = (i: number, f: string, extra: boolean) => {
    // Only a chunk that was sent is taken back, and how far streaming got before the player moved is timing.
    const unloaded = f.match(/^unload_chunk (.{8})(.{8})$/)?.slice(1).map((n) => parseInt(n, 16) | 0);
    if (unloaded) {
      const [z, x] = unloaded;
      if (!extra && !c.chunks.has(`${x} ${z}`)) return true;
    }
    const totals = theirs.map((run) => total(run, f));
    const ok = extra
      ? theirs.every((run) => beside(run, i, f)) && total(mine, f) <= Math.max(...totals)
      : beside(mine, i, f) && total(mine, f) >= Math.min(...totals);
    if (ok) moved++;
    return ok;
  };
  a.steps.forEach((step, i) => {
    const z = mine[i];
    const seen = theirs.map((run) => run[i]);
    const missing: string[] = [];
    const extra: string[] = [];
    const varies = new Set<string>();
    let same = 0;
    for (const fact of new Set(seen.flatMap((m) => [...m.keys()]))) {
      const times = seen.map((m) => m.get(fact) ?? 0);
      const [least, got] = [Math.min(...times), z.get(fact) ?? 0];
      if (least !== Math.max(...times)) varies.add(kind(fact));
      same += Math.min(least, got);
      if (got < least && !settle(i, fact, false)) missing.push(fact);
    }
    for (const [fact, got] of z) if (got > Math.max(...seen.map((m) => m.get(fact) ?? 0)) && !varies.has(kind(fact)) && !settle(i, fact, true)) extra.push(fact);
    held += same;
    wrong += missing.length + extra.length;
    console.log(`${missing.length || extra.length ? "DIFF" : "same"}  ${step.name}: ${same} alike${varies.size ? `, left to chance on Java: ${[...varies].join(" ")}` : ""}`);
    for (const f of step.facts.filter((f) => f.startsWith("system_chat") && !missing.includes(f) && z.has(f))) console.log(`        ${f.slice(12, 200)}`);
    for (const f of missing.slice(0, 12)) console.log(`   Java only   ${brief(f)}`);
    for (const f of extra.slice(0, 12)) console.log(`   Blood only  ${brief(f)}`);
  });
  let alike = 0;
  let unlike = 0;
  for (const [at, sent] of a.chunks) {
    const got = c.chunks.get(at);
    const sure = [...sent].filter((s) => runs.every((run) => run.chunks.get(at)?.has(s)));
    if (!got || !sure.length) continue;
    if (sure.some((s) => got.has(s))) alike++;
    else { unlike++; console.log(`   chunk ${at} differs`); }
  }
  console.log(`${unlike ? "DIFF" : "same"}  chunks: ${alike} alike`);
  console.log(`RESULT ${wrong + unlike ? "DIFFERENT" : "SAME"}: ${held + alike} answers alike, ${wrong + unlike} not, ${moved} a step apart`);
  return wrong + unlike === 0;
}

const [mode, ...rest] = process.argv.slice(2);
if (mode === "record" || mode === "replay") {
  const t0 = performance.now();
  const session = await play(Number(rest[0]), Number(rest[1]), mode === "replay" ? load(rest[3]) : undefined);
  writeFileSync(rest[2], gzipSync(JSON.stringify(session)));
  console.log(`${mode}ed ${session.steps.length} steps in ${((performance.now() - t0) / 1000).toFixed(1)} s`);
  process.exit(0);
}
if (mode === "compare" && rest.length >= 3) process.exit(compare(load(rest[0]), rest.slice(1).map(load)) ? 0 : 1);
throw new Error("usage: pack-session.ts record <port> <rcon port> <out> | replay <port> <rcon port> <out> <recording> | compare <blood> <java> <java> [java...]");
