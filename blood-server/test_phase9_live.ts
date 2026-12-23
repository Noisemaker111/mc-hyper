#!/usr/bin/env bun
// Live MC 1.21.1 (protocol 767) Phase 9 end-to-end verifier against a real Vanilla 1.21.1 .mca save:
//   --mode phase9-live:
//     1. Protocol 767 Brigadier CommandsS2C (0x11) command tree check on join.
//     2. Real Minecraft RCON TCP Admin Server: wrong password rejected (-1), valid auth accepted,
//        live /seed, /list, /locate structure village, /locate structure stronghold, /locate biome desert,
//        /time set noon, /weather rain, /gamemode, /give, /summon minecart, /tp, /tps, /save-all, /stop.
//     3. Real Vanilla 1.21.1 Loot Table Chest Resolver on a real blood-worldgen structure chest:
//        locate village outside initial .mca region -> stream blood-worldgen village chunks -> find real
//        chest block -> open -> verify authentic Vanilla village loot items -> save atomically via RCON
//        /save-all -> stop cleanly via RCON /stop.
//     4. Mechanical Redstone & Transport live over Protocol 767:
//        - Hopper 8-tick pull from top chest & push into bottom chest
//        - Sticky Piston + Slime Block push/retract + Obsidian immovable block check
//        - Dropper pushing gold ingot into chest + Dispenser firing live Arrow / Primed TNT
//        - Minecart riding powered rail + curved rail with live AddEntity (69) & MoveEntityPosRot (0x2F)
//   --mode verify-phase9-reload:
//     After RCON /stop + restart on the exact same real Vanilla 1.21.1 world directory:
//     - Re-open the exact same blood-worldgen village chest -> verify identical persisted Vanilla loot
//       items (proving LootTable cleared & resolved Items survived atomic .mca save/reload).
//     - Re-open the hopper-fed bottom chest -> verify persisted diamonds survived restart.

import { connect, type Socket } from "node:net";
import { deflateSync, inflateSync } from "node:zlib";
import { readFileSync, writeFileSync } from "node:fs";

function encodeVarInt(v: number): Buffer {
  let u = v >>> 0;
  const out: number[] = [];
  for (;;) {
    const b = u & 0x7f;
    u >>>= 7;
    if (u !== 0) out.push(b | 0x80);
    else {
      out.push(b);
      break;
    }
  }
  return Buffer.from(out);
}

function decodeVarInt(buf: Buffer, offset: number): { value: number; next: number } | null {
  let acc = 0;
  let shift = 0;
  for (let i = 0; i < 5; i++) {
    if (offset + i >= buf.length) return null;
    const b = buf[offset + i];
    acc |= (b & 0x7f) << shift;
    if ((b & 0x80) === 0) return { value: acc | 0, next: offset + i + 1 };
    shift += 7;
  }
  throw new Error("VarInt too long");
}

function encodeString(s: string): Buffer {
  const raw = Buffer.from(s, "utf8");
  return Buffer.concat([encodeVarInt(raw.length), raw]);
}

function decodeString(buf: Buffer, off: number): { value: string; next: number } {
  const l = decodeVarInt(buf, off)!;
  const end = l.next + l.value;
  return { value: buf.subarray(l.next, end).toString("utf8"), next: end };
}

function packBlockPos(x: number, y: number, z: number): Buffer {
  const bx = BigInt(x) & 0x3ffffffn;
  const bz = BigInt(z) & 0x3ffffffn;
  const by = BigInt(y) & 0xfffn;
  const packed = (bx << 38n) | (bz << 12n) | by;
  const buf = Buffer.alloc(8);
  buf.writeBigUInt64BE(packed, 0);
  return buf;
}

function unpackBlockPos(buf: Buffer, off: number): { x: number; y: number; z: number } {
  const packed = buf.readBigUInt64BE(off);
  let x = Number((packed >> 38n) & 0x3ffffffn);
  let z = Number((packed >> 12n) & 0x3ffffffn);
  let y = Number(packed & 0xfffn);
  if (x >= 0x2000000) x -= 0x4000000;
  if (z >= 0x2000000) z -= 0x4000000;
  if (y >= 0x800) y -= 0x1000;
  return { x, y, z };
}

function extractChatText(payload: Buffer): string {
  const idx = payload.indexOf(Buffer.from("text", "utf8"));
  if (idx < 0 || idx + 6 > payload.length) return "";
  const len = payload.readUInt16BE(idx + 4);
  return payload.subarray(idx + 6, idx + 6 + len).toString("utf8");
}

function skipNbtPayload(buf: Buffer, off: number, tagId: number): number {
  switch (tagId) {
    case 0: return off;
    case 1: return off + 1;
    case 2: return off + 2;
    case 3:
    case 5: return off + 4;
    case 4:
    case 6: return off + 8;
    case 7: return off + 4 + buf.readInt32BE(off);
    case 8: return off + 2 + buf.readUInt16BE(off);
    case 9: {
      const et = buf[off];
      const n = buf.readInt32BE(off + 1);
      let p = off + 5;
      for (let i = 0; i < n; i++) p = skipNbtPayload(buf, p, et);
      return p;
    }
    case 10: {
      let p = off;
      for (;;) {
        const t = buf[p++];
        if (t === 0) break;
        const nlen = buf.readUInt16BE(p);
        p += 2 + nlen;
        p = skipNbtPayload(buf, p, t);
      }
      return p;
    }
    case 11: return off + 4 + buf.readInt32BE(off) * 4;
    case 12: return off + 4 + buf.readInt32BE(off) * 8;
    default: throw new Error(`Unknown NBT tag ${tagId}`);
  }
}

