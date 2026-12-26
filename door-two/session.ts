// One player's session on a modded 1.21.1 server: the script, the client that plays or replays it, and the comparison
// of what two servers answered. `record.ts` plays it against real Java, `score.ts` replays it against the pack with no Java.
// The server needs `online-mode=false`, RCON on (its port is the last thing a starting server opens) and the player
// `DoorBot` in `ops.json`. A replay sends the recorded bytes and makes up only what a protocol answer must quote:
// keep-alive and ping ids, teleport ids.
import { connect, type Socket } from "node:net";
import { createHash } from "node:crypto";
import { BUILTIN_CHANNELS, encodeCommonRegister, encodeCommonVersion, encodeDinnerbone, encodeKnownDataMapsReply, encodeModdedQuery, FLOW_SERVERBOUND, parseCommonRegister, parseKnownDataMaps, parseNetworkSetup, parseSetupFailed, PROTO_CONFIGURATION, PROTO_PLAY, type NfChannels } from "../tools/bot/neoforge.ts";
import { Framer, Reader, Writer, offlineUuid } from "../tools/bot/proto.ts";
import table from "../tools/bot/packets.json";

export const PLAYER = "DoorBot";
const states = table["1.21.1"].states as Record<string, { toClient: Record<string, number>; toServer: Record<string, number> }>;
const names = (state: string) => new Map(Object.entries(states[state].toClient).map(([n, id]) => [id, n]));
const incoming: Record<string, Map<number, string>> = { login: names("login"), configuration: names("configuration"), play: names("play") };
const out = (state: string, name: string) => {
  const id = states[state].toServer[name];
  if (id === undefined) throw new Error(`no packet ${state}/${name}`);
  return id;
};

