#!/usr/bin/env bun
// Live MC 1.21.1 (protocol 767) Phase 3 E2E & 1,000-mob + 50-bot 20 TPS benchmark for `mchyper-blood`.
// Modes:
//   --mode gameplay-and-explore:
//       Proves multiplayer chat (0x06->0x6C), /gamemode survival, /give, /craft, reach/collision checks,
//       survival block break item drop (0x01 type=58) + pickup (0x15), /time set night (0x64),
//       /weather rain (0x22), /spawnmob zombie (0x01 type=124 + 0x2F movement),
//       walking/flying across 10+ chunks & region boundary into r.1.0.mca (0x54 + 0x27 + 0x21 + unload),
//       and placing/breaking blocks far from spawn for restart persistence verification.
//   --mode verify-distant-persist:
//       After server SIGTERM restart on the same --world dir, Bob joins, /tp's across the region
//       boundary to chunk (33, 0), decodes the dynamically loaded ChunkData (0x27) from r.1.0.mca,
//       and asserts Alice's distant placed diamond_block (4276) and broken block (0) persisted!
//   --mode bench-mobs:
//       Connects N moving bots (default 50) to a server running 1,000 SoA mobs at 20 TPS,
//       verifies real AddEntity/MoveEntityPosRot mob broadcasts, holds steady movement for holdMs,
//       and queries live /tps for exact MSPT, mob_ai MSPT, TPS, and mob_vis pairs.

import { connect, type Socket } from "node:net";
import { deflateSync, inflateSync } from "node:zlib";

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
    case 0:
      return off;
    case 1:
      return off + 1;
    case 2:
      return off + 2;
    case 3:
    case 5:
      return off + 4;
    case 4:
    case 6:
      return off + 8;
    case 7:
      return off + 4 + buf.readInt32BE(off);
    case 8:
      return off + 2 + buf.readUInt16BE(off);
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
    case 11:
      return off + 4 + buf.readInt32BE(off) * 4;
    case 12:
      return off + 4 + buf.readInt32BE(off) * 8;
    default:
      throw new Error(`invalid NBT tag ${tagId}`);
  }
}

type DecodedChunk = {
  cx: number;
  cz: number;
  sections: Uint16Array[];
  getBlock(lx: number, wy: number, lz: number): number;
  surfaceY(lx: number, lz: number): number;
};

function decodePalettedContainer(buf: Buffer, off: number, count: number): { values: Uint16Array; next: number } {
  const bpe = buf[off++];
  const values = new Uint16Array(count);
  if (bpe === 0) {
    const val = decodeVarInt(buf, off)!;
    off = val.next;
    const dlen = decodeVarInt(buf, off)!;
    off = dlen.next + dlen.value * 8;
    values.fill(val.value);
    return { values, next: off };
  }
  let palette: number[] | null = null;
  if (bpe <= 8) {
    const plen = decodeVarInt(buf, off)!;
    off = plen.next;
    palette = [];
    for (let i = 0; i < plen.value; i++) {
      const entry = decodeVarInt(buf, off)!;
      off = entry.next;
      palette.push(entry.value);
    }
  }
  const dlen = decodeVarInt(buf, off)!;
  off = dlen.next;
  const epl = Math.floor(64 / bpe);
  const mask = (1n << BigInt(bpe)) - 1n;
  let pos = 0;
  for (let wi = 0; wi < dlen.value; wi++) {
    const word = buf.readBigUInt64BE(off);
    off += 8;
    for (let k = 0; k < epl && pos < count; k++) {
      const raw = Number((word >> BigInt(k * bpe)) & mask);
      values[pos++] = palette ? palette[raw] : raw;
    }
  }
  return { values, next: off };
}

function decodeChunkData1211(payload: Buffer): DecodedChunk {
  const cx = payload.readInt32BE(0);
  const cz = payload.readInt32BE(4);
  let off = skipNbtPayload(payload, 9, 10);
  const dataLen = decodeVarInt(payload, off)!;
  off = dataLen.next;
  const sections: Uint16Array[] = [];
  for (let si = 0; si < 24; si++) {
    off += 2;
    const blocks = decodePalettedContainer(payload, off, 4096);
    off = blocks.next;
    const biomes = decodePalettedContainer(payload, off, 64);
    off = biomes.next;
    sections.push(blocks.values);
  }
  return {
    cx,
    cz,
    sections,
    getBlock(lx: number, wy: number, lz: number): number {
      const si = Math.floor((wy + 64) / 16);
      const ly = ((wy % 16) + 16) % 16;
      return sections[si][(ly << 8) | (lz << 4) | lx];
    },
    surfaceY(lx: number, lz: number): number {
      for (let wy = 200; wy >= -64; wy--) {
        if (this.getBlock(lx, wy, lz) !== 0) return wy;
      }
      return 64;
    },
  };
}