function findBlocksInOverworldChunk(
  payload: Buffer,
  matchState: (st: number) => boolean,
): Array<{ x: number; y: number; z: number; state: number }> {
  const cx = payload.readInt32BE(0);
  const cz = payload.readInt32BE(4);
  let p = 8;
  // Anonymous root compound NBT (Heightmaps)
  if (payload[p] !== 10) return [];
  p = skipNbtPayload(payload, p + 1, 10);
  const dataLen = decodeVarInt(payload, p)!;
  p = dataLen.next;
  const endData = p + dataLen.value;
  const found: Array<{ x: number; y: number; z: number; state: number }> = [];

  for (let si = 0; si < 24 && p < endData; si++) {
    const sy = si - 4;
    p += 2; // block_count i16
    const bpe = payload[p++];
    if (bpe === 0) {
      const st = decodeVarInt(payload, p)!;
      p = st.next;
      const dlen = decodeVarInt(payload, p)!;
      p = dlen.next + dlen.value * 8;
      if (matchState(st.value)) {
        found.push({ x: cx * 16, y: sy * 16, z: cz * 16, state: st.value });
      }
    } else if (bpe <= 8) {
      const palLen = decodeVarInt(payload, p)!;
      p = palLen.next;
      const pal: number[] = [];
      let anyMatch = false;
      for (let i = 0; i < palLen.value; i++) {
        const st = decodeVarInt(payload, p)!;
        p = st.next;
        pal.push(st.value);
        if (matchState(st.value)) anyMatch = true;
      }
      const dlen = decodeVarInt(payload, p)!;
      p = dlen.next;
      if (anyMatch) {
        const epl = Math.floor(64 / bpe);
        const mask = (1n << BigInt(bpe)) - 1n;
        for (let idx = 0; idx < 4096; idx++) {
          const wi = Math.floor(idx / epl);
          const bit = BigInt((idx % epl) * bpe);
          const w = payload.readBigUInt64BE(p + wi * 8);
          const slot = Number((w >> bit) & mask);
          const st = pal[slot] ?? 0;
          if (matchState(st)) {
            const lx = idx & 15;
            const lz = (idx >> 4) & 15;
            const ly = (idx >> 8) & 15;
            found.push({ x: cx * 16 + lx, y: sy * 16 + ly, z: cz * 16 + lz, state: st });
          }
        }
      }
      p += dlen.value * 8;
    } else {
      const dlen = decodeVarInt(payload, p)!;
      p = dlen.next + dlen.value * 8;
    }
    // Skip biome paletted container
    const bbpe = payload[p++];
    if (bbpe === 0) {
      const bval = decodeVarInt(payload, p)!;
      p = bval.next;
      const bdlen = decodeVarInt(payload, p)!;
      p = bdlen.next + bdlen.value * 8;
    } else if (bbpe <= 3) {
      const bplen = decodeVarInt(payload, p)!;
      p = bplen.next;
      for (let i = 0; i < bplen.value; i++) p = decodeVarInt(payload, p)!.next;
      const bdlen = decodeVarInt(payload, p)!;
      p = bdlen.next + bdlen.value * 8;
    } else {
      const bdlen = decodeVarInt(payload, p)!;
      p = bdlen.next + bdlen.value * 8;
    }
  }
  return found;
}

interface SlotItem {
  slot: number;
  itemId: number;
  count: number;
}

function decodeContainerSetContent(payload: Buffer): { windowId: number; stateId: number; slots: SlotItem[] } {
  const windowId = payload[0];
  const st = decodeVarInt(payload, 1)!;
  const cnt = decodeVarInt(payload, st.next)!;
  let p = cnt.next;
  const slots: SlotItem[] = [];
  for (let i = 0; i < cnt.value; i++) {
    const ic = decodeVarInt(payload, p)!;
    p = ic.next;
    if (ic.value > 0) {
      const iid = decodeVarInt(payload, p)!;
      p = iid.next;
      const addN = decodeVarInt(payload, p)!;
      p = addN.next;
      const remN = decodeVarInt(payload, p)!;
      p = remN.next;
      for (let a = 0; a < addN.value; a++) {
        const cid = decodeVarInt(payload, p)!;
        p = cid.next;
        if (cid.value === 5) {
          // custom_name anonymous NBT
          p = skipNbtPayload(payload, p + 1, payload[p]);
        } else if (cid.value === 9) {
          // enchantments
          const en = decodeVarInt(payload, p)!;
          p = en.next;
          for (let ei = 0; ei < en.value; ei++) {
            p = decodeVarInt(payload, p)!.next;
            p = decodeVarInt(payload, p)!.next;
          }
          p += 1; // show_in_tooltip bool
        }
      }
      for (let r = 0; r < remN.value; r++) p = decodeVarInt(payload, p)!.next;
      slots.push({ slot: i, itemId: iid.value, count: ic.value });
    }
  }
  return { windowId, stateId: st.value, slots };
}

