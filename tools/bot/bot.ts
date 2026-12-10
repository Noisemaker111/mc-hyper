// One headless offline-mode protocol bot: login, configuration (1.20.2+), FML3 login handshake (Forge), keepalive,
// teleport confirm, chunk batch acks, flying movement that pulls chunks, and per-bot latency/bytes counters.
import { connect, type Socket } from "node:net";
import { Framer, Reader, Writer, offlineUuid, printable } from "./proto.ts";
import { FmlHandshake } from "./fml.ts";
import packetTable from "./packets.json";

type Dir = "toClient" | "toServer";
type State = "handshaking" | "login" | "configuration" | "play";

export interface BotOptions {
  host: string;
  port: number;
  name: string;
  version: string; // key in packets.json, e.g. "1.21.1"
  forge?: boolean; // send the FML3 marker and answer the Forge login handshake
  viewDistance: number;
  chunksPerTick: number; // what this client reports in chunk_batch_received (1.20.2+)
  log?: (msg: string) => void;
}

export interface BotStats {
  bytesIn: number;
  bytesOut: number;
  packetsIn: number;
  packetsOut: number;
  chunks: number;
  chunkLatMs: number[];
  rttMs: number[];
  keepalives: number;
  teleports: number;
  deaths: number;
}

const ids = (v: string) => {
  const t = (packetTable as any)[v];
  if (!t) throw new Error(`no packet table for ${v}; run bun tools/bot/gen-packets.ts ${v}`);
  return t;
};

export class Bot {
  sock!: Socket;
  framer: Framer;
  state: State = "handshaking";
  table: any;
  inv: Record<string, Record<string, Record<number, string>>> = {};
  x = 0; y = 0; z = 0; yaw = 0; pitch = 0;
  spawned = false;
  closed = false;
  closeReason = "";
  stats: BotStats = { bytesIn: 0, bytesOut: 0, packetsIn: 0, packetsOut: 0, chunks: 0, chunkLatMs: [], rttMs: [], keepalives: 0, teleports: 0, deaths: 0 };
  /** chunk key -> ms timestamp when it first came within view range of a position we sent */
  private inRangeSince = new Map<number, number>();
  private have = new Set<number>();
  private rttPending = new Map<number, number>();
  private rttSeq = 1;
  private fml?: FmlHandshake;
  private lastCx = 1 << 30; private lastCz = 1 << 30;
  onSpawn?: () => void;
  onClose?: (reason: string) => void;
  onPosition?: () => void;

  constructor(public o: BotOptions) {
    this.table = ids(o.version);
    for (const [st, dirs] of Object.entries<any>(this.table.states))
      for (const [dir, byName] of Object.entries<Record<string, number>>(dirs)) {
        const m: Record<number, string> = {};
        for (const [n, id] of Object.entries(byName)) m[id] = n;
        ((this.inv[st] ??= {}) as any)[dir] = m;
      }
    this.framer = new Framer((id, r) => this.handle(id, r));
    if (o.forge) this.fml = new FmlHandshake((tx, data) => this.loginResponse(tx, data), o.log);
  }

  private id(state: State, dir: Dir, name: string): number {
    const v = this.table.states[state]?.[dir]?.[name];
    if (v === undefined) throw new Error(`${this.o.version} has no ${state}/${dir}/${name}`);
    return v;
  }
  has(state: State, dir: Dir, name: string) { return this.table.states[state]?.[dir]?.[name] !== undefined; }

  send(name: string, body: Writer | Buffer = Buffer.alloc(0), state = this.state) {
    if (this.closed) return;
    const b = body instanceof Writer ? body.done() : body;
    const f = this.framer.frame(this.id(state, "toServer", name), b);
    this.stats.bytesOut += f.length;
    this.stats.packetsOut++;
    this.sock.write(f);
  }

  start(): Promise<void> {
    return new Promise((resolve, reject) => {
      this.sock = connect({ host: this.o.host, port: this.o.port, noDelay: true });
      this.sock.on("connect", () => {
        const host = this.o.forge ? `${this.o.host}\0FML3\0` : this.o.host;
        this.send("set_protocol", new Writer().varInt(this.table.protocol).str(host).u16(this.o.port).varInt(2), "handshaking");
        this.state = "login";
        const w = new Writer().str(this.o.name);
        // by protocol number: <=758 (1.18.2) name only; 761-763 (1.19.3-1.20.1) has-uuid flag + uuid; 764+ uuid
        const pv = this.table.protocol as number;
        if (pv >= 764) w.push(offlineUuid(this.o.name));
        else if (pv >= 761) w.bool(true).push(offlineUuid(this.o.name));
        else if (pv > 758) throw new Error(`login_start for protocol ${pv} (1.19-1.19.2 signature data) is not implemented`);
        this.send("login_start", w);
        resolve();
      });
      this.sock.on("data", (d: Buffer) => {
        try { this.framer.feed(d); } catch (e: any) { this.close(`decode error: ${e.message}`); }
      });
      this.sock.on("error", (e) => { if (!this.spawned) reject(e); this.close(`socket error: ${e.message}`); });
      this.sock.on("close", () => this.close(this.closeReason || "socket closed"));
    });
  }