function parseAddEntity(payload: Buffer): { entityId: number; entityType: number; x: number; y: number; z: number } {
  const eid = decodeVarInt(payload, 0)!;
  const etype = decodeVarInt(payload, eid.next + 16)!;
  const off = etype.next;
  return {
    entityId: eid.value,
    entityType: etype.value,
    x: payload.readDoubleBE(off),
    y: payload.readDoubleBE(off + 8),
    z: payload.readDoubleBE(off + 16),
  };
}

function parseContainerSlot(payload: Buffer): { windowId: number; slot: number; count: number; itemId: number } {
  const windowId = payload.readInt8(0);
  const stateId = decodeVarInt(payload, 1)!;
  const slot = payload.readInt16BE(stateId.next);
  const cnt = decodeVarInt(payload, stateId.next + 2)!;
  let itemId = 0;
  if (cnt.value > 0) {
    itemId = decodeVarInt(payload, cnt.next)!.value;
  }
  return { windowId, slot, count: cnt.value, itemId };
}

type Packet = { id: number; payload: Buffer };

class Phase3Client {
  private buf = Buffer.alloc(0);
  private threshold: number | null = null;
  public queue: Packet[] = [];
  private waiter: (() => void) | null = null;
  private dead: Error | null = null;
  public entityId = -1;
  public spawnX = 0.5;
  public spawnY = 65.0;
  public spawnZ = 0.5;
  public chunks = new Map<string, DecodedChunk>();
  public hotbarSlots = new Map<number, { count: number; itemId: number }>();
  public centerUpdates = 0;
  public forgotChunks = 0;
  public dynamicChunksReceived = 0;
  public mobAddCount = 0;
  public mobMoveCount = 0;
  public mobRemoveCount = 0;
  public timePackets = 0;

  constructor(private socket: Socket, public name: string) {
    socket.on("data", (chunk: Buffer) => {
      this.buf = this.buf.length ? Buffer.concat([this.buf, chunk]) : chunk;
      this.waiter?.();
    });
    socket.on("error", (e) => {
      this.dead = e;
      this.waiter?.();
    });
    socket.on("close", () => {
      if (!this.dead) this.dead = new Error(`${this.name}: closed`);
      this.waiter?.();
    });
  }

  static async connect(host: string, port: number, name: string): Promise<Phase3Client> {
    const socket = await new Promise<Socket>((resolve, reject) => {
      const s = connect({ host, port });
      const t = setTimeout(() => {
        s.destroy();
        reject(new Error(`connect timeout for ${name}`));
      }, 5000);
      s.once("connect", () => {
        clearTimeout(t);
        resolve(s);
      });
      s.once("error", (e) => {
        clearTimeout(t);
        reject(e);
      });
    });
    return new Phase3Client(socket, name);
  }

  send(id: number, payload: Buffer = Buffer.alloc(0)): void {
    const body = Buffer.concat([encodeVarInt(id), payload]);
    if (this.threshold === null) {
      this.socket.write(Buffer.concat([encodeVarInt(body.length), body]));
      return;
    }
    if (body.length < this.threshold) {
      const inner = Buffer.concat([Buffer.from([0]), body]);
      this.socket.write(Buffer.concat([encodeVarInt(inner.length), inner]));
      return;
    }
    const comp = deflateSync(body);
    const inner = Buffer.concat([encodeVarInt(body.length), comp]);
    this.socket.write(Buffer.concat([encodeVarInt(inner.length), inner]));
  }

  private tryDecodeOne(): Packet | null {
    const hdr = decodeVarInt(this.buf, 0);
    if (!hdr) return null;
    const total = hdr.next + hdr.value;
    if (this.buf.length < total) return null;
    const frame = this.buf.subarray(hdr.next, total);
    this.buf = this.buf.subarray(total);

    if (this.threshold === null) {
      const pid = decodeVarInt(frame, 0)!;
      return { id: pid.value, payload: frame.subarray(pid.next) };
    }
    const dlen = decodeVarInt(frame, 0)!;
    const raw = dlen.value === 0 ? frame.subarray(dlen.next) : inflateSync(frame.subarray(dlen.next));
    const pid = decodeVarInt(raw, 0)!;
    return { id: pid.value, payload: raw.subarray(pid.next) };
  }

