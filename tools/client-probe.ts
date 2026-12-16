#!/usr/bin/env bun
// Headless protocol-767 wire probe: verify a live server over real TCP in
// status mode (handshake -> status -> ping/pong) or play mode (login ->
// compression -> configuration -> strict desktop join burst -> chat
// command round-trip), optionally with modded channel negotiation (--loader)
// and concurrent multi-client sessions.
//   bun tools/client-probe.ts --host 127.0.0.1 --port <p> [--mode status|play] [--loader vanilla|neoforge|fabric] [--timeout-ms 5000] [--clients <n>] [--expect-registries <n>] [--expect-chunks <n>] [--cmd <command>] [--test-move] [--test-chest] [--help]
// Exits 0 on success, 1 on wire/connection failure, 2 on invalid flags.
import { connect, type Socket } from "node:net";
import { deflateSync, inflateSync } from "node:zlib";

export const PROTOCOL = 767;
const MAX_FRAME = 2_097_152;

export class ArgError extends Error {}
export class ProbeError extends Error {}

export function encodeVarInt(value: number): Buffer {
  const out: number[] = [];
  let v = value >>> 0;
  do {
    let b = v & 0x7f;
    v >>>= 7;
    if (v !== 0) b |= 0x80;
    out.push(b);
  } while (v !== 0);
  return Buffer.from(out);
}

export function decodeVarInt(buf: Buffer | Uint8Array, offset = 0): { value: number; next: number } {
  let result = 0;
  for (let i = 0; i < 5; i++) {
    if (offset + i >= buf.length) throw new ProbeError("truncated varint");
    const b = buf[offset + i];
    result |= (b & 0x7f) << (7 * i);
    if ((b & 0x80) === 0) return { value: result | 0, next: offset + i + 1 };
  }
  throw new ProbeError("varint too long");
}

export function encodeString(s: string): Buffer {
  const data = Buffer.from(s, "utf8");
  return Buffer.concat([encodeVarInt(data.length), data]);
}

export function readString(buf: Buffer, offset: number): { value: string; next: number } {
  const len = decodeVarInt(buf, offset);
  if (len.value < 0 || len.next + len.value > buf.length) throw new ProbeError("truncated string");
  return { value: buf.toString("utf8", len.next, len.next + len.value), next: len.next + len.value };
}

export type Packet = { id: number; payload: Buffer };

/** Length-prefixed framing with optional threshold compression. */
export class FrameCodec {
  threshold: number | null = null;
  private buf: Buffer = Buffer.alloc(0);

  encodePacket(id: number, payload: Buffer = Buffer.alloc(0)): Buffer {
    const body = Buffer.concat([encodeVarInt(id), payload]);
    if (this.threshold === null) return Buffer.concat([encodeVarInt(body.length), body]);
    if (body.length < this.threshold) {
      const inner = Buffer.concat([encodeVarInt(0), body]);
      return Buffer.concat([encodeVarInt(inner.length), inner]);
    }
    const inner = Buffer.concat([encodeVarInt(body.length), deflateSync(body)]);
    return Buffer.concat([encodeVarInt(inner.length), inner]);
  }

  /** Parse exactly one frame from `buf` under the current threshold; null if incomplete. */
  decodeOne(buf: Buffer): { packet: Packet; rest: Buffer } | null {
    let lenInfo: { value: number; next: number };
    try {
      lenInfo = decodeVarInt(buf, 0);
    } catch (e) {
      if (e instanceof ProbeError && e.message === "truncated varint") return null;
      throw e;
    }
    if (lenInfo.value < 0 || lenInfo.value > MAX_FRAME) throw new ProbeError(`bad frame length ${lenInfo.value}`);
    if (buf.length < lenInfo.next + lenInfo.value) return null;
    const frame = buf.subarray(lenInfo.next, lenInfo.next + lenInfo.value);
    const rest = buf.subarray(lenInfo.next + lenInfo.value);
    let body: Buffer = frame;
    if (this.threshold !== null) {
      const dataLen = decodeVarInt(frame, 0);
      if (dataLen.value < 0) throw new ProbeError("bad data length");
      if (dataLen.value === 0) body = frame.subarray(dataLen.next);
      else {
        try {
          body = inflateSync(frame.subarray(dataLen.next));
        } catch {
          throw new ProbeError("inflate failed");
        }
        if (body.length !== dataLen.value) throw new ProbeError("decompressed length mismatch");
      }
    }
    if (body.length === 0) throw new ProbeError("empty frame");
    const id = decodeVarInt(body, 0);
    return { packet: { id: id.value, payload: Buffer.from(body.subarray(id.next)) }, rest };
  }