  close(reason: string) {
    if (this.closed) return;
    this.closed = true;
    this.closeReason = reason;
    this.stats.bytesIn = this.framer.bytesIn;
    try { this.sock.destroy(); } catch {}
    this.onClose?.(reason);
  }

  private loginResponse(tx: number, data: Buffer | null) {
    const w = new Writer().varInt(tx);
    if (data) w.bool(true).push(data); else w.bool(false);
    this.send("login_plugin_response", w, "login");
  }

  private clientInfo(state: State) {
    // locale, view distance, chat mode, chat colors, skin parts, main hand, text filtering, server listing
    const w = new Writer().str("en_us").u8(this.o.viewDistance).varInt(0).bool(true).u8(0x7f).varInt(1);
    const pv = this.table.protocol as number;
    if (pv >= 755) w.bool(false); // text filtering (1.17+)
    if (pv >= 757) w.bool(true); // server listing (1.18+)
    this.send("settings", w, state);
  }

  private handle(id: number, r: Reader) {
    this.stats.packetsIn++;
    const name = this.inv[this.state]?.toClient?.[id] ?? `?${id}`;
    switch (this.state) {
      case "login": return this.handleLogin(name, r);
      case "configuration": return this.handleConfig(name, r);
      case "play": return this.handlePlay(name, r);
    }
  }

  private handleLogin(name: string, r: Reader) {
    switch (name) {
      case "compress": this.framer.threshold = r.varInt(); break;
      case "disconnect": this.close(`login disconnect: ${printable(r.rest())}`); break;
      case "encryption_begin": this.close("server is in online mode; bots need online-mode=false"); break;
      case "login_plugin_request": {
        const tx = r.varInt();
        const channel = r.str();
        if (this.fml && this.fml.handles(channel)) this.fml.onQuery(tx, channel, r.rest());
        else this.loginResponse(tx, null);
        break;
      }
      case "success":
        if (this.has("login", "toServer", "login_acknowledged")) {
          this.send("login_acknowledged");
          this.state = "configuration";
          this.send("custom_payload", new Writer().str("minecraft:brand").str("vanilla"));
          this.clientInfo("configuration");
        } else {
          this.state = "play";
        }
        break;
    }
  }

  private handleConfig(name: string, r: Reader) {
    switch (name) {
      case "keep_alive": this.send("keep_alive", new Writer().i64(r.i64())); this.stats.keepalives++; break;
      case "ping": this.send("pong", new Writer().i32(r.i32())); break;
      case "select_known_packs": this.send("select_known_packs", r.rest()); break; // we "know" exactly the packs the server offers
      case "finish_configuration": this.send("finish_configuration"); this.state = "play"; break;
      case "disconnect": this.close(`config disconnect: ${printable(r.rest())}`); break;
    }
  }