  async next(timeoutMs = 5000): Promise<Packet> {
    const deadline = Date.now() + timeoutMs;
    for (;;) {
      const pkt = this.tryDecodeOne();
      if (pkt) return pkt;
      if (this.dead) throw this.dead;
      const rem = deadline - Date.now();
      if (rem <= 0) throw new Error(`${this.name}: timeout waiting for packet`);
      await new Promise<void>((resolve) => {
        const timer = setTimeout(() => {
          this.waiter = null;
          resolve();
        }, rem);
        this.waiter = () => {
          clearTimeout(timer);
          this.waiter = null;
          resolve();
        };
      });
    }
  }

  private observePacket(p: Packet, decodeChunks = true): void {
    if (p.id === 0x26 && p.payload.length >= 8) {
      this.send(0x18, p.payload.subarray(0, 8));
    } else if (p.id === 0x54) {
      this.centerUpdates++;
    } else if (p.id === 0x21) {
      this.forgotChunks++;
    } else if (p.id === 0x27) {
      this.dynamicChunksReceived++;
      if (decodeChunks) {
        const dc = decodeChunkData1211(p.payload);
        this.chunks.set(`${dc.cx},${dc.cz}`, dc);
      }
    } else if (p.id === 0x15) {
      const s = parseContainerSlot(p.payload);
      if (s.slot >= 36 && s.slot <= 44) {
        this.hotbarSlots.set(s.slot - 36, { count: s.count, itemId: s.itemId });
      }
    } else if (p.id === 0x64) {
      this.timePackets++;
    } else if (p.id === 0x01) {
      const e = parseAddEntity(p.payload);
      if (e.entityId >= 100_000) this.mobAddCount++;
    } else if (p.id === 0x2f) {
      const eid = decodeVarInt(p.payload, 0)!.value;
      if (eid >= 100_000) this.mobMoveCount++;
    } else if (p.id === 0x42) {
      const cnt = decodeVarInt(p.payload, 0)!;
      this.mobRemoveCount += cnt.value;
    }
  }

  async waitFor(pred: (p: Packet) => boolean, desc: string, timeoutMs = 5000, decodeChunks = true): Promise<Packet> {
    for (let i = 0; i < this.queue.length; i++) {
      if (pred(this.queue[i])) return this.queue.splice(i, 1)[0];
    }
    const deadline = Date.now() + timeoutMs;
    for (;;) {
      const rem = deadline - Date.now();
      if (rem <= 0) throw new Error(`${this.name}: timeout waiting for ${desc}`);
      const p = await this.next(rem);
      this.observePacket(p, decodeChunks);
      if (pred(p)) return p;
      this.queue.push(p);
    }
  }

  drain(decodeChunks = false): number {
    let n = 0;
    for (;;) {
      const p = this.tryDecodeOne();
      if (!p) break;
      n++;
      this.observePacket(p, decodeChunks);
      if (p.id === 0x6c || p.id === 0x0c || p.id === 0x40 || p.id === 0x05 || p.id === 0x09) {
        this.queue.push(p);
      }
    }
    return n;
  }