  feed(chunk: Buffer): Packet[] {
    this.buf = this.buf.length ? Buffer.concat([this.buf, chunk]) : chunk;
    const packets: Packet[] = [];
    for (;;) {
      const decoded = this.decodeOne(this.buf);
      if (!decoded) return packets;
      this.buf = decoded.rest;
      packets.push(decoded.packet);
    }
  }
}

export function extractSystemChatText(payload: Buffer): string {
  // JSON-string form starts with a length varint whose bytes are text;
  // the network-NBT form starts with a 0x0A compound tag, scanned below.
  if (payload[0] !== 0x0a) {
    try {
      const s = readString(payload, 0);
      if (s.value) return s.value;
    } catch { /* fall through to scan */ }
  }
  const text = payload.toString("utf8");
  const runs = text.match(/[\x20-\x7e]{4,}/g) ?? [];
  runs.sort((a, b) => b.length - a.length);
  return runs[0] ?? "";
}

export type ProbeLoader = "vanilla" | "neoforge" | "fabric";

export const LOADER_REGISTER_CHANNELS: Record<Exclude<ProbeLoader, "vanilla">, readonly string[]> = {
  neoforge: ["neoforge:register", "neoforge:frozen_registry_sync"],
  fabric: ["fabric:registry/sync", "fabric:registry/sync/direct"],
};

export type ProbeOpts = {
  host: string;
  port: number;
  mode: "status" | "play";
  loader?: ProbeLoader;
  timeoutMs: number;
  clients?: number;
  expectRegistries?: number;
  expectChunks?: number;
  cmd?: string;
  cmds?: string[];
  testMove?: boolean;
  testChest?: boolean;
};
export type ProbeResult = {
  status: "OK";
  protocol: number;
  mode?: "status" | "play";
  loader?: ProbeLoader;
  clients?: number;
  motd: string;
  max: number;
  registries: number;
  chunks: number;
  customPayloads?: number;
  channelsAcked?: number;
  recipesPackets?: number;
  screenPackets?: number;
  slotPackets?: number;
  elapsedMs: number;
  chat?: string;
  terrainReady?: boolean;
  keepaliveAcked?: boolean;
  cmdReply?: string;
  moveOk?: boolean;
  chestOk?: boolean;
};

function normalizeCmd(raw: string): string {
  const cmd = raw.startsWith("/") ? raw.slice(1) : raw;
  if (!cmd.trim()) throw new ArgError("--cmd must be a non-empty command");
  return cmd;
}

function resolveCmds(opts: ProbeOpts): string[] {
  if (opts.cmds && opts.cmds.length) return opts.cmds.map(normalizeCmd);
  if (opts.cmd !== undefined) return [normalizeCmd(opts.cmd)];
  return ["tps"];
}

function validateOpts(opts: ProbeOpts): { clients: number; cmds: string[]; loader: ProbeLoader } {
  const clients = opts.clients ?? 1;
  if (!Number.isSafeInteger(clients) || clients < 1) throw new ArgError("--clients must be a positive integer");
  const loader: ProbeLoader = opts.loader ?? "vanilla";
  if (loader !== "vanilla" && loader !== "neoforge" && loader !== "fabric") {
    throw new ArgError("--loader must be vanilla|neoforge|fabric");
  }
  for (const [flag, v] of [["--expect-registries", opts.expectRegistries], ["--expect-chunks", opts.expectChunks]] as const) {
    if (v !== undefined && (!Number.isSafeInteger(v) || v < 0)) throw new ArgError(`${flag} must be a non-negative integer`);
  }
  return { clients, cmds: resolveCmds(opts), loader };
}