export type Sent = { name: string; body: string };
type Step = { name: string; sent: Sent[]; ticks: number; got: { state: string; name: string; body: string }[] };
export type Session = { steps: Step[] };
/** What a session is recorded for: the client packets, step by step. */
export type Plan = { name: string; sent: Sent[]; ticks: number }[];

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
const everything: { name: string; needs?: string; send: Sent[]; ticks?: number }[] = [
  { name: "stage", send: ["tick freeze", "time set 6000", "weather clear", "gamemode creative", "tp @s 8.5 200 8.5 0 90", "fill 0 199 0 15 199 15 minecraft:stone", "fill 0 200 0 15 210 15 minecraft:air", "kill @e[type=!player]"].map(command), ticks: 5 },
  { needs: "fabric-api", name: "fabric-api: convention tags and commands", send: ["give @s minecraft:iron_ingot 3", "execute if items entity @s container.* #c:ingots", "execute if items entity @s container.* #c:gems", "clear @s", "fabric_test_unknown"].map(command) },
  { needs: "waystones", name: "waystones: take one", send: [command("item replace entity @s hotbar.0 with waystones:waystone"), command("item replace entity @s hotbar.1 with waystones:warp_stone"), command("tp @s 5.5 200 5.5 0 45")] },
  { needs: "waystones", name: "waystones: put it down", send: [held(0), useOn(5, 199, 8, 1, 1)], ticks: 5 },
  { needs: "waystones", name: "waystones: what it made", send: ["execute if block 5 200 8 waystones:waystone[half=lower]", "execute if block 5 201 8 waystones:waystone[half=upper]", "execute if data block 5 200 8 UUID", "data get block 5 200 8 id"].map(command) },
  { needs: "waystones", name: "waystones: use it", send: [close(1), held(2), useOn(5, 200, 8, 2, 2)], ticks: 5 },
  { needs: "waystones", name: "waystones: break it", send: [close(1), close(2), command("setblock 5 200 8 minecraft:air"), command("execute if block 5 201 8 minecraft:air")], ticks: 5 },
  { needs: "clumps", name: "clumps: orbs of different worth join", send: ["summon minecraft:experience_orb 12.5 200.2 12.5 {Value:3s,UUID:[I;1,1,1,1]}", "summon minecraft:experience_orb 12.5 200.2 12.5 {Value:7s,UUID:[I;1,1,1,2]}", "summon minecraft:experience_orb 12.5 200.2 12.5 {Value:17s,UUID:[I;1,1,1,3]}", "summon minecraft:experience_orb 12.5 200.2 12.5 {Value:37s,UUID:[I;1,1,1,4]}"].map(command), ticks: 60 },
  { needs: "clumps", name: "clumps: how many are left", send: ["execute if entity @e[type=minecraft:experience_orb]", "execute as @e[type=minecraft:experience_orb] run data get entity @s clumpedMap", "execute as @e[type=minecraft:experience_orb] run data get entity @s Value"].map(command) },
  { needs: "clumps", name: "clumps: one touch gives them all", send: ["gamemode survival", "experience set @s 0 levels", "experience set @s 0 points", "tp @s 12.5 200 12.5"].map(command), ticks: 10 },
  { needs: "clumps", name: "clumps: what the player got", send: ["experience query @s levels", "experience query @s points", "execute if entity @e[type=minecraft:experience_orb]", "gamemode creative", "tp @s 5.5 200 5.5"].map(command) },
  { needs: "letmedespawn", name: "let me despawn: a zombie picks up a sword", send: ["gamerule mobGriefing true", "summon minecraft:zombie 12.5 200 3.5 {CanPickUpLoot:1b,IsBaby:0b,NoAI:0b,UUID:[I;2,2,2,1],ArmorItems:[{},{},{},{id:\"minecraft:stone\",count:1}]}", "summon minecraft:item 12.5 200 3.5 {Item:{id:\"minecraft:diamond_sword\",count:1},PickupDelay:0s,UUID:[I;2,2,2,2]}"].map(command), ticks: 10 },
  { needs: "letmedespawn", name: "let me despawn: it may still despawn", send: ["data get entity 00000002-0000-0002-0000-000200000001 HandItems[0].id", "data get entity 00000002-0000-0002-0000-000200000001 PersistenceRequired", "kill 00000002-0000-0002-0000-000200000001"].map(command), ticks: 25 },
  { needs: "ferritecore", name: "ferritecore: block states", send: ["setblock 2 200 2 minecraft:redstone_wire", "setblock 3 200 2 minecraft:lever[face=floor,facing=north,powered=true]", "setblock 2 200 3 minecraft:oak_stairs[facing=east]", "setblock 2 200 4 minecraft:oak_stairs[facing=north]", "setblock 8 200 2 minecraft:oak_fence", "setblock 9 200 2 minecraft:oak_fence", "execute if block 2 200 2 minecraft:redstone_wire[east=side,power=15]", "execute if block 8 200 2 minecraft:oak_fence[east=true,west=false]"].map(command), ticks: 4 },
  { name: "vanilla: water flows, sand falls, a chest keeps", send: ["setblock 8 203 12 minecraft:sand", "setblock 11 200 8 minecraft:water", "setblock 14 200 14 minecraft:chest{Items:[{Slot:4b,id:\"waystones:waystone\",count:2}]}", "data get block 14 200 14 Items"].map(command), ticks: 40 },
  { name: "vanilla: what they became", send: ["execute if block 8 200 12 minecraft:sand", "execute if block 12 200 8 minecraft:water", "execute if block 14 200 8 minecraft:water", "data get block 14 200 14 Items[0]"].map(command) },
  { name: "clean up", send: ["fill 0 200 0 15 210 15 minecraft:air"].map(command), ticks: 5 },
  { name: "vanilla: what is left for the save", send: ["setblock 3 200 3 minecraft:chest{Items:[{Slot:0b,id:\"minecraft:diamond\",count:5},{Slot:9b,id:\"minecraft:enchanted_book\",count:1,components:{\"minecraft:stored_enchantments\":{levels:{\"minecraft:mending\":1}}}}]}", "setblock 4 200 3 minecraft:oak_stairs[facing=west,half=top]", "setblock 5 200 3 minecraft:oak_sign{front_text:{messages:['\"door\"','\"two\"','\"\"','\"\"']}}", "item replace entity @s hotbar.4 with minecraft:diamond_pickaxe[damage=7]", "experience set @s 12 levels"].map(command), ticks: 5 },
  { needs: "waystones", name: "waystones: one is left for the save", send: ["item replace entity @s hotbar.5 with waystones:warp_stone"].map(command) },
  { name: "thaw", send: ["tick unfreeze"].map(command) },
];
/** The script for a pack with these mods. */
export const script = (mods: Set<string>): Plan => everything.filter((s) => !s.needs || mods.has(s.needs)).map((s) => ({ name: s.name, sent: s.send, ticks: s.ticks ?? 0 }));