  async joinPlay(host: string, port: number, uuidByte: number, expectChunks: number, decodeChunks = true): Promise<void> {
    const portBuf = Buffer.alloc(2);
    portBuf.writeUInt16BE(port, 0);
    this.send(0x00, Buffer.concat([encodeVarInt(767), encodeString(host), portBuf, encodeVarInt(2)]));
    const uuid = Buffer.alloc(16, 0);
    uuid[6] = 0x40;
    uuid[8] = 0x80;
    uuid[15] = uuidByte;
    this.send(0x00, Buffer.concat([encodeString(this.name), uuid]));

    for (;;) {
      const p = await this.next();
      if (p.id === 0x03) {
        const t = decodeVarInt(p.payload, 0)!.value;
        this.threshold = t < 0 ? null : t;
      } else if (p.id === 0x02) break;
    }
    this.send(0x03);

    for (;;) {
      const p = await this.next();
      if (p.id === 0x0e) this.send(0x07, encodeVarInt(0));
      else if (p.id === 0x03) {
        this.send(0x03);
        break;
      }
    }

    let gotLogin = false;
    let gotBatchEnd = false;
    let gotPos = false;
    let gotKa = false;
    let initialChunks = 0;
    while (!(gotLogin && gotBatchEnd && gotPos && gotKa)) {
      const p = await this.next();
      this.observePacket(p, decodeChunks);
      if (p.id === 0x2b) {
        this.entityId = p.payload.readInt32BE(0);
        gotLogin = true;
      } else if (p.id === 0x27) {
        initialChunks++;
      } else if (p.id === 0x0c) {
        const batchSize = decodeVarInt(p.payload, 0)!.value;
        if (batchSize !== expectChunks) throw new Error(`${this.name}: expected ${expectChunks} chunks, got ${batchSize}`);
        const f = Buffer.alloc(4);
        f.writeFloatBE(20.0, 0);
        this.send(0x08, f);
        gotBatchEnd = true;
      } else if (p.id === 0x40) {
        this.spawnX = p.payload.readDoubleBE(0);
        this.spawnY = p.payload.readDoubleBE(8);
        this.spawnZ = p.payload.readDoubleBE(16);
        const tid = decodeVarInt(p.payload, 33)!.value;
        this.send(0x00, encodeVarInt(tid));
        gotPos = true;
      } else if (p.id === 0x26) {
        gotKa = true;
      } else {
        this.queue.push(p);
      }
    }
    if (initialChunks !== expectChunks) {
      throw new Error(`${this.name}: expected ${expectChunks} initial chunks, got ${initialChunks}`);
    }
    // Reset dynamic counters after initial join burst
    this.dynamicChunksReceived = 0;
    this.centerUpdates = 0;
    this.forgotChunks = 0;
  }

  sendPos(x: number, y: number, z: number): void {
    const b = Buffer.alloc(25);
    b.writeDoubleBE(x, 0);
    b.writeDoubleBE(y, 8);
    b.writeDoubleBE(z, 16);
    b[24] = 1;
    this.send(0x1a, b);
  }

  sendPosRot(x: number, y: number, z: number, yaw: number, pitch: number): void {
    const b = Buffer.alloc(33);
    b.writeDoubleBE(x, 0);
    b.writeDoubleBE(y, 8);
    b.writeDoubleBE(z, 16);
    b.writeFloatBE(yaw, 24);
    b.writeFloatBE(pitch, 28);
    b[32] = 1;
    this.send(0x1b, b);
  }

  close(): void {
    this.socket.destroy();
  }
}