  private handlePlay(name: string, r: Reader) {
    switch (name) {
      case "login":
        if (!this.has("configuration", "toServer", "settings")) this.clientInfo("play");
        break;
      case "keep_alive": this.send("keep_alive", new Writer().i64(r.i64())); this.stats.keepalives++; break;
      case "ping": this.send("pong", new Writer().i32(r.i32())); break;
      case "position": {
        const x = r.f64(), y = r.f64(), z = r.f64(), yaw = r.f32(), pitch = r.f32(), flags = r.i8(), tp = r.varInt();
        this.x = flags & 1 ? this.x + x : x;
        this.y = flags & 2 ? this.y + y : y;
        this.z = flags & 4 ? this.z + z : z;
        this.yaw = flags & 8 ? this.yaw + yaw : yaw;
        this.pitch = flags & 16 ? this.pitch + pitch : pitch;
        this.send("teleport_confirm", new Writer().varInt(tp));
        this.send("position_look", new Writer().f64(this.x).f64(this.y).f64(this.z).f32(this.yaw).f32(this.pitch).bool(false));
        this.stats.teleports++;
        this.markView(performance.now());
        if (!this.spawned) { this.spawned = true; this.onSpawn?.(); }
        this.onPosition?.();
        break;
      }
      case "map_chunk": {
        const cx = r.i32(), cz = r.i32();
        const k = key(cx, cz);
        const now = performance.now();
        this.stats.chunks++;
        const since = this.inRangeSince.get(k);
        if (since !== undefined && !this.have.has(k) && this.spawned) this.stats.chunkLatMs.push(now - since);
        this.have.add(k);
        break;
      }
      case "unload_chunk": {
        // up to 1.20.1 (protocol 763): int x, int z. 1.20.2+ (764): ChunkPos.toLong = x low 32 bits, z high, big-endian,
        // so z comes first on the wire
        const b = r.rest();
        if (b.length >= 8) {
          const first = b.readInt32BE(0), second = b.readInt32BE(4);
          const k = this.table.protocol >= 764 ? key(second, first) : key(first, second);
          this.have.delete(k);
          this.inRangeSince.delete(k); // a later re-send starts a fresh clock when the chunk is next in view
        }
        break;
      }
      case "chunk_batch_finished": this.send("chunk_batch_received", new Writer().f32(this.o.chunksPerTick)); break;
      case "tab_complete": {
        const tx = this.table.protocol < 393 ? this.rttPending.keys().next().value ?? -1 : r.varInt(); // pre-1.13: no id, answers in order
        const t0 = this.rttPending.get(tx);
        if (t0 !== undefined) { this.stats.rttMs.push(performance.now() - t0); this.rttPending.delete(tx); }
        break;
      }
      case "update_health": {
        const hp = r.f32();
        if (hp <= 0) { this.stats.deaths++; this.send("client_command", new Writer().varInt(0)); }
        break;
      }
      case "kick_disconnect": this.close(`kicked: ${printable(r.rest())}`); break;
      case "start_configuration": this.send("configuration_acknowledged"); this.state = "configuration"; break;
    }
  }

  /** Records when chunks first come within view range of the position we just told the server. Servers send a roughly
   * circular area (1.20.1 `ChunkMap.isChunkInRange`, 1.20.2+ `ChunkTrackingView`), so only chunks inside radius v-1,
   * which every version sends, start a clock; square corners would arrive only after the bot moves and read as minutes.
   * A clock stops when its chunk leaves the circle (or is unloaded), so a chunk that comes back is timed from its
   * return, not from its first entry a lap earlier. */
  private markView(now: number) {
    const cx = Math.floor(this.x) >> 4, cz = Math.floor(this.z) >> 4;
    if (cx === this.lastCx && cz === this.lastCz) return;
    this.lastCx = cx; this.lastCz = cz;
    const v = this.o.viewDistance, r2 = (v - 1) * (v - 1);
    for (const [k] of this.inRangeSince) {
      const dx = (k >>> 16) - 32768 - cx, dz = (k & 0xffff) - 32768 - cz;
      if (dx * dx + dz * dz > r2) this.inRangeSince.delete(k);
    }
    for (let dx = -v; dx <= v; dx++)
      for (let dz = -v; dz <= v; dz++) {
        if (dx * dx + dz * dz > r2) continue;
        const k = key(cx + dx, cz + dz);
        if (!this.inRangeSince.has(k)) this.inRangeSince.set(k, now);
      }
    // the client keeps chunks the server never unloaded explicitly; forget those far outside any view
    for (const k of this.have) {
      const dx = (k >>> 16) - 32768 - cx, dz = (k & 0xffff) - 32768 - cz;
      if (Math.abs(dx) > v + 3 || Math.abs(dz) > v + 3) this.have.delete(k);
    }
  }

  moveTo(x: number, y: number, z: number, yaw: number) {
    if (!this.spawned || this.closed) return;
    this.x = x; this.y = y; this.z = z; this.yaw = yaw;
    this.send("position_look", new Writer().f64(x).f64(y).f64(z).f32(yaw).f32(0).bool(false));
    this.markView(performance.now());
  }

  /** Main-thread round trip: a command-suggestion request is answered from the server tick, in every version. */
  ping() {
    if (!this.spawned || this.closed) return;
    const tx = this.rttSeq++;
    this.rttPending.set(tx, performance.now());
    if (this.rttPending.size > 50) this.rttPending.delete(this.rttPending.keys().next().value!);
    if (this.table.protocol < 393) this.send("tab_complete", new Writer().str("/he").bool(false).bool(false)); // text, assumeCommand, hasPosition
    else this.send("tab_complete", new Writer().varInt(tx).str("/he"));
  }

  snapshot(): BotStats {
    this.stats.bytesIn = this.framer.bytesIn;
    const s = this.stats;
    this.stats = { ...s, chunkLatMs: [], rttMs: [] };
    return s;
  }
}

function key(cx: number, cz: number) { return ((cx + 32768) << 16) | ((cz + 32768) & 0xffff); }