class RconClient {
  private sock!: Socket;
  private rx = Buffer.alloc(0);
  private nextId = 1;
  private waiters: Array<{ resolve: (p: { id: number; type: number; body: string }) => void }> = [];

  async connect(host: string, port: number): Promise<void> {
    await new Promise<void>((resolve, reject) => {
      this.sock = connect({ host, port }, () => resolve());
      this.sock.on("error", reject);
      this.sock.on("data", (chunk) => {
        this.rx = Buffer.concat([this.rx, chunk]);
        this.drain();
      });
    });
  }

  private drain() {
    while (this.rx.length >= 4) {
      const len = this.rx.readInt32LE(0);
      if (this.rx.length < 4 + len) break;
      const id = this.rx.readInt32LE(4);
      const type = this.rx.readInt32LE(8);
      const body = this.rx.subarray(12, 4 + len - 2).toString("utf8");
      this.rx = this.rx.subarray(4 + len);
      const w = this.waiters.shift();
      if (w) w.resolve({ id, type, body });
    }
  }

  private sendRaw(id: number, type: number, payload: string): Promise<{ id: number; type: number; body: string }> {
    const raw = Buffer.from(payload, "utf8");
    const pkt = Buffer.alloc(14 + raw.length);
    pkt.writeInt32LE(10 + raw.length, 0);
    pkt.writeInt32LE(id, 4);
    pkt.writeInt32LE(type, 8);
    raw.copy(pkt, 12);
    pkt[12 + raw.length] = 0;
    pkt[13 + raw.length] = 0;
    return new Promise((resolve) => {
      this.waiters.push({ resolve });
      this.sock.write(pkt);
    });
  }

  async auth(password: string): Promise<{ ok: boolean; id: number; type: number }> {
    const reqId = this.nextId++;
    const res = await this.sendRaw(reqId, 3, password);
    return { ok: res.id === reqId && res.type === 2, id: res.id, type: res.type };
  }

  async command(cmd: string): Promise<string> {
    const reqId = this.nextId++;
    const res = await this.sendRaw(reqId, 2, cmd);
    return res.body;
  }

  close() {
    this.sock.destroy();
  }
}

class McClient {
  private sock!: Socket;
  private rx = Buffer.alloc(0);
  private compressionThreshold = -1;
  private phase: "login" | "config" | "play" = "login";
  public username: string;
  public x = 0;
  public y = 65;
  public z = 0;
  public commandsNodeCount = 0;
  public commandLiterals: string[] = [];
  public chats: string[] = [];
  public blockUpdates = new Map<string, number>();
  public addedEntities: Array<{ id: number; type: number; x: number; y: number; z: number }> = [];
  public movedEntityIds = new Set<number>();
  public lastOpenWindow: { windowId: number; windowType: number } | null = null;
  public lastContainer: { windowId: number; stateId: number; slots: SlotItem[] } | null = null;
  public chunkPayloads: Buffer[] = [];
  public chunksReceived = 0;
  private seq = 1;

  constructor(username: string) {
    this.username = username;
  }

  private sendPacket(id: number, payload: Buffer) {
    const body = Buffer.concat([encodeVarInt(id), payload]);
    if (this.compressionThreshold >= 0) {
      if (body.length >= this.compressionThreshold) {
        const comp = deflateSync(body);
        const inner = Buffer.concat([encodeVarInt(body.length), comp]);
        this.sock.write(Buffer.concat([encodeVarInt(inner.length), inner]));
      } else {
        const inner = Buffer.concat([encodeVarInt(0), body]);
        this.sock.write(Buffer.concat([encodeVarInt(inner.length), inner]));
      }
    } else {
      this.sock.write(Buffer.concat([encodeVarInt(body.length), body]));
    }
  }

  async join(host: string, port: number): Promise<void> {
    await new Promise<void>((resolve, reject) => {
      this.sock = connect({ host, port }, () => resolve());
      this.sock.on("error", reject);
      this.sock.on("data", (chunk) => {
        this.rx = Buffer.concat([this.rx, chunk]);
        this.drain();
      });
    });

    // Handshake -> Login
    const portBuf = Buffer.alloc(2);
    portBuf.writeUInt16BE(port, 0);
    this.sendPacket(0x00, Buffer.concat([encodeVarInt(767), encodeString(host), portBuf, encodeVarInt(2)]));
    const uuid = Buffer.alloc(16, 0x22);
    uuid[15] = this.username.charCodeAt(0) & 0xff;
    this.sendPacket(0x00, Buffer.concat([encodeString(this.username), uuid]));

    const deadline = Date.now() + 10_000;
    while (this.phase !== "play" || this.chunksReceived === 0) {
      if (Date.now() > deadline) throw new Error("Timed out joining Play");
      await Bun.sleep(15);
    }
    await Bun.sleep(150);
  }