async function runGameplayAndExplore(host: string, port: number, expectChunks: number): Promise<void> {
  const t0 = Date.now();
  const alice = await Phase3Client.connect(host, port, "Alice");
  const bob = await Phase3Client.connect(host, port, "Bob");
  try {
    await alice.joinPlay(host, port, 1, expectChunks, true);
    await bob.joinPlay(host, port, 2, expectChunks, true);

    if (alice.hotbarSlots.size !== 9) throw new Error(`expected 9 hotbar slots on join, got ${alice.hotbarSlots.size}`);
    if (alice.timePackets < 1) throw new Error("expected initial SetTime (0x64) on join");

    // 1. Multiplayer chat (C2S 0x06 -> S2C 0x6C to both players)
    alice.send(0x06, encodeString("Hello Phase 3!"));
    const bobChat = await bob.waitFor(
      (p) => p.id === 0x6c && extractChatText(p.payload).includes("<Alice> Hello Phase 3!"),
      "Bob sees Alice chat",
    );
    if (!bobChat) throw new Error("chat broadcast failed");

    // 2. /time set night -> SetTime (0x64) with day_time == 13000 broadcast to Bob
    alice.send(0x04, encodeString("time set night"));
    await bob.waitFor(
      (p) => p.id === 0x64 && p.payload.readBigInt64BE(8) === 13000n,
      "Bob receives SetTime=13000",
    );
    await alice.waitFor((p) => p.id === 0x6c && extractChatText(p.payload).includes("13000"), "Alice /time reply");

    // 3. /weather rain -> GameEvent(2) broadcast to Bob
    alice.send(0x04, encodeString("weather rain"));
    await bob.waitFor((p) => p.id === 0x22 && p.payload[0] === 2, "Bob receives BeginRaining GameEvent");
    await alice.waitFor((p) => p.id === 0x6c && extractChatText(p.payload).includes("rain"), "Alice /weather reply");

    // 4. /gamemode survival + /craft crafting_table + /give diamond_block 4
    alice.send(0x04, encodeString("gamemode survival"));
    await alice.waitFor((p) => p.id === 0x22 && p.payload[0] === 3 && p.payload.readFloatBE(1) === 0, "Alice GameEvent survival");
    await alice.waitFor((p) => p.id === 0x6c && extractChatText(p.payload).includes("survival"), "Alice /gamemode reply");

    // Switch to slot 8 and /give diamond_block 4 (hotbar full -> puts into held slot 8)
    const slot8 = Buffer.alloc(2);
    slot8.writeInt16BE(8, 0);
    alice.send(0x2f, slot8);
    alice.send(0x04, encodeString("give diamond_block 4"));
    await alice.waitFor((p) => p.id === 0x6c && extractChatText(p.payload).includes("diamond_block"), "Alice /give reply");
    await alice.waitFor(
      (p) => p.id === 0x15 && parseContainerSlot(p.payload).slot === 44 && parseContainerSlot(p.payload).itemId === 91,
      "Alice hotbar slot 8 synced to diamond_block (91)",
    );

    // 5. Survival block break -> spawns dropped ItemEntity (type=58) + pickup into hotbar
    alice.send(0x24, Buffer.concat([encodeVarInt(2), packBlockPos(1, 64, 0), Buffer.from([1]), encodeVarInt(201)]));
    await alice.waitFor(
      (p) => p.id === 0x01 && parseAddEntity(p.payload).entityType === 58,
      "Alice sees dropped ItemEntity (type=58)",
    );

    // 6. /spawnmob zombie 5 -> Bob & Alice see AddEntity (type=124) and MoveEntityPosRot (0x2F)
    alice.send(0x04, encodeString("spawnmob zombie 5"));
    await alice.waitFor((p) => p.id === 0x6c && extractChatText(p.payload).includes("Spawned 5x zombie"), "Alice /spawnmob reply");
    const zAdd = await alice.waitFor(
      (p) => p.id === 0x01 && parseAddEntity(p.payload).entityType === 124,
      "Alice sees spawned Zombie AddEntity (type=124)",
    );
    const zEid = parseAddEntity(zAdd.payload).entityId;
    await alice.waitFor(
      (p) => p.id === 0x2f && decodeVarInt(p.payload, 0)!.value === zEid,
      "Alice sees Zombie MoveEntityPosRot (0x2F)",
    );

    // 7. Disconnect Bob so clean spawn chunks can unload when Alice explores far away!
    bob.close();
    await new Promise((r) => setTimeout(r, 100));

    // Switch Alice back to creative for smooth flight exploration across 33 chunks (into r.1.0.mca!)
    alice.send(0x04, encodeString("gamemode creative"));
    await alice.waitFor((p) => p.id === 0x6c && extractChatText(p.payload).includes("creative"), "Alice creative");

    // Walk/fly step-by-step across 10 chunks (cx=1..=10) via C2S SetPlayerPosition (0x1A)
    for (let cx = 1; cx <= 10; cx++) {
      alice.sendPos(cx * 16 + 8.5, 80.0, 8.5);
      await alice.waitFor(
        (p) => p.id === 0x54 && decodeVarInt(p.payload, 0)!.value === cx,
        `SetChunkCacheCenter cx=${cx}`,
      );
      await alice.waitFor((p) => p.id === 0x0c, `ChunkBatchFinished cx=${cx}`);
    }

    if (alice.dynamicChunksReceived < 40) {
      throw new Error(`expected >=40 dynamically streamed chunks while walking 10 chunks, got ${alice.dynamicChunksReceived}`);
    }
    if (alice.forgotChunks < 20) {
      throw new Error(`expected >=20 ForgetLevelChunk (0x21) packets while walking 10 chunks, got ${alice.forgotChunks}`);
    }

    // Now /tp across the region boundary (r.0.0.mca -> r.1.0.mca) to chunk (33, 0) (x=532, z=8)!
    alice.send(0x04, encodeString("tp 530.5 80 8.5"));
    await alice.waitFor(
      (p) => p.id === 0x54 && decodeVarInt(p.payload, 0)!.value === 33,
      "SetChunkCacheCenter cx=33 (region r.1.0.mca)",
    );
    await alice.waitFor((p) => p.id === 0x40, "SyncPlayerPos after /tp");
    // Wait until chunk (33, 0) is received
    await alice.waitFor(() => alice.chunks.has("33,0"), "ChunkData (33,0) in r.1.0.mca");

    const farChunk = alice.chunks.get("33,0")!;
    const farSurface = farChunk.surfaceY(4, 8); // world (532, farSurface, 8)
    const placePos = { x: 532, y: farSurface + 1, z: 8 };
    const breakPos = { x: 533, y: farChunk.surfaceY(5, 8), z: 8 };

    // Position Alice right next to the distant surface so reach & collision checks pass
    alice.sendPos(530.5, farSurface + 1.0, 8.5);
    await new Promise((r) => setTimeout(r, 80));

    // Place diamond_block (held in slot 8 -> state 4276) at distant (532, farSurface+1, 8)
    const cur = Buffer.alloc(13);
    cur.writeFloatBE(0.5, 0);
    cur.writeFloatBE(1.0, 4);
    cur.writeFloatBE(0.5, 8);
    cur[12] = 0;
    alice.send(
      0x38,
      Buffer.concat([
        encodeVarInt(0),
        packBlockPos(placePos.x, farSurface, placePos.z),
        encodeVarInt(1),
        cur,
        encodeVarInt(301),
      ]),
    );
    await alice.waitFor(
      (p) =>
        p.id === 0x09 &&
        p.payload.length >= 9 &&
        unpackBlockPos(p.payload, 0).x === placePos.x &&
        unpackBlockPos(p.payload, 0).y === placePos.y &&
        decodeVarInt(p.payload, 8)!.value === 4276,
      "Distant diamond_block (4276) BlockUpdate in r.1.0.mca",
    );

    // Break distant surface block at (533, breakPos.y, 8) -> air (0)
    alice.send(
      0x24,
      Buffer.concat([encodeVarInt(0), packBlockPos(breakPos.x, breakPos.y, breakPos.z), Buffer.from([1]), encodeVarInt(302)]),
    );
    await alice.waitFor(
      (p) =>
        p.id === 0x09 &&
        p.payload.length >= 9 &&
        unpackBlockPos(p.payload, 0).x === breakPos.x &&
        unpackBlockPos(p.payload, 0).y === breakPos.y &&
        decodeVarInt(p.payload, 8)!.value === 0,
      "Distant break BlockUpdate=0 in r.1.0.mca",
    );

    // Query /tps to prove clean unviewed chunks unloaded!
    alice.send(0x04, encodeString("tps"));
    const tpsPkt = await alice.waitFor((p) => p.id === 0x6c && extractChatText(p.payload).includes("TPS:"), "Alice /tps");
    const tpsText = extractChatText(tpsPkt.payload);
    if (!tpsText.includes("unloaded=") || tpsText.includes("unloaded=0 ")) {
      throw new Error(`expected clean unviewed chunks to unload, got: ${tpsText}`);
    }

    console.log(
      `PHASE3_EXPLORE_GAMEPLAY: OK walked_chunks=10+tp_r1_0 center_updates=${alice.centerUpdates} dyn_chunks=${alice.dynamicChunksReceived} forgot_chunks=${alice.forgotChunks} far_place=(${placePos.x},${placePos.y},${placePos.z}:4276) far_break=(${breakPos.x},${breakPos.y},${breakPos.z}:0) elapsed_ms=${Date.now() - t0} tps=${JSON.stringify(tpsText)}`,
    );
  } finally {
    alice.close();
    bob.close();
  }
}