const open = (to: number) => new Promise<Socket | Error>((done) => {
  const s = connect({ host: "127.0.0.1", port: to }, () => done(s));
  s.once("error", done);
});

/** Wait until the server has opened its RCON port, the last thing it does. */
export async function up(rcon: number) {
  for (const end = Date.now() + 270_000; ; await Bun.sleep(200)) {
    const ready = await open(rcon);
    if (!(ready instanceof Error)) { ready.destroy(); return; }
    if (Date.now() > end) throw new Error("the server did not start in 270 s");
  }
}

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
  private parts: Buffer[] = [];

  /** `channels`: what a NeoForge client with the pack's mods declares; none for Fabric. */
  constructor(private replayed?: Sent[], private channels?: NfChannels) {
    this.framer = new Framer((id, r) => this.take(id, r.rest()));
  }

  async join(port: number, rcon: number) {
    await up(rcon);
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
    if (!s || s.name !== name) throw new Error(`the recording has ${s?.name ?? "nothing"} where this server wants ${name}; the server sent: ${this.got.map((g) => g.name === "custom_payload" ? Buffer.from(g.body.slice(0, 120), "hex").toString("latin1").replace(/[^\x20-\x7e]+/g, " ").trim().split(" ")[0] : g.name).filter((n, i, all) => n !== all[i - 1]).join(", ")}`);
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
    if (name === "custom_payload") {
      // NeoForge cuts a large packet into pieces: 1 opens, 2 closes.
      const s = new Reader(data);
      if (s.str() === "neoforge:split") {
        const piece = s.bytes(s.varInt());
        if (piece[0] === 1) this.parts = [];
        this.parts.push(Buffer.from(piece.subarray(1)));
        if (piece[0] !== 2) return;
        const whole = new Reader(Buffer.concat(this.parts));
        this.parts = [];
        return this.take(whole.varInt(), whole.rest());
      }
    }
    this.got.push({ state, name, body: data.toString("hex") });
    if (state === "configuration") {
      if (name === "custom_payload") {
        const channel = r.str();
        if (this.channels || this.neoforge(channel)) this.negotiate(channel, new Reader(r.rest()));
        else if (channel === "minecraft:register") {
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

  /** A server that asks NeoForge's question is one, also in a replay. */
  private neoforge(channel: string) {
    if (channel === "neoforge:register") this.channels = new Map();
    return !!this.channels;
  }

  /** What a NeoForge client with the pack's mods answers while joining (tools/bot/neoforge.ts has the formats). */
  private negotiate(channel: string, r: Reader) {
    const say = (id: string, make: () => Buffer) => this.say("custom_payload", () => body((w) => w.str(id).push(make())));
    if (channel === "neoforge:register") say(channel, () => encodeModdedQuery(this.channels!));
    else if (channel === "neoforge:network") say("minecraft:register", () => encodeDinnerbone(new Set([...BUILTIN_CHANNELS, ...(parseNetworkSetup(r).get(PROTO_CONFIGURATION) ?? [])])));
    else if (channel === "neoforge:modded_network_setup_failed") throw new Error(`the server refuses the channels: ${parseSetupFailed(r).map((f) => `${f.kind} ${f.id}`).join(", ").slice(0, 600)}`);
    else if (channel === "c:version") say(channel, () => encodeCommonVersion([1]));
    else if (channel === "c:register") say(channel, () => encodeCommonRegister(parseCommonRegister(r).version, "play", [...(this.channels!.get(PROTO_PLAY)?.values() ?? [])].filter((c) => c.optional && c.flow !== FLOW_SERVERBOUND).map((c) => c.id)));
    else if (channel === "neoforge:frozen_registry_sync_completed") say(channel, () => Buffer.alloc(0));
    else if (channel === "neoforge:known_registry_data_maps") say("neoforge:known_registry_data_maps_reply", () => encodeKnownDataMapsReply(parseKnownDataMaps(r)));
    else if (channel === "neoforge:extensible_enum_data") say("neoforge:extensible_enum_ack", () => Buffer.alloc(0));
    else if (channel === "neoforge:feature_flags") say("neoforge:feature_flags_ack", () => Buffer.alloc(0));
    else if (channel === "unrestricted:server_settings") say("unrestricted:account_report", () => Buffer.from([0, 0, 0, 1, 1]));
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

/** Join, play every step, leave. A replay's first step is what the recorded client said while joining. What came back
 * before the server failed is kept, with the reason. */
export async function play(port: number, rcon: number, plan: Plan, replay: boolean, channels: NfChannels | undefined, say: (line: string) => void): Promise<Session & { failed?: string }> {
  const steps: Step[] = [];
  const c = new Client(replay ? [...plan[0].sent] : undefined, channels);
  const finish = (name: string, sent: Sent[], ticks: number) => {
    steps.push({ name, sent, ticks, got: c.got });
    c.got = [];
    say(`  ${name}: ${steps.at(-1)!.got.length} packets back`);
  };
  try {
    await c.join(port, rcon);
    await c.run(10, false); // the player's own first updates belong to the join
    await c.settle();
    finish("join", c.joined, 0);
    for (const s of replay ? plan.slice(1) : plan) {
      for (const p of s.sent) c.send("play", p);
      await c.settle();
      if (s.ticks) await c.run(s.ticks);
      await c.settle();
      finish(s.name, s.sent, s.ticks);
    }
  } catch (e) {
    c.close();
    return { steps, failed: (e as Error).message };
  }
  c.close();
  return { steps };
}

/** Facts per step, and each chunk's bytes by position. */
export type Seen = { steps: { name: string; facts: string[] }[]; chunks: Record<string, string[]> };
const hash = (text: string) => createHash("sha256").update(text).digest("hex").slice(0, 16);
/** A long fact keeps its start and stands for the rest by its hash. */
const short = (fact: string) => (fact.length > 160 ? `${fact.slice(0, 110)}… ${fact.length} ${hash(fact)}` : fact);

/** What each step showed the player: one line per packet, or per block, tag and entity it tells of. Entity ids become
 * the entity's UUID (or, for an orb, its turn). Left out are the clock, and the animals that wander where the player
 * stands: only the player and what the script summoned count. Nor do blocks away from the script's chunk 0, 0 above
 * y 190: how far leaves had fallen and cave water had run when the world froze differs between Java's runs. Chunks are kept apart, since servers stream them when
 * they get to it. */
export function facts(session: Session): Seen {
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
        chunks.set(at, (chunks.get(at) ?? new Set()).add(hash(body)));
        return [];
      }
      if (name === "login") {
        who.set(r.i32(), PLAYER);
        const hard = r.u8(); // the dimensions come out of a hash set, in no order
        return [`login ${hard} ${Array.from({ length: r.varInt() }, () => r.str()).sort().join(" ")} ${r.rest().toString("hex")}`];
      }
      if (name === "player_info" && body.startsWith("10")) return []; // the ping, told every 30 seconds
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
  for (const step of steps) step.facts = step.facts.map(short);
  return { steps, chunks: Object.fromEntries([...chunks].map(([at, all]) => [at, [...all]])) };
}

const count = (list: string[]) => list.reduce((m, f) => m.set(f, (m.get(f) ?? 0) + 1), new Map<string, number>());
export const kind = (fact: string) => fact.split(" ")[0] === "configuration" ? fact.split(" ").slice(0, 2).join(" ") : fact.split(" ")[0];

export type Verdict = { step: string; held: number; missing: string[]; extra: string[]; chance: string[] };

/** Java's runs say what the session decides and what is left to chance: whatever every one of them sent, the server
 * without Java must send too, and of the kinds of packet they all sent alike in a step it may send nothing more. */
export function compare(blood: Seen, java: Seen[]): { steps: Verdict[]; chunks: { alike: number; unlike: string[] }; moved: number } {
  let moved = 0;
  // A packet on the border of two steps counts for either, as long as the whole session has it as often as Java's.
  const per = (run: Seen) => java[0].steps.map((_, i) => count(run.steps[i]?.facts ?? []));
  const [mine, theirs] = [per(blood), java.map(per)];
  const total = (steps: Map<string, number>[], f: string) => steps.reduce((n, m) => n + (m.get(f) ?? 0), 0);
  const beside = (steps: Map<string, number>[], i: number, f: string) => [i - 1, i + 1].some((k) => steps[k]?.has(f));
  const settle = (i: number, f: string, extra: boolean) => {
    // Only a chunk that was sent is taken back, and how far streaming got before the player moved is timing.
    const unloaded = f.match(/^unload_chunk (.{8})(.{8})$/)?.slice(1).map((n) => parseInt(n, 16) | 0);
    if (unloaded) {
      const [z, x] = unloaded;
      if (!extra && !blood.chunks[`${x} ${z}`]) return true;
    }
    const totals = theirs.map((run) => total(run, f));
    const ok = extra
      ? theirs.every((run) => beside(run, i, f)) && total(mine, f) <= Math.max(...totals)
      : beside(mine, i, f) && total(mine, f) >= Math.min(...totals);
    if (ok) moved++;
    return ok;
  };
  const steps = java[0].steps.map((step, i): Verdict => {
    const seen = theirs.map((run) => run[i]);
    const [missing, extra, varies] = [[] as string[], [] as string[], new Set<string>()];
    let held = 0;
    for (const fact of new Set(seen.flatMap((m) => [...m.keys()]))) {
      const times = seen.map((m) => m.get(fact) ?? 0);
      const [least, got] = [Math.min(...times), mine[i].get(fact) ?? 0];
      if (least !== Math.max(...times)) varies.add(kind(fact));
      held += Math.min(least, got);
      if (got < least && !settle(i, fact, false)) missing.push(fact);
    }
    for (const [fact, got] of mine[i]) if (got > Math.max(...seen.map((m) => m.get(fact) ?? 0)) && !varies.has(kind(fact)) && !settle(i, fact, true)) extra.push(fact);
    return { step: step.name, held, missing, extra, chance: [...varies] };
  });
  let alike = 0;
  const unlike: string[] = [];
  for (const [at, sent] of Object.entries(java[0].chunks)) {
    if (!java.every((run) => run.chunks[at])) continue; // how far streaming got is timing
    const got = blood.chunks[at];
    const sure = sent.filter((s) => java.every((run) => run.chunks[at].includes(s)));
    // A chunk every Java run sent has to come, also one whose bytes differ among them.
    if (!got) unlike.push(`${at} never came`);
    else if (!sure.length) continue;
    else if (sure.some((s) => got.includes(s))) alike++;
    else unlike.push(at);
  }
  return { steps, chunks: { alike, unlike }, moved };
}