export function parseArgs(argv: string[]): ProbeOpts & { help: boolean; clients: number; loader: ProbeLoader; testMove: boolean; testChest: boolean } {
  const cmdInput: string[] = [];
  const opts: ProbeOpts & { help: boolean; clients: number; loader: ProbeLoader; testMove: boolean; testChest: boolean } = {
    host: "127.0.0.1", port: 0, mode: "status", loader: "vanilla", timeoutMs: 5000, clients: 1, help: false, testMove: false, testChest: false,
  };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    const need = (flag: string): string => {
      const v = argv[++i];
      if (v === undefined) throw new ArgError(`${flag} requires a value`);
      return v;
    };
    if (a === "--help" || a === "-h") opts.help = true;
    else if (a === "--host") opts.host = need(a);
    else if (a === "--port") {
      opts.port = Number(need(a));
      if (!Number.isInteger(opts.port) || opts.port < 1 || opts.port > 65535) throw new ArgError("--port must be 1..65535");
    } else if (a === "--mode") {
      const v = need(a);
      if (v !== "status" && v !== "play") throw new ArgError("--mode must be status|play");
      opts.mode = v;
    } else if (a === "--loader") {
      const v = need(a);
      if (v !== "vanilla" && v !== "neoforge" && v !== "fabric") throw new ArgError("--loader must be vanilla|neoforge|fabric");
      opts.loader = v;
    } else if (a === "--timeout-ms") {
      opts.timeoutMs = Number(need(a));
      if (!Number.isInteger(opts.timeoutMs) || opts.timeoutMs < 1) throw new ArgError("--timeout-ms must be a positive integer");
    } else if (a === "--clients") {
      const raw = need(a);
      opts.clients = Number(raw);
      if (!/^\d+$/.test(raw) || !Number.isSafeInteger(opts.clients) || opts.clients < 1) throw new ArgError("--clients must be a positive integer");
    } else if (a === "--expect-registries") {
      const raw = need(a);
      opts.expectRegistries = Number(raw);
      if (!/^\d+$/.test(raw) || !Number.isSafeInteger(opts.expectRegistries) || opts.expectRegistries < 0) throw new ArgError("--expect-registries must be a non-negative integer");
    } else if (a === "--expect-chunks") {
      const raw = need(a);
      opts.expectChunks = Number(raw);
      if (!/^\d+$/.test(raw) || !Number.isSafeInteger(opts.expectChunks) || opts.expectChunks < 0) throw new ArgError("--expect-chunks must be a non-negative integer");
    } else if (a === "--cmd") {
      cmdInput.push(normalizeCmd(need(a)));
    } else if (a === "--test-move") {
      opts.testMove = true;
    } else if (a === "--test-chest") {
      opts.testChest = true;
    } else throw new ArgError(`unknown flag ${a}`);
  }
  if (cmdInput.length) {
    opts.cmds = cmdInput;
    opts.cmd = cmdInput[0];
  } else {
    opts.cmds = ["tps"];
    opts.cmd = "tps";
  }
  if (!opts.help && opts.port === 0) throw new ArgError("--port is required");
  return opts;
}

const USAGE = "Usage: bun tools/client-probe.ts --host 127.0.0.1 --port <p> [--mode status|play] [--loader vanilla|neoforge|fabric] [--timeout-ms 5000] [--clients <n>] [--expect-registries <n>] [--expect-chunks <n>] [--cmd <command>] [--test-move] [--test-chest] [--help]";

class Conn {
  private codec = new FrameCodec();
  private buf: Buffer = Buffer.alloc(0);
  private wake: (() => void) | null = null;
  private dead: Error | null = null;
  constructor(private socket: Socket, private deadline: number) {
    socket.on("data", (chunk: Buffer) => {
      this.buf = this.buf.length ? Buffer.concat([this.buf, chunk]) : chunk;
      this.wake?.();
    });
    socket.on("error", (e) => this.fail(e));
    socket.on("close", () => this.fail(new ProbeError("connection closed")));
  }
  private fail(e: Error) {
    if (this.dead) return;
    this.dead = e;
    this.wake?.();
  }
  setThreshold(t: number) { this.codec.threshold = t; }
  sendRaw(data: Buffer) { this.socket.write(data); }
  send(id: number, payload: Buffer = Buffer.alloc(0)) { this.socket.write(this.codec.encodePacket(id, payload)); }
  async next(): Promise<Packet> {
    // Parse one frame per call so a SetCompression packet coalesced in the
    // same TCP chunk takes effect before the following frame is decoded.
    for (;;) {
      if (this.dead) throw this.dead;
      let decoded: { packet: Packet; rest: Buffer } | null;
      try {
        decoded = this.codec.decodeOne(this.buf);
      } catch (e) {
        this.fail(e instanceof Error ? e : new ProbeError(String(e)));
        throw this.dead;
      }
      if (decoded) {
        this.buf = decoded.rest;
        return decoded.packet;
      }
      const ms = this.deadline - Date.now();
      if (ms <= 0) throw new ProbeError("timeout");
      await new Promise<void>((resolve) => {
        const timer = setTimeout(() => { this.wake = null; resolve(); }, ms);
        this.wake = () => { clearTimeout(timer); this.wake = null; resolve(); };
      });
    }
  }
}