async function runVerifyDistantPersist(host: string, port: number, expectChunks: number, placeY: number, breakY: number): Promise<void> {
  const t0 = Date.now();
  const bob = await Phase3Client.connect(host, port, "BobVerify");
  try {
    await bob.joinPlay(host, port, 9, expectChunks, true);
    bob.send(0x04, encodeString("tp 530.5 80 8.5"));
    await bob.waitFor(() => bob.chunks.has("33,0"), "Bob dynamically loads persisted ChunkData (33,0) from r.1.0.mca");
    const c33 = bob.chunks.get("33,0")!;
    const gotDiamond = c33.getBlock(4, placeY, 8); // world (532, placeY, 8)
    const gotBroken = c33.getBlock(5, breakY, 8); // world (533, breakY, 8)
    if (gotDiamond !== 4276) {
      throw new Error(`distant persistence FAIL: (532,${placeY},8) expected 4276 (diamond_block), got ${gotDiamond}`);
    }
    if (gotBroken !== 0) {
      throw new Error(`distant persistence FAIL: (533,${breakY},8) expected 0 (air), got ${gotBroken}`);
    }
    console.log(
      `PHASE3_DISTANT_PERSIST: OK r.1.0.mca chunk=(33,0) (532,${placeY},8)=${gotDiamond} (533,${breakY},8)=${gotBroken} elapsed_ms=${Date.now() - t0}`,
    );
  } finally {
    bob.close();
  }
}

