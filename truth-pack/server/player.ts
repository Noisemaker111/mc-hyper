// The windowless player of every release and loader: the repo's own protocol bot, taught each version's
// layouts from the pack, writing down every packet both ways. Recorder only; nothing here is scored with.
import { Bot, type BotOptions } from "../../tools/bot/bot.ts";
import packetTable from "../../tools/bot/packets.json";
import { Framer, Reader, Writer } from "../../tools/bot/proto.ts";
import { varint, version, type Version } from "./wire.ts";

const EMPTY = { blockId: -1, present: false, itemCount: 0 };
export type Rcon = (command: string) => Promise<string>;

export class Player extends Bot {
  readonly v: Version;
  readonly lines: string[] = [];
  readonly began = Date.now();
  /** The window open now, and every entity of a kind in the order they came. */
  window = 0;
  private me = 0;
  heard?: (name: string, body: Buffer) => void;
  private windowState = 0;
  readonly seen = new Map<string, number[]>();
  private sequence = 0;

  constructor(o: Omit<BotOptions, "viewDistance" | "chunksPerTick">, private readonly rcon: Rcon) {
    const v = version(o.version);
    (packetTable as any)[o.version] ??= { protocol: v.protocol, states: Object.fromEntries(Object.entries(v.data.states).map(([s, dirs]) => [s, Object.fromEntries(Object.entries(dirs).map(([d, { names }]) => [d, Object.fromEntries(Object.entries(names).map(([id, n]) => [n, Number(id)]))]))])) };
    super({ ...o, viewDistance: 4, chunksPerTick: 20 });
    this.v = v;
    const handle = (this as any).handle.bind(this);
    this.framer = new Framer((id, r) => { const body = r.buf.subarray(r.off); this.note("S", Buffer.concat([varint(id), body])); this.watch(this.v.name(this.state, "toClient", id), Buffer.from(body)); handle(id, r); });
    (this as any).handlePlay = this.playing.bind(this);
    (this as any).clientInfo = (state: string) => super.send("settings", this.v.write(state as any, "toServer", "settings", {
      locale: "en_us", viewDistance: 4, chatFlags: 0, chatColors: true, skinParts: 127, mainHand: 1, enableServerListing: true, particleStatus: 0 }).subarray(1), state as any);
  }
  note(kind: string, what: Buffer | string) { this.lines.push(`${Date.now() - this.began} ${kind} ${typeof what === "string" ? what : what.toString("hex")}`); }

  override send(name: string, body: Writer | Buffer = Buffer.alloc(0), state = this.state) {
    if (this.closed) return;
    const b = body instanceof Writer ? body.done() : body;
    this.note("C", Buffer.concat([varint((this as any).id(state, "toServer", name)), b]));
    super.send(name, b, state);
  }
  /** One of the player's own packets, by its fields; ones the release has no use for are left out. */
  tell(name: string, fields: any = {}) { const b = this.v.write("play", "toServer", name, fields); this.send(name, b.subarray(1)); }

  private watch(name: string | undefined, body: Buffer) {
    if (this.state !== "play" || !name) return;
    this.heard?.(name, body);
    if (/^(open_window|spawn_entity|spawn_entity_living|window_items|set_slot|close_window)$/.test(name)) try {
      const p = this.v.read("play", "toClient", name, body);
      if (name === "open_window") this.window = p.windowId;
      else if (name === "close_window") this.window = 0;
      else if (p.stateId !== undefined) this.windowState = p.stateId;
      else if (name.startsWith("spawn")) {
        const kind = (name === "spawn_entity" && this.v.protocol < 477 ? this.v.data.objects : this.v.data.entities)[p.type] ?? `entity ${p.type}`;
        this.seen.set(kind, [...(this.seen.get(kind) ?? []), p.entityId]);
      }
    } catch { /* what a mod added to an item is no business of the player's */ }
  }