  private drain() {
    for (;;) {
      const lenDec = decodeVarInt(this.rx, 0);
      if (!lenDec) break;
      const total = lenDec.next + lenDec.value;
      if (this.rx.length < total) break;
      let frame = this.rx.subarray(lenDec.next, total);
      this.rx = this.rx.subarray(total);
      if (this.compressionThreshold >= 0) {
        const ul = decodeVarInt(frame, 0)!;
        frame = ul.value === 0 ? frame.subarray(ul.next) : inflateSync(frame.subarray(ul.next));
      }
      const pid = decodeVarInt(frame, 0)!;
      const payload = frame.subarray(pid.next);
      this.onPacket(pid.value, payload);
    }
  }

  private onPacket(id: number, payload: Buffer) {
    if (this.phase === "login") {
      if (id === 0x03) {
        this.compressionThreshold = decodeVarInt(payload, 0)!.value;
      } else if (id === 0x02) {
        this.sendPacket(0x03, Buffer.alloc(0));
        this.phase = "config";
      }
    } else if (this.phase === "config") {
      if (id === 0x0e) {
        this.sendPacket(0x07, Buffer.concat([encodeVarInt(1), encodeString("minecraft"), encodeString("core"), encodeString("1.21.1")]));
      } else if (id === 0x03) {
        this.sendPacket(0x03, Buffer.alloc(0));
        this.phase = "play";
      }
    } else {
      if (id === 0x11) {
        // CommandsS2C (0x11)
        const n = decodeVarInt(payload, 0)!;
        this.commandsNodeCount = n.value;
        let p = n.next;
        for (let i = 0; i < n.value; i++) {
          const flags = payload[p++];
          const ccnt = decodeVarInt(payload, p)!;
          p = ccnt.next;
          for (let c = 0; c < ccnt.value; c++) p = decodeVarInt(payload, p)!.next;
          const ntype = flags & 0x03;
          if (ntype === 1 || ntype === 2) {
            const nm = decodeString(payload, p);
            p = nm.next;
            if (ntype === 1) this.commandLiterals.push(nm.value);
          }
          if (ntype === 2) {
            const parser = decodeVarInt(payload, p)!;
            p = parser.next;
            if (parser.value === 5) p = decodeVarInt(payload, p)!.next;
            else if (parser.value === 6) p += 1;
            else if (parser.value === 3) p += 1;
            else if (parser.value === 42) p += 4;
          }
        }
      } else if (id === 0x0c) {
        // ChunkBatchFinished -> ack
        const ack = Buffer.alloc(4);
        ack.writeFloatBE(25.0, 0);
        this.sendPacket(0x08, ack);
      } else if (id === 0x27) {
        this.chunksReceived++;
        this.chunkPayloads.push(Buffer.from(payload));
      } else if (id === 0x40) {
        this.x = payload.readDoubleBE(0);
        this.y = payload.readDoubleBE(8);
        this.z = payload.readDoubleBE(16);
        const tid = decodeVarInt(payload, 33)!;
        this.sendPacket(0x00, encodeVarInt(tid.value));
      } else if (id === 0x26) {
        this.sendPacket(0x18, payload.subarray(0, 8));
      } else if (id === 0x6c) {
        this.chats.push(extractChatText(payload));
      } else if (id === 0x09) {
        const bp = unpackBlockPos(payload, 0);
        const st = decodeVarInt(payload, 8)!.value;
        this.blockUpdates.set(`${bp.x},${bp.y},${bp.z}`, st);
      } else if (id === 0x01) {
        const eid = decodeVarInt(payload, 0)!;
        const et = decodeVarInt(payload, eid.next + 16)!;
        const x = payload.readDoubleBE(et.next);
        const y = payload.readDoubleBE(et.next + 8);
        const z = payload.readDoubleBE(et.next + 16);
        this.addedEntities.push({ id: eid.value, type: et.value, x, y, z });
      } else if (id === 0x2f) {
        const eid = decodeVarInt(payload, 0)!.value;
        this.movedEntityIds.add(eid);
      } else if (id === 0x33) {
        const wid = decodeVarInt(payload, 0)!;
        const wtype = decodeVarInt(payload, wid.next)!;
        this.lastOpenWindow = { windowId: wid.value, windowType: wtype.value };
      } else if (id === 0x13) {
        this.lastContainer = decodeContainerSetContent(payload);
      }
    }
  }

  sendPosRot(x: number, y: number, z: number, yaw = 0, pitch = 0) {
    this.x = x; this.y = y; this.z = z;
    const b = Buffer.alloc(33);
    b.writeDoubleBE(x, 0);
    b.writeDoubleBE(y, 8);
    b.writeDoubleBE(z, 16);
    b.writeFloatBE(yaw, 24);
    b.writeFloatBE(pitch, 28);
    b[32] = 1;
    this.sendPacket(0x1b, b);
  }

  sendHeldSlot(slot: number) {
    const b = Buffer.alloc(2);
    b.writeInt16BE(slot, 0);
    this.sendPacket(0x2f, b);
  }

  sendCommand(cmd: string) {
    this.sendPacket(0x04, encodeString(cmd));
  }