function connectTcp(host: string, port: number, timeoutMs: number): Promise<Socket> {
  return new Promise((resolve, reject) => {
    const socket = connect({ host, port });
    const timer = setTimeout(() => { socket.destroy(); reject(new ProbeError("connect timeout")); }, timeoutMs);
    socket.once("connect", () => { clearTimeout(timer); resolve(socket); });
    socket.once("error", (e) => { clearTimeout(timer); reject(e); });
  });
}

function flattenText(node: unknown): string {
  if (typeof node === "string") return node;
  if (Array.isArray(node)) return node.map(flattenText).join("");
  if (node && typeof node === "object") {
    const o = node as Record<string, unknown>;
    return flattenText(o.text ?? "") + flattenText(o.extra ?? []);
  }
  return "";
}

function i64(v: bigint): Buffer { const b = Buffer.alloc(8); b.writeBigInt64BE(v, 0); return b; }

async function runOneProbe(opts: ProbeOpts, clientIndex: number, clientsTotal: number, cmds: string[], loader: ProbeLoader): Promise<ProbeResult> {
  const started = Date.now();
  const deadline = started + opts.timeoutMs;
  const socket = await connectTcp(opts.host, opts.port, opts.timeoutMs);
  const conn = new Conn(socket, deadline);
  const base = { status: "OK" as const, protocol: PROTOCOL, mode: opts.mode, loader, clients: clientsTotal };
  try {
    // Handshake packet (id 0) + state-specific first packet, plain framing.
    const hsBody = Buffer.concat([encodeVarInt(PROTOCOL), encodeString(opts.host), (() => { const p = Buffer.alloc(2); p.writeUInt16BE(opts.port, 0); return p; })(), encodeVarInt(opts.mode === "status" ? 1 : 2)]);
    const hsPacket = Buffer.concat([encodeVarInt(0), hsBody]);
    if (opts.mode === "status") {
      conn.sendRaw(Buffer.concat([encodeVarInt(hsPacket.length), hsPacket]));
      conn.send(0);
      const resp = await conn.next();
      if (resp.id !== 0) throw new ProbeError(`expected status response 0x00, got 0x${resp.id.toString(16)}`);
      const jsonStr = readString(resp.payload, 0).value;
      let parsed: { description?: unknown; players?: { max?: number } };
      try { parsed = JSON.parse(jsonStr); } catch { throw new ProbeError("status JSON parse failed"); }
      const motd = flattenText(parsed.description ?? "").replace(/\s+/g, " ").trim().slice(0, 80);
      const max = typeof parsed.players?.max === "number" ? parsed.players.max : 0;
      const pingVal = 0x0102030405060708n;
      conn.send(1, i64(pingVal));
      const pong = await conn.next();
      if (pong.id !== 1 || pong.payload.length !== 8 || pong.payload.readBigInt64BE(0) !== pingVal) throw new ProbeError("ping/pong mismatch");
      return {
        ...base, motd, max, registries: 0, chunks: 0, customPayloads: 0, channelsAcked: 0,
        elapsedMs: Date.now() - started, terrainReady: false, keepaliveAcked: false, cmdReply: "SKIP",
        ...(opts.testMove ? { moveOk: false } : {}),
        ...(opts.testChest ? { chestOk: false } : {}),
      };
    }
    // Play mode.
    conn.sendRaw(Buffer.concat([encodeVarInt(hsPacket.length), hsPacket]));
    const name = clientIndex === 0 ? "ProbeBot" : `ProbeBot${clientIndex + 1}`;
    const uuid = Buffer.alloc(16, 0);
    uuid[6] = 0x40; uuid[8] = 0x80; uuid[15] = clientIndex;
    conn.send(0, Buffer.concat([encodeString(name), uuid]));
    let loginDone = false;
    while (!loginDone) {
      const p = await conn.next();
      if (p.id === 3) conn.setThreshold(decodeVarInt(p.payload, 0).value);
      else if (p.id === 2) loginDone = true;
      else if (p.id === 0) throw new ProbeError(`login disconnect: ${extractSystemChatText(p.payload)}`);
      else throw new ProbeError(`unexpected login packet 0x${p.id.toString(16)}`);
    }
    conn.send(3);
    let registries = 0;
    let chunks = 0;
    let customPayloads = 0;
    let channelsAcked = 0;
    let finishConfigSeen = false;
    let recipesPackets = 0;
    let screenPackets = 0;
    let slotPackets = 0;
    let playLogin = false;
    let teleportId: number | null = null;
    let teleportConfirmed = false;
    let terrainReady = false;
    let chunkBatchFinished = false;
    let keepaliveAcked = false;
    let sentPlay = false;
    let chat = "";
    const cmdReplies: string[] = [];
    let awaitingCmd = false;
    let spawnX = 0;
    let spawnY = 64;
    let spawnZ = 0;
    let spawnYaw = 0;
    let spawnPitch = 0;
    let moveSent = !opts.testMove;
    let moveOk = !opts.testMove;
    let chestSent = !opts.testChest;
    let chestWindowId: number | null = null;
    let chestOk = !opts.testChest;
    const sendMoveAndSwing = () => {
      const posRot = Buffer.alloc(33);
      const view = new DataView(posRot.buffer, posRot.byteOffset, 33);
      view.setFloat64(0, spawnX + 1.0, false);
      view.setFloat64(8, spawnY, false);
      view.setFloat64(16, spawnZ, false);
      view.setFloat32(24, spawnYaw + 15.0, false);
      view.setFloat32(28, spawnPitch, false);
      posRot[32] = 1;
      conn.send(0x1b, posRot);
      conn.send(0x36, encodeVarInt(0));
      moveSent = true;
      moveOk = true;
    };
    const advancePlay = () => {
      const joinReady = playLogin && terrainReady && chunkBatchFinished && keepaliveAcked && teleportConfirmed;
      if (opts.testMove && !moveSent) {
        if (!joinReady) return;
        sendMoveAndSwing();
      }
      if (opts.testChest && !chestSent) {
        if (!joinReady || !moveSent) return;
        conn.send(0x04, encodeString("chest"));
        chestSent = true;
      }
      if (teleportConfirmed && moveSent && chestOk && !awaitingCmd && cmdReplies.length < cmds.length) {
        conn.send(0x04, encodeString(cmds[cmdReplies.length]));
        awaitingCmd = true;
      }
    };
    const maybeFinishConfig = () => {
      if (!finishConfigSeen) return;
      if (loader !== "vanilla" && channelsAcked < 1) return;
      conn.send(3);
      sentPlay = true;
    };
    const checkExpectations = () => {
      if (opts.expectRegistries !== undefined && registries < opts.expectRegistries) throw new ProbeError(`registries ${registries} < expected ${opts.expectRegistries}`);
      if (opts.expectChunks !== undefined && chunks < opts.expectChunks) throw new ProbeError(`chunks ${chunks} < expected ${opts.expectChunks}`);
      if (loader !== "vanilla" && channelsAcked < 1) throw new ProbeError(`channelsAcked ${channelsAcked} < expected 1`);
    };
    for (;;) {
      const p = await conn.next();
      if (!sentPlay) {
        if (p.id === 0x0e) {
          conn.send(0x07, encodeVarInt(0)); // SelectKnownPacksC2S
          if (loader !== "vanilla") {
            const channels = LOADER_REGISTER_CHANNELS[loader].join("\0");
            conn.send(0x02, Buffer.concat([encodeString("minecraft:register"), Buffer.from(channels, "utf8")]));
          }
          continue;
        }
        if (p.id === 0x01) {
          const ch = readString(p.payload, 0);
          if (!ch.value) throw new ProbeError("empty custom payload channel");
          const body = p.payload.subarray(ch.next);
          customPayloads++;
          if (ch.value === "minecraft:register" || ch.value === "neoforge:register" || ch.value === "REGISTER") {
            const raw = body.toString("utf8").replace(/\0$/, "");
            const list = raw ? raw.split("\0").filter((s) => s.length > 0) : [];
            channelsAcked += Math.max(1, list.length);
          } else {
            channelsAcked += 1;
          }
          maybeFinishConfig();
          continue;
        }
        if (p.id === 0x07) { registries++; continue; }
        if (p.id === 0x0d) continue;
        if (p.id === 0x04) { conn.send(0x04, p.payload.subarray(0, 8)); continue; }
        if (p.id === 0x05) { conn.send(0x05, p.payload.subarray(0, 8)); continue; }
        if (p.id !== 0x03) throw new ProbeError(`unexpected configuration packet 0x${p.id.toString(16)}`);
        finishConfigSeen = true;
        maybeFinishConfig();
        continue;
      }
      // Play phase: strict 1.21.1 desktop join sequence.
      if (p.id === 0x2b) playLogin = true;
      else if (p.id === 0x22) {
        if (p.payload.length < 1) throw new ProbeError("truncated game event packet");
        if (p.payload[0] === 13) {
          if (p.payload.length < 5) throw new ProbeError("truncated game event packet");
          terrainReady = true;
        }
      } else if (p.id === 0x0d) {
        // ChunkBatchStartS2C: batch delimiters only; reply on Finished.
      } else if (p.id === 0x0c) {
        const batchSize = decodeVarInt(p.payload, 0).value;
        if (batchSize < 0) throw new ProbeError(`bad chunk batch size ${batchSize}`);
        chunkBatchFinished = true;
        const perTick = Buffer.alloc(4);
        perTick.writeFloatBE(20.0, 0);
        conn.send(0x08, perTick);
      } else if (p.id === 0x27) chunks++;
      else if (p.id === 0x77) recipesPackets++;
      else if (p.id === 0x33) {
        screenPackets++;
        if (chestSent && !chestOk && chestWindowId === null) {
          const wid = decodeVarInt(p.payload, 0);
          const wtype = decodeVarInt(p.payload, wid.next);
          if (wid.value < 0 || wtype.value < 0) throw new ProbeError("invalid open screen packet");
          chestWindowId = wid.value;
        }
      } else if (p.id === 0x15) {
        slotPackets++;
        if (chestSent && !chestOk && chestWindowId !== null) {
          if (p.payload.length < 1) throw new ProbeError("truncated container set slot packet");
          if (p.payload.readInt8(0) === chestWindowId) {
            conn.send(0x0f, Buffer.from([chestWindowId & 0xff]));
            chestOk = true;
          }
        }
      } else if (p.id === 0x26) {
        if (p.payload.length < 8) throw new ProbeError("truncated play keep-alive packet");
        conn.send(0x18, p.payload.subarray(0, 8));
        keepaliveAcked = true;
      } else if (p.id === 0x40) {
        if (p.payload.length < 33) throw new ProbeError("truncated player position packet");
        const view = new DataView(p.payload.buffer, p.payload.byteOffset, 33);
        spawnX = view.getFloat64(0, false);
        spawnY = view.getFloat64(8, false);
        spawnZ = view.getFloat64(16, false);
        spawnYaw = view.getFloat32(24, false);
        spawnPitch = view.getFloat32(28, false);
        teleportId = decodeVarInt(p.payload, 33).value;
        conn.send(0x00, encodeVarInt(teleportId));
        teleportConfirmed = true;
      } else if (p.id === 0x6c) {
        if (awaitingCmd) {
          const text = extractSystemChatText(p.payload);
          if (!text.trim()) throw new ProbeError(`empty system chat reply for command ${cmds[cmdReplies.length]}`);
          chat = text;
          cmdReplies.push(text);
          awaitingCmd = false;
        }
        // Unsolicited system chat is not a command reply; ignore it.
      } else if (p.id === 0x1d) {
        throw new ProbeError(`play disconnect: ${extractSystemChatText(p.payload)}`);
      }
      advancePlay();
      // Ignore other play packets (spawn position, held item, center chunk, ...).
      if (playLogin && terrainReady && chunkBatchFinished && keepaliveAcked && teleportConfirmed && moveOk && chestOk && cmdReplies.length >= cmds.length) {
        checkExpectations();
        return {
          ...base, motd: "", max: 0, registries, chunks, customPayloads, channelsAcked,
          recipesPackets, screenPackets, slotPackets, elapsedMs: Date.now() - started,
          chat, terrainReady, keepaliveAcked, cmdReply: "OK",
          ...(opts.testMove ? { moveOk } : {}),
          ...(opts.testChest ? { chestOk } : {}),
        };
      }
    }
  } finally {
    socket.destroy();
  }
}