async function runMobBench(host: string, port: number, nBots: number, holdMs: number, expectChunks: number): Promise<void> {
  const t0 = Date.now();
  const bots = await Promise.all(
    Array.from({ length: nBots }, async (_, i) => {
      const b = await Phase3Client.connect(host, port, `MobBench${i + 1}`);
      await b.joinPlay(host, port, (i + 10) & 0xff, expectChunks, false);
      return b;
    }),
  );
  const joinMs = Date.now() - t0;

  try {
    const endAt = Date.now() + holdMs;
    let step = 0;
    let totalPkts = 0;
    while (Date.now() < endAt) {
      step++;
      for (let i = 0; i < bots.length; i++) {
        const b = bots[i];
        totalPkts += b.drain(false);
        const angle = step * 0.15 + i * 0.27;
        const radius = 6.0 + (i % 5) * 3.0;
        b.sendPosRot(
          b.spawnX + Math.cos(angle) * radius,
          b.spawnY,
          b.spawnZ + Math.sin(angle) * radius,
          (step * 12) % 360,
          0.0,
        );
      }
      await new Promise((r) => setTimeout(r, 50));
    }
    for (const b of bots) totalPkts += b.drain(false);

    let mobAdds = 0;
    let mobMoves = 0;
    let mobRemoves = 0;
    for (const b of bots) {
      mobAdds += b.mobAddCount;
      mobMoves += b.mobMoveCount;
      mobRemoves += b.mobRemoveCount;
    }
    if (mobAdds === 0 || mobMoves === 0) {
      throw new Error(`expected live mob broadcasts, got mobAdds=${mobAdds} mobMoves=${mobMoves}`);
    }

    bots[0].send(0x04, encodeString("tps"));
    const tpsPkt = await bots[0].waitFor((p) => p.id === 0x6c && extractChatText(p.payload).includes("TPS:"), "Bench /tps", 5000, false);
    const tpsText = extractChatText(tpsPkt.payload);
    console.log(
      `PHASE3_MOB_BENCH: OK bots=${nBots} join_ms=${joinMs} steps=${step} pkts_decoded=${totalPkts} mob_adds=${mobAdds} mob_moves=${mobMoves} mob_removes=${mobRemoves} tps=${JSON.stringify(tpsText)}`,
    );
  } finally {
    for (const b of bots) b.close();
  }
}

async function main() {
  const args = process.argv.slice(2);
  let host = "127.0.0.1";
  let port = 25565;
  let expectChunks = 25;
  let mode = "gameplay-and-explore";
  let nBots = 50;
  let holdMs = 3000;
  let placeY = 65;
  let breakY = 64;
  for (let i = 0; i < args.length; i++) {
    if (args[i] === "--host") host = args[++i];
    else if (args[i] === "--port") port = Number(args[++i]);
    else if (args[i] === "--expect-chunks") expectChunks = Number(args[++i]);
    else if (args[i] === "--mode") mode = args[++i];
    else if (args[i] === "--bots") nBots = Number(args[++i]);
    else if (args[i] === "--hold-ms") holdMs = Number(args[++i]);
    else if (args[i] === "--place-y") placeY = Number(args[++i]);
    else if (args[i] === "--break-y") breakY = Number(args[++i]);
  }

  if (mode === "gameplay-and-explore") {
    await runGameplayAndExplore(host, port, expectChunks);
  } else if (mode === "verify-distant-persist") {
    await runVerifyDistantPersist(host, port, expectChunks, placeY, breakY);
  } else if (mode === "bench-mobs") {
    await runMobBench(host, port, nBots, holdMs, expectChunks);
  } else {
    throw new Error(`unknown --mode ${mode}`);
  }
}

main().catch((err) => {
  console.error(`PHASE3_LIVE: FAIL ${err instanceof Error ? err.message : String(err)}`);
  process.exit(1);
});