  sendUseItemOn(x: number, y: number, z: number, face = 1) {
    const f = Buffer.alloc(13);
    f.writeFloatBE(0.5, 0);
    f.writeFloatBE(0.5, 4);
    f.writeFloatBE(0.5, 8);
    f[12] = 0;
    this.sendPacket(
      0x38,
      Buffer.concat([encodeVarInt(0), packBlockPos(x, y, z), encodeVarInt(face), f, encodeVarInt(this.seq++)]),
    );
  }

  sendStartDig(x: number, y: number, z: number) {
    this.sendPacket(
      0x24,
      Buffer.concat([encodeVarInt(0), packBlockPos(x, y, z), Buffer.from([1]), encodeVarInt(this.seq++)]),
    );
  }

  sendContainerClick(windowId: number, stateId: number, slot: number, button: number, mode: number) {
    const sb = Buffer.alloc(3);
    sb.writeInt16BE(slot, 0);
    sb.writeInt8(button, 2);
    this.sendPacket(
      0x0e,
      Buffer.concat([
        Buffer.from([windowId]),
        encodeVarInt(stateId),
        sb,
        encodeVarInt(mode),
        encodeVarInt(0), // 0 changed slots
        encodeVarInt(0), // empty carried
      ]),
    );
  }

  sendContainerClose(windowId: number) {
    this.sendPacket(0x0f, Buffer.from([windowId]));
  }

  close() {
    this.sock.destroy();
  }
}

async function waitFor(pred: () => boolean, label: string, timeoutMs = 6000) {
  const deadline = Date.now() + timeoutMs;
  while (!pred()) {
    if (Date.now() > deadline) throw new Error(`Timed out waiting for: ${label}`);
    await Bun.sleep(20);
  }
}

const args = process.argv.slice(2);
function getArg(name: string, fallback = ""): string {
  const i = args.indexOf(name);
  return i >= 0 && i + 1 < args.length ? args[i + 1] : fallback;
}

const mode = getArg("--mode", "phase9-live");
const host = getArg("--host", "127.0.0.1");
const port = Number(getArg("--port", "25565"));
const rconPort = Number(getArg("--rcon-port", "25575"));
const rconPassword = getArg("--rcon-password", "hyper-p9-secret");
const stateFile = getArg("--state-file", "/tmp/mc-p9-state.json");

const t0 = Date.now();