export async function runProbe(opts: ProbeOpts): Promise<ProbeResult> {
  const { clients, cmds, loader } = validateOpts(opts);
  const started = Date.now();
  // Concurrent clients: settle every socket before failing so cleanup is
  // deterministic, then fail if ANY client failed.
  const settled = await Promise.allSettled(Array.from({ length: clients }, (_, i) => runOneProbe(opts, i, clients, cmds, loader)));
  const results: ProbeResult[] = [];
  for (const s of settled) {
    if (s.status === "rejected") throw s.reason instanceof Error ? s.reason : new ProbeError(String(s.reason));
    results.push(s.value);
  }
  const elapsedMs = Date.now() - started;
  return {
    status: "OK",
    protocol: PROTOCOL,
    mode: opts.mode,
    loader,
    clients,
    motd: results[0].motd,
    max: results[0].max,
    // Worst-client minima: every concurrent client must meet the bar.
    registries: Math.min(...results.map((r) => r.registries)),
    chunks: Math.min(...results.map((r) => r.chunks)),
    customPayloads: Math.min(...results.map((r) => r.customPayloads ?? 0)),
    channelsAcked: Math.min(...results.map((r) => r.channelsAcked ?? 0)),
    recipesPackets: Math.min(...results.map((r) => r.recipesPackets ?? 0)),
    screenPackets: Math.min(...results.map((r) => r.screenPackets ?? 0)),
    slotPackets: Math.min(...results.map((r) => r.slotPackets ?? 0)),
    elapsedMs,
    chat: results[0].chat,
    terrainReady: results.every((r) => r.terrainReady),
    keepaliveAcked: results.every((r) => r.keepaliveAcked),
    cmdReply: opts.mode === "play" ? "OK" : "SKIP",
    ...(opts.testMove ? { moveOk: results.every((r) => r.moveOk === true) } : {}),
    ...(opts.testChest ? { chestOk: results.every((r) => r.chestOk === true) } : {}),
  };
}

