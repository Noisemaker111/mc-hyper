// One headless offline-mode protocol bot: login, configuration (1.20.2+), FML3 login handshake (Forge), keepalive,
// teleport confirm, chunk batch acks, flying movement that pulls chunks, and per-bot latency/bytes counters.
import { connect, type Socket } from "node:net";
import { Framer, Reader, Writer, offlineUuid, printable } from "./proto.ts";
import { FmlHandshake } from "./fml.ts";
import {
  BUILTIN_CHANNELS, PROTO_CONFIGURATION, PROTO_PLAY, FLOW_SERVERBOUND,
  cloneNfChannels, decodeDinnerbone, discoverNeoForgeChannels, discoverOptionalChannels, encodeCommonRegister, encodeCommonVersion,
  encodeDinnerbone, encodeKnownDataMapsReply, encodeModdedQuery, neoforgeInternalChannels,
  parseCommonRegister, parseCommonVersion, parseKnownDataMaps, parseNetworkSetup, parseSetupFailed,
  type NfChannels, type NfFailure, type NfProbeResult,
} from "./neoforge.ts";
import packetTable from "./packets.json";

type Dir = "toClient" | "toServer";
type State = "handshaking" | "login" | "configuration" | "play";

export interface BotOptions {
  host: string;
  port: number;
  name: string;
  version: string; // key in packets.json, e.g. "1.21.1"
  forge?: boolean; // send the FML3 marker and answer the Forge login handshake
  neoforge?: NfChannels | boolean; // answer NeoForge's configuration-phase negotiation with these declared channels (true: NeoForge's own)
  adhocChannels?: string[]; // extra ids registered ad-hoc (minecraft:register) after negotiation, so the server may send us on them
  viewDistance: number;
  declineKnownPacks?: boolean;
  onPlay?: (name: string, payload: Buffer) => void;
  afterConfigurationPayloads?: (send:()=>void)=>void;
  configurationHandler?: (channel:string, body:Buffer, send:(id:string, data:Buffer)=>void)=>void;
  onConfiguration?: (name: string, payload: Buffer) => void;
  chunksPerTick: number; // what this client reports in chunk_batch_received (1.20.2+)
  log?: (msg: string) => void;
  connect?: () => Socket; // a stand-in for the TCP socket (the drop-in's recorded session steps the wire itself)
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
  private nf?: NfChannels;
  private splitParts: Buffer[] = [];
  private seenConfigChannels = new Set<string>();
  onNeoforgeFailed?: (failures: NfFailure[]) => void;
  onNegotiatedSetup?: (setup: Map<number, string[]>) => void;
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
    if (o.neoforge) this.nf = o.neoforge === true ? neoforgeInternalChannels() : cloneNfChannels(o.neoforge);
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
      this.sock = this.o.connect?.() ?? connect({ host: this.o.host, port: this.o.port, noDelay: true });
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
    // NeoForge's GenericPacketSplitter wraps oversized packets in neoforge:split fragments (slices of the
    // encoded packet, first byte = state 1 first / 0 middle / 2 last); reassemble before dispatch.
    if (this.nf && name === "custom_payload" && (this.state === "configuration" || this.state === "play")) {
      const save = r.off;
      try {
        if (r.str() === "neoforge:split") {
          const len = r.varInt(), frag = r.bytes(len);
          if (!frag.length) return;
          if (frag[0] === 1) this.splitParts = [];
          this.splitParts.push(Buffer.from(frag.subarray(1)));
          if (frag[0] === 2) {
            const full = Buffer.concat(this.splitParts);
            this.splitParts = [];
            const rr = new Reader(full);
            this.handle(rr.varInt(), rr);
          }
          return;
        }
      } catch {}
      r.off = save;
    }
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
    this.o.onConfiguration?.(name, Buffer.from(r.buf.subarray(r.off)));
    switch (name) {
      case "keep_alive": this.send("keep_alive", new Writer().i64(r.i64())); this.stats.keepalives++; break;
      case "ping": {
        const payload = new Writer().i32(r.i32());
        const pong = () => this.send("pong",payload);
        if (this.o.afterConfigurationPayloads) this.o.afterConfigurationPayloads(pong);
        else pong();
        break;
      }
      case "select_known_packs": this.send("select_known_packs", this.o.declineKnownPacks ? Buffer.of(0) : r.rest()); break;
      case "finish_configuration": this.send("finish_configuration"); this.state = "play"; break;
      case "disconnect": this.close(`config disconnect: ${printable(r.rest())}`); break;
      case "custom_payload":
        if (this.o.configurationHandler) {
          this.o.configurationHandler(r.str(), r.rest(), (id,data)=>this.sendPayload(id,data,"configuration"));
        } else if (this.nf) this.neoforgeConfig(r);
        break;
    }
  }

  private sendPayload(channel: string, body: Buffer, state: State) {
    this.send("custom_payload", new Writer().str(channel).push(body), state);
  }

  /** NeoForge configuration-phase payloads (neoforge.ts has the wire formats and sources). */
  private neoforgeConfig(r: Reader) {
    const channel = r.str();
    const body = new Reader(r.rest());
    switch (channel) {
      case "neoforge:register": // server's empty query trigger: answer with our whole registry
        this.sendPayload(channel, encodeModdedQuery(this.nf!), "configuration");
        break;
      case "neoforge:network": { // negotiated setup: register builtin + configuration channels, as a real client does
        const setup = parseNetworkSetup(body);
        this.o.log?.(`neoforge setup parsed: ${[...setup.entries()].map(([p, ids]) => `proto ${p}=${ids.length}`).join(", ")}`);
        this.onNegotiatedSetup?.(setup);
        const config = setup.get(PROTO_CONFIGURATION) ?? [...(this.nf!.get(PROTO_CONFIGURATION)?.keys() ?? [])];
        this.sendPayload("minecraft:register", encodeDinnerbone(new Set([...BUILTIN_CHANNELS, ...config, ...(this.o.adhocChannels ?? [])])), "configuration");
        break;
      }
      case "neoforge:modded_network_setup_failed": {
        const failures = parseSetupFailed(body);
        this.onNeoforgeFailed?.(failures);
        this.close(`neoforge negotiation failed: ${failures.map((f) => `${f.kind} ${f.id}`).join(", ")}`);
        break;
      }
      case "c:version": {
        const versions = parseCommonVersion(body);
        this.sendPayload(channel, encodeCommonVersion(versions.length ? versions : [1]), "configuration");
        break;
      }
      case "c:register": {
        const parsed = parseCommonRegister(body);
        // a real client replies with its optional CLIENTBOUND play channels for the play protocol
        const channels = [...new Set([...(this.nf!.get(PROTO_PLAY)?.values() ?? [])
          .filter((c) => c.optional && c.flow !== FLOW_SERVERBOUND).map((c) => c.id), ...(this.o.adhocChannels ?? [])])];
        this.sendPayload(channel, encodeCommonRegister(parsed.version, "play", channels), "configuration");
        break;
      }
      case "neoforge:frozen_registry_sync_completed": // registry sync task ends on this reply
        this.sendPayload(channel, Buffer.alloc(0), "configuration");
        break;
      case "neoforge:known_registry_data_maps":
        this.sendPayload("neoforge:known_registry_data_maps_reply", encodeKnownDataMapsReply(parseKnownDataMaps(body)), "configuration");
        break;
      case "neoforge:extensible_enum_data":
        this.sendPayload("neoforge:extensible_enum_ack", Buffer.alloc(0), "configuration");
        break;
      case "neoforge:feature_flags":
        this.sendPayload("neoforge:feature_flags_ack", Buffer.alloc(0), "configuration");
        break;
      case "unrestricted:server_settings": // Unrestricted AccountCheckTask waits for AccountReportPayload (5 bools); offline bot = no MSA account (AccountStatus.report)
        this.sendPayload("unrestricted:account_report", new Writer().bool(false).bool(false).bool(false).bool(true).bool(true).done(), "configuration");
        break;
      case "minecraft:register": // channels the server now listens on; recorded channels are for the server's sends, not ours
        this.o.log?.(`neoforge: server registers ${decodeDinnerbone(body.rest()).length} channels`);
        break;
      default: {
        if (!this.seenConfigChannels.has(channel)) { this.seenConfigChannels.add(channel); this.o.log?.(`neoforge: config payload ${channel} (first of its kind)`); }
        break; // frozen_registry(_sync_start), config_file, brand, mod channels: accepting them silently is enough here
      }
    }
  }

  private handlePlay(name: string, r: Reader) {
    this.o.onPlay?.(name, r.buf.subarray(r.off));
    switch (name) {
      case "login":
        if (!this.has("configuration", "toServer", "settings")) this.clientInfo("play");
        // re-affirm ad-hoc channels in the play phase (a real client re-registers its channels here too)
        if (this.nf && this.o.adhocChannels?.length) this.sendPayload("minecraft:register", encodeDinnerbone(this.o.adhocChannels), "play");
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
      case "custom_payload": break; // NeoForge play payloads (sync attachments, data maps, mod channels): the bot needs none of them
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

  /** Right-click a block face with the main hand (use_item_on / block_place, 1.19+ layout: hand, position, face,
   * cursor inside the block, inside flag, sequence). Face: 0 down, 1 up, 2 north, 3 south, 4 west, 5 east. */
  private useSeq = 1;
  useItemOn(x: number, y: number, z: number, face: number) {
    if (!this.spawned || this.closed) return false;
    const pos = (BigInt(x & 0x3ffffff) << 38n) | (BigInt(z & 0x3ffffff) << 12n) | BigInt(y & 0xfff);
    const c = [[0.5, 0, 0.5], [0.5, 1, 0.5], [0.5, 0.5, 0], [0.5, 0.5, 1], [0, 0.5, 0.5], [1, 0.5, 0.5]][face];
    this.send("block_place", new Writer().varInt(0).i64(BigInt.asIntN(64, pos)).varInt(face).f32(c[0]).f32(c[1]).f32(c[2]).bool(false).varInt(this.useSeq++));
    return true;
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

  /** Chunks in view that have not arrived. */
  get waiting() { let n = 0; for (const k of this.inRangeSince.keys()) if (!this.have.has(k)) n++; return n; }

  snapshot(): BotStats {
    this.stats.bytesIn = this.framer.bytesIn;
    const s = this.stats;
    this.stats = { ...s, chunkLatMs: [], rttMs: [] };
    return s;
  }
}

/** One throwaway connection that answers a single neoforge:register query with `declared` and reports
 * whether negotiation succeeded (neoforge:network received) or failed (the failure payload). */
export function probeNeoforge(host: string, port: number, version: string, declared: NfChannels, name: string, timeoutMs = 120_000): Promise<NfProbeResult> {
  return new Promise((resolve) => {
    const bot = new Bot({ host, port, name, version, viewDistance: 10, chunksPerTick: 25, neoforge: declared });
    let done = false;
    const finish = (r: NfProbeResult) => {
      if (done) return;
      done = true;
      clearTimeout(timer);
      bot.close("probe done");
      resolve(r);
    };
    const timer = setTimeout(() => finish({ ok: false, failures: [] }), timeoutMs);
    bot.onNeoforgeFailed = (failures) => finish({ ok: false, failures });
    bot.onNegotiatedSetup = (setup) => finish({ ok: true, setup });
    bot.onClose = (reason) => { if (reason !== "probe done") console.error(`[neoforge probe] ${name} closed: ${reason}`); finish({ ok: false, failures: [] }); };
    bot.start().catch((e) => finish({ ok: false, failures: [] }));
  });
}

/** Discovers a NeoForge server's mandatory channels (see discoverNeoForgeChannels in neoforge.ts),
 * then, when harvested candidates are given, its optional ones too. */
export async function discoverServerNeoforgeChannels(host: string, port: number, version: string, log?: (m: string) => void, candidates?: string[]): Promise<NfChannels> {
  let n = 0;
  const probe = (declared: NfChannels) => probeNeoforge(host, port, version, declared, `mhpr${n++}`);
  const mandatory = await discoverNeoForgeChannels(probe, log);
  if (!candidates?.length) return mandatory;
  log?.(`neoforge optional discovery: ${candidates.length} harvested candidates`);
  return discoverOptionalChannels(probe, mandatory, candidates, log);
}

function key(cx: number, cz: number) { return ((cx + 32768) << 16) | ((cz + 32768) & 0xffff); }