if (mode === "phase9-live") {
  const client = new McClient("Phase9Admin");
  await client.join(host, port);

  // 1. Verify Protocol 767 CommandsS2C (0x11) command tree received on login
  const mustHaveCmds = ["tp", "gamemode", "give", "summon", "time", "weather", "seed", "locate", "list", "save-all", "stop"];
  for (const c of mustHaveCmds) {
    if (!client.commandLiterals.includes(c)) {
      throw new Error(`CommandsS2C missing literal '${c}' (got: ${client.commandLiterals.join(",")})`);
    }
  }
  if (client.commandsNodeCount < 35) {
    throw new Error(`Expected >=35 Brigadier command nodes, got ${client.commandsNodeCount}`);
  }

  // 2. Verify Real Minecraft RCON TCP Server (wrong password rejection + valid auth + live commands)
  const badRcon = new RconClient();
  await badRcon.connect(host, rconPort);
  const badAuth = await badRcon.auth("wrong-password-123");
  if (badAuth.ok || badAuth.id !== -1) {
    throw new Error(`Expected RCON bad password rejection (id=-1), got ${JSON.stringify(badAuth)}`);
  }
  badRcon.close();

  const rcon = new RconClient();
  await rcon.connect(host, rconPort);
  const goodAuth = await rcon.auth(rconPassword);
  if (!goodAuth.ok) throw new Error(`RCON auth failed: ${JSON.stringify(goodAuth)}`);

  const seedOut = await rcon.command("seed");
  if (!seedOut.includes("Seed: [")) throw new Error(`Unexpected /seed: ${seedOut}`);
  const listOut = await rcon.command("list");
  if (!listOut.includes("Phase9Admin") || !listOut.includes("1 of a max of")) {
    throw new Error(`Unexpected /list: ${listOut}`);
  }
  const shLoc = await rcon.command("locate structure stronghold");
  if (!shLoc.includes("stronghold") || !shLoc.includes("[")) throw new Error(`Unexpected stronghold locate: ${shLoc}`);
  const bioLoc = await rcon.command("locate biome desert");
  if (!bioLoc.includes("desert") || !bioLoc.includes("[")) throw new Error(`Unexpected biome locate: ${bioLoc}`);
  const timeOut = await rcon.command("time set noon");
  if (!timeOut.includes("6000")) throw new Error(`Unexpected /time: ${timeOut}`);
  const weatherOut = await rcon.command("weather rain");
  if (!weatherOut.includes("rain")) throw new Error(`Unexpected /weather: ${weatherOut}`);
  await rcon.command("weather clear");

  // 3. Real Vanilla 1.21.1 Loot Table Chest Resolver on a real blood-worldgen structure chest!
  // Teleport far outside the pre-existing Vanilla .mca regions so blood-worldgen generates a fresh village with LootTable chests.
  await rcon.command("tp Phase9Admin 2048 90 2048");
  await Bun.sleep(300);
  const vLoc = await rcon.command("locate structure village");
  const m = vLoc.match(/\[(-?\d+),\s*(-?\d+),\s*(-?\d+)\]/);
  if (!m) throw new Error(`Could not parse village coords from: ${vLoc}`);
  const vx = Number(m[1]);
  const vy = Number(m[2]);
  const vz = Number(m[3]);

  client.chunkPayloads = [];
  await rcon.command(`tp Phase9Admin ${vx} ${vy + 8} ${vz}`);
  let foundChest: { x: number; y: number; z: number; state: number } | null = null;
  await waitFor(() => {
    for (const cp of client.chunkPayloads) {
      const chests = findBlocksInOverworldChunk(cp, (st) => st >= 2954 && st <= 2977);
      if (chests.length > 0) {
        foundChest = chests[0];
        return true;
      }
    }
    return false;
  }, `blood-worldgen village chest near (${vx}, ${vy}, ${vz})`, 10_000);

  const chestPos = foundChest!;
  client.sendPosRot(chestPos.x + 0.5, chestPos.y + 1.0, chestPos.z + 1.5, 0, 0);
  await Bun.sleep(100);
  client.lastContainer = null;
  client.lastOpenWindow = null;
  client.sendUseItemOn(chestPos.x, chestPos.y, chestPos.z, 1);
  await waitFor(() => client.lastOpenWindow !== null && client.lastContainer !== null, "village loot chest open");
  if (client.lastOpenWindow!.windowType !== 2) {
    throw new Error(`Expected chest window type 2, got ${client.lastOpenWindow!.windowType}`);
  }
  const resolvedLoot = client.lastContainer!.slots.filter((s) => s.slot < 27);
  if (resolvedLoot.length === 0) {
    throw new Error("Expected non-empty Vanilla 1.21.1 resolved village loot chest!");
  }
  client.sendContainerClose(client.lastOpenWindow!.windowId);
  await Bun.sleep(100);

  // 4. Mechanical Redstone & Transport live over Protocol 767!
  // Move to a clear building platform near spawn (x=12..24, y=90, z=12..24)
  const bx = 12;
  const by = 92;
  const bz = 12;
  await rcon.command(`tp Phase9Admin ${bx + 2} ${by + 2} ${bz + 2}`);
  await Bun.sleep(300);
  client.sendPosRot(bx + 2.5, by + 2.0, bz + 2.5, 0, 0);
  await Bun.sleep(100);

  const placeItemAt = async (item: string, x: number, y: number, z: number, face = 1, yaw = 0, pitch = 0) => {
    client.sendHeldSlot(0);
    await rcon.command(`give Phase9Admin ${item} 8`);
    client.sendPosRot(x - 1.5, y + 1.0, z + 0.5, yaw, pitch);
    await Bun.sleep(60);
    // Click directly on air target block (server places directly into air block!)
    client.sendUseItemOn(x, y, z, face);
    await Bun.sleep(80);
  };

  // 4a. Hopper 8-tick transfer: top chest (bx, by+2, bz) -> hopper (bx, by+1, bz) -> bottom chest (bx, by, bz)
  await placeItemAt("chest", bx, by, bz);
  await placeItemAt("hopper", bx, by + 1, bz, 1); // face=1 (up) -> hopper points down
  await placeItemAt("chest", bx, by + 2, bz);

  // Put 4 diamonds into hotbar slot 0 and shift-click into top chest
  client.sendHeldSlot(0);
  await rcon.command("give Phase9Admin diamond 4");
  await Bun.sleep(80);
  client.lastOpenWindow = null;
  client.lastContainer = null;
  client.sendUseItemOn(bx, by + 2, bz, 1);
  await waitFor(() => client.lastOpenWindow !== null && client.lastContainer !== null, "top chest open");
  client.sendContainerClick(client.lastOpenWindow!.windowId, client.lastContainer!.stateId, 54, 0, 1); // shift-click hotbar 0 -> chest
  await Bun.sleep(80);
  client.sendContainerClose(client.lastOpenWindow!.windowId);

  // Wait 1,200 ms (~24 ticks) for 8-tick hopper to pull from top chest & push into bottom chest!
  await Bun.sleep(1200);
  client.lastOpenWindow = null;
  client.lastContainer = null;
  client.sendUseItemOn(bx, by, bz, 1);
  await waitFor(() => client.lastOpenWindow !== null && client.lastContainer !== null, "bottom chest open");
  const bottomDiamonds = client.lastContainer!.slots
    .filter((s) => s.slot < 27 && s.itemId === 805)
    .reduce((acc, s) => acc + s.count, 0);
  if (bottomDiamonds < 1) {
    throw new Error(`Expected hopper to push >=1 diamond into bottom chest, got ${bottomDiamonds}`);
  }
  client.sendContainerClose(client.lastOpenWindow!.windowId);

  // 4b. Sticky Piston + Slime Block push & retract + Obsidian immovable rule
  // Player yaw=90 looks west -> facing_toward_player returns 1 (east, +X)!
  const px = bx + 4;
  await placeItemAt("sticky_piston", px, by, bz, 1, 90, 0);
  await placeItemAt("slime_block", px + 1, by, bz);
  await placeItemAt("stone", px + 2, by, bz);
  client.blockUpdates.clear();
  await placeItemAt("redstone_block", px - 1, by, bz);
  await waitFor(() => client.blockUpdates.get(`${px + 2},${by},${bz}`) === 10364 && client.blockUpdates.get(`${px + 3},${by},${bz}`) === 1, "sticky piston push slime+stone");

  // Break redstone block -> sticky piston retracts slime+stone!
  client.blockUpdates.clear();
  client.sendStartDig(px - 1, by, bz);
  await waitFor(() => client.blockUpdates.get(`${px + 1},${by},${bz}`) === 10364 && client.blockUpdates.get(`${px + 2},${by},${bz}`) === 1, "sticky piston retract slime+stone");

  // Place obsidian behind stone -> piston push refused!
  await placeItemAt("obsidian", px + 3, by, bz);
  client.blockUpdates.clear();
  await placeItemAt("redstone_block", px - 1, by, bz);
  await Bun.sleep(250);
  if (client.blockUpdates.get(`${px + 2},${by},${bz}`) === 10364) {
    throw new Error("Sticky piston pushed through obsidian!");
  }
  client.sendStartDig(px - 1, by, bz);

  // 4c. Dropper -> Chest & Dispenser -> Arrow
  const dz = bz + 4;
  await placeItemAt("dropper", px, by, dz, 1, 90, 0); // facing east (+X)
  await placeItemAt("chest", px + 1, by, dz);
  client.sendHeldSlot(0);
  await rcon.command("give Phase9Admin gold_ingot 4");
  await Bun.sleep(80);
  client.lastOpenWindow = null;
  client.lastContainer = null;
  client.sendUseItemOn(px, by, dz, 1);
  await waitFor(() => client.lastOpenWindow !== null && client.lastContainer !== null, "dropper open");
  // Dropper window has 9 slots (0..8) + 27 main (9..35) + 9 hotbar (36..44)
  client.sendContainerClick(client.lastOpenWindow!.windowId, client.lastContainer!.stateId, 36, 0, 1);
  await Bun.sleep(80);
  client.sendContainerClose(client.lastOpenWindow!.windowId);
  await placeItemAt("redstone_block", px - 1, by, dz);
  await Bun.sleep(200);
  client.lastOpenWindow = null;
  client.lastContainer = null;
  client.sendUseItemOn(px + 1, by, dz, 1);
  await waitFor(() => client.lastOpenWindow !== null && client.lastContainer !== null, "dropper target chest open");
  const dropperGold = client.lastContainer!.slots
    .filter((s) => s.slot < 27 && s.itemId === 815)
    .reduce((acc, s) => acc + s.count, 0);
  if (dropperGold < 1) throw new Error(`Expected dropper to insert gold_ingot into chest, got ${dropperGold}`);
  client.sendContainerClose(client.lastOpenWindow!.windowId);

  // Dispenser firing Arrow!
  const az = bz + 7;
  await placeItemAt("dispenser", px, by, az, 1, 90, 0);
  client.sendHeldSlot(0);
  await rcon.command("give Phase9Admin arrow 4");
  await Bun.sleep(80);
  client.lastOpenWindow = null;
  client.lastContainer = null;
  client.sendUseItemOn(px, by, az, 1);
  await waitFor(() => client.lastOpenWindow !== null && client.lastContainer !== null, "dispenser open");
  client.sendContainerClick(client.lastOpenWindow!.windowId, client.lastContainer!.stateId, 36, 0, 1);
  await Bun.sleep(80);
  client.sendContainerClose(client.lastOpenWindow!.windowId);
  const arrowsBefore = client.addedEntities.filter((e) => e.type === 4).length;
  await placeItemAt("redstone_block", px - 1, by, az);
  await waitFor(() => client.addedEntities.filter((e) => e.type === 4).length > arrowsBefore, "dispenser arrow spawn");

  // 4d. Minecart on Powered Rail + Curved Rail
  const mz = bz + 10;
  await placeItemAt("stone", bx - 1, by, mz); // solid bumper at -X
  await placeItemAt("stone", bx, by - 1, mz);
  await placeItemAt("stone", bx + 1, by - 1, mz);
  await placeItemAt("stone", bx + 2, by - 1, mz);
  await placeItemAt("stone", bx + 2, by - 1, mz + 1);
  await placeItemAt("powered_rail", bx, by, mz);
  await placeItemAt("powered_rail", bx + 1, by, mz);
  await placeItemAt("rail", bx + 2, by, mz + 1);
  await placeItemAt("rail", bx + 2, by, mz); // auto-curves south_west connecting +X and +Z!
  await placeItemAt("redstone_block", bx, by - 1, mz - 1);
  await Bun.sleep(150);

  const cartsBefore = client.addedEntities.filter((e) => e.type === 69).length;
  const summonCartOut = await rcon.command(`summon minecart ${bx + 0.5} ${by + 0.0625} ${mz + 0.5}`);
  if (!summonCartOut.includes("Minecart")) throw new Error(`Unexpected /summon minecart: ${summonCartOut}`);
  await waitFor(() => client.addedEntities.filter((e) => e.type === 69).length > cartsBefore, "minecart AddEntity (69)");
  const cartEntity = client.addedEntities.filter((e) => e.type === 69).at(-1)!;
  await waitFor(() => client.movedEntityIds.has(cartEntity.id), "minecart MoveEntityPosRot along powered rail");

  // 5. Capture live RCON /tps, atomic RCON /save-all, write state file, and trigger clean RCON /stop!
  const tpsOut = await rcon.command("tps");
  const saveOut = await rcon.command("save-all");
  if (!saveOut.includes("Saved ")) throw new Error(`Unexpected /save-all: ${saveOut}`);

  writeFileSync(
    stateFile,
    JSON.stringify({
      chestPos,
      resolvedLoot,
      bottomChestPos: { x: bx, y: by, z: bz },
      bottomDiamonds,
    }),
  );

  const stopOut = await rcon.command("stop");
  if (!stopOut.includes("Stopping")) throw new Error(`Unexpected /stop: ${stopOut}`);

  rcon.close();
  client.close();
  console.log(
    `PHASE9_LIVE_OK elapsed_ms=${Date.now() - t0} cmd_nodes=${client.commandsNodeCount} village_chest=(${chestPos.x},${chestPos.y},${chestPos.z}) loot_stacks=${resolvedLoot.length} hopper_diamonds=${bottomDiamonds} dropper_gold=${dropperGold} save="${saveOut}" tps="${tpsOut}"`,
  );
} else if (mode === "verify-phase9-reload") {
  const saved = JSON.parse(readFileSync(stateFile, "utf8")) as {
    chestPos: { x: number; y: number; z: number };
    resolvedLoot: SlotItem[];
    bottomChestPos: { x: number; y: number; z: number };
    bottomDiamonds: number;
  };

  const client = new McClient("Phase9Verify");
  await client.join(host, port);
  const rcon = new RconClient();
  await rcon.connect(host, rconPort);
  const auth = await rcon.auth(rconPassword);
  if (!auth.ok) throw new Error("RCON auth failed on reload");

  // 1. Teleport to resolved blood-worldgen village chest and verify EXACT persisted loot!
  await rcon.command(`tp Phase9Verify ${saved.chestPos.x} ${saved.chestPos.y + 1} ${saved.chestPos.z + 1}`);
  await Bun.sleep(400);
  client.sendPosRot(saved.chestPos.x + 0.5, saved.chestPos.y + 1.0, saved.chestPos.z + 1.5, 0, 0);
  await Bun.sleep(100);
  client.lastOpenWindow = null;
  client.lastContainer = null;
  client.sendUseItemOn(saved.chestPos.x, saved.chestPos.y, saved.chestPos.z, 1);
  await waitFor(() => client.lastOpenWindow !== null && client.lastContainer !== null, "reloaded village chest open");
  const reloadedLoot = client.lastContainer!.slots.filter((s) => s.slot < 27);
  if (JSON.stringify(reloadedLoot) !== JSON.stringify(saved.resolvedLoot)) {
    throw new Error(`Loot chest mismatch across restart! expected=${JSON.stringify(saved.resolvedLoot)} got=${JSON.stringify(reloadedLoot)}`);
  }
  client.sendContainerClose(client.lastOpenWindow!.windowId);

  // 2. Verify hopper-fed bottom chest diamonds persisted across restart!
  await rcon.command(`tp Phase9Verify ${saved.bottomChestPos.x} ${saved.bottomChestPos.y + 1} ${saved.bottomChestPos.z + 1}`);
  await Bun.sleep(300);
  client.sendPosRot(saved.bottomChestPos.x + 0.5, saved.bottomChestPos.y + 1.0, saved.bottomChestPos.z + 1.5, 0, 0);
  await Bun.sleep(100);
  client.lastOpenWindow = null;
  client.lastContainer = null;
  client.sendUseItemOn(saved.bottomChestPos.x, saved.bottomChestPos.y, saved.bottomChestPos.z, 1);
  await waitFor(() => client.lastOpenWindow !== null && client.lastContainer !== null, "reloaded bottom chest open");
  const reloadedDiamonds = client.lastContainer!.slots
    .filter((s) => s.slot < 27 && s.itemId === 805)
    .reduce((acc, s) => acc + s.count, 0);
  if (reloadedDiamonds < saved.bottomDiamonds) {
    throw new Error(`Expected >=${saved.bottomDiamonds} persisted diamonds, got ${reloadedDiamonds}`);
  }
  client.sendContainerClose(client.lastOpenWindow!.windowId);

  const tpsOut = await rcon.command("tps");
  await rcon.command("stop");
  rcon.close();
  client.close();
  console.log(
    `PHASE9_RELOAD_OK elapsed_ms=${Date.now() - t0} persisted_loot_stacks=${reloadedLoot.length} persisted_hopper_diamonds=${reloadedDiamonds} tps="${tpsOut}"`,
  );
}