export function formatVerdict(r: ProbeResult): string {
  const loader = r.loader ?? "vanilla";
  const customPayloads = r.customPayloads ?? 0;
  if (r.mode === "status") {
    return `client-probe: status=${r.status} clients=${r.clients ?? 1} protocol=${r.protocol} loader=${loader} custom_payloads=${customPayloads} motd=${JSON.stringify(r.motd)} max=${r.max} registries=${r.registries} chunks=${r.chunks} elapsed_ms=${r.elapsedMs}`;
  }
  const extras = [
    r.moveOk !== undefined ? `move_ok=${r.moveOk}` : "",
    r.chestOk !== undefined ? `chest_ok=${r.chestOk}` : "",
  ].filter(Boolean).join(" ");
  const extraPart = extras ? ` ${extras}` : "";
  return `client-probe: status=${r.status} clients=${r.clients ?? 1} protocol=${r.protocol} loader=${loader} custom_payloads=${customPayloads} registries=${r.registries} chunks=${r.chunks} terrain_ready=${r.terrainReady ?? false} keepalive_acked=${r.keepaliveAcked ?? false} cmd_reply=${r.cmdReply ?? (r.chat ? "OK" : "SKIP")}${extraPart} elapsed_ms=${r.elapsedMs}`;
}

if (import.meta.main) {
  let opts: ProbeOpts & { help: boolean };
  try {
    opts = parseArgs(process.argv.slice(2));
  } catch (e) {
    console.error(e instanceof ArgError ? e.message : String(e));
    console.error(USAGE);
    process.exit(2);
  }
  if (opts.help) {
    console.log(USAGE);
    process.exit(0);
  }
  try {
    const r = await runProbe(opts);
    console.log(formatVerdict(r));
    process.exit(0);
  } catch (e) {
    if (e instanceof ArgError) {
      console.error(e.message);
      console.error(USAGE);
      process.exit(2);
    }
    console.error(`client-probe: FAIL ${e instanceof Error ? e.message : String(e)}`);
    process.exit(1);
  }
}