  private playing(name: string, r: Reader) {
    const pv = this.v.protocol, body = Buffer.from(r.buf.subarray(r.off));
    if (name === "position") {
      const p = this.v.read("play", "toClient", name, body), rel = (k: string, bit: number) => (typeof p.flags === "object" ? p.flags[k] : p.flags & bit);
      this.x = (rel("x", 1) ? this.x : 0) + p.x; this.y = (rel("y", 2) ? this.y : 0) + p.y; this.z = (rel("z", 4) ? this.z : 0) + p.z;
      this.yaw = p.yaw; this.pitch = p.pitch;
      if (this.has("play", "toServer", "teleport_confirm")) this.tell("teleport_confirm", { teleportId: p.teleportId, x: this.x, y: this.y, z: this.z, yRot: this.yaw, xRot: this.pitch });
      // Since 26 the confirmation is the client's position for the tick, and a second one in a tick is a kick.
      if (!JSON.stringify(this.v.data.states.play!.toServer.types.packet_teleport_confirm ?? "").includes("yRot")) this.tell("position_look", { x: this.x, y: this.y, z: this.z, yaw: this.yaw, pitch: this.pitch });
      if (!this.spawned) { this.spawned = true; if (this.has("play", "toServer", "player_loaded")) this.tell("player_loaded"); this.onSpawn?.(); }
      return;
    }
    if (name === "keep_alive") return this.send("keep_alive", body);
    // A click the server answers with its own view of the window is acknowledged, or it takes no more.
    if (name === "transaction") { const p = this.v.read("play", "toClient", name, body); if (!p.accepted) this.tell("transaction", { ...p, accepted: true }); return; }
    if (name === "update_health" || name === "custom_payload") return;
    if (name === "login") this.me = body.readInt32BE(0);
    if (name === "login" && pv < 764) (this as any).clientInfo("play");
    if (["login", "ping", "chunk_batch_finished", "kick_disconnect", "start_configuration"].includes(name)) (Bot.prototype as any).handlePlay.call(this, name, new Reader(body));
  }

  // ---- what a player does ----------------------------------------------------------------------

  /** Runs a command as the console. Heights are written `@100`, so that they can be told apart from other numbers. */
  async command(text: string) {
    this.note("R", text);
    const reply = await this.rcon(text.replace(/@(-?\d+)/g, "$1"));
    this.note("A", reply.trim().replaceAll("\n", " / "));
    return reply;
  }
  type(text: string) {
    if (text.startsWith("/") && this.has("play", "toServer", "chat_command")) this.tell("chat_command", { command: text.slice(1), timestamp: Date.now(), salt: 0 });
    else if (this.has("play", "toServer", "chat_message")) this.tell("chat_message", { message: text, timestamp: Date.now(), salt: 0 });
    else this.tell("chat", { message: text });
  }
  hold(slot: number) { this.tell("held_item_slot", { slotId: slot }); }
  swing() { this.tell(this.has("play", "toServer", "arm_animation") ? "arm_animation" : "punch"); }
  /** A right click on the face of a block: 1 is its top. */
  useOn(x: number, y: number, z: number, face = 1) {
    const old = this.v.protocol < 315, at = (n: number) => (old ? n * 16 : n);
    this.tell("block_place", { hand: 0, location: { x, y, z }, direction: face, heldItem: EMPTY, cursorX: at(0.5), cursorY: at(face === 1 ? 1 : 0.5), cursorZ: at(0.5), sequence: ++this.sequence });
    if (this.has("play", "toServer", "arm_animation")) this.swing();
  }
  useHeld() {
    if (this.has("play", "toServer", "use_item")) this.tell("use_item", { hand: 0, sequence: ++this.sequence, rotation: { x: this.yaw, y: this.pitch } });
    else this.tell("block_place", { location: { x: -1, y: -1, z: -1 }, direction: -1, heldItem: EMPTY });
  }
  /** 0 starts on a block, 2 has broken it, 3 drops the whole stack held, 4 one of it, 5 lets go of an item. */
  dig(status: number, x = 0, y = 0, z = 0, face = 1) { this.tell("block_dig", { status, location: { x, y, z }, face, sequence: ++this.sequence }); }
  click(slot: number, button = 0, mode = 0) {
    const hashed = this.v.protocol >= 770;
    this.tell("window_click", { windowId: this.window, stateId: this.windowState, slot, mouseButton: button, action: ++this.sequence, mode, item: EMPTY, changedSlots: [], cursorItem: hashed ? undefined : EMPTY });
  }
  shut() { this.tell("close_window", { windowId: this.window }); this.window = 0; }
  hit(kind: string) {
    const id = this.seen.get(kind)?.at(-1);
    if (id === undefined) return;
    if (this.has("play", "toServer", "attack")) this.tell("attack", { entityId: id });
    else this.tell("use_entity", { target: id, mouse: 1, hand: 0, sneaking: false });
    this.swing();
  }
  /** 0 crouches and 1 stands up again. */
  crouch(on: boolean) { this.tell("entity_action", { entityId: this.me, actionId: on ? 0 : 1, jumpBoost: 0 }); }
  respawn() { this.tell("client_command", { payload: 0, actionId: 0 }); }
  walk(x: number, y: number, z: number) { this.x = x; this.y = y; this.z = z; this.tell("position_look", { x, y, z, yaw: this.yaw, pitch: this.pitch, onGround: true, flags: { onGround: true } }); }

  /** Ends a step: what came since the last one is what it showed. */
  async step(name: string, wait = 600) { await Bun.sleep(wait); if (this.closed) throw new Error(`${name}: ${this.closeReason}`); this.note("K", name); }
}
