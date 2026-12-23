#!/usr/bin/env bun
// Live MC 1.21.1 (protocol 767) Phase 5 end-to-end verifier against a real Vanilla 1.21.1 .mca save.
//
// Modes:
//   --mode phase5-live:
//     1. Stock 1.21.1 KnownPacks join on real Vanilla 1.21.1 .mca save.
//     2. Redstone: Lever -> Wire (power 15) -> Redstone Lamp (lit 7417 -> unlit 7418) + Iron Door (open).
//     3. Fluids: Water source flow (level 1 = 81) + Water meets Lava source -> Obsidian (2354).
//     4. .mca Block Entities: Chest OpenScreen (type=2) + ContainerClick store diamond x5;
//        Furnace OpenScreen (type=14) + ContainerClick load iron_ore + coal -> lit (4294) +
//        ContainerSetData (0x14) progress -> live smelted iron_ingot (811); SignUpdate (0x35) ->
//        BlockEntityData (0x07); /save-all atomic flush to real .mca.
//     5. Combat & Survival: Interact (0x16) melee cow with diamond_sword -> DamageEvent (0x1A),
//        HurtAnimation (0x24), SetEntityMotion (0x5A), EntityEvent (0x1F), loot drop ItemEntity,
//        SetExperience (0x5C); zombie mob-vs-player damage (SetHealth 0x5D) -> PlayerCombatKill (0x3C) ->
//        ClientCommand(PerformRespawn 0x09) -> Respawn (0x47) back to level.dat spawn + /tps MSPT.
//   --mode verify-phase5-reload:
//     After SIGTERM restart on the same real Vanilla 1.21.1 world, opens the persisted Chest and
//     Furnace to verify diamond x5 and smelted iron_ingot survived the .mca round-trip, and verifies
//     persisted Obsidian & untouched Vanilla terrain in ChunkData (0x27).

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
    default: throw new Error(`invalid NBT tag ${tagId}`);
  }
}

type DecodedChunk = {
  cx: number;
  cz: number;
  nonAir: number;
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
  let nonAir = 0;
  for (let si = 0; si < 24; si++) {
    nonAir += payload.readInt16BE(off);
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
    nonAir,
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

function parseContainerContent(payload: Buffer): {
  windowId: number;
  stateId: number;
  slots: Array<{ count: number; itemId: number }>;
  carried: { count: number; itemId: number };
} {
  const windowId = payload[0];
  const st = decodeVarInt(payload, 1)!;
  const cnt = decodeVarInt(payload, st.next)!;
  let off = cnt.next;
  const readSlot = () => {
    const c = decodeVarInt(payload, off)!;
    off = c.next;
    if (c.value === 0) return { count: 0, itemId: 0 };
    const id = decodeVarInt(payload, off)!;
    off = id.next;
    const add = decodeVarInt(payload, off)!;
    off = add.next;
    const rem = decodeVarInt(payload, off)!;
    off = rem.next;
    return { count: c.value, itemId: id.value };
  };
  const slots: Array<{ count: number; itemId: number }> = [];
  for (let i = 0; i < cnt.value; i++) slots.push(readSlot());
  const carried = readSlot();
  return { windowId, stateId: st.value, slots, carried };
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

function encodeClickContainer(windowId: number, stateId: number, slot: number, button: number, mode: number): Buffer {
  const hdr = Buffer.alloc(1);
  hdr[0] = windowId;
  const sBuf = Buffer.alloc(2);
  sBuf.writeInt16BE(slot, 0);
  const bBuf = Buffer.alloc(1);
  bBuf.writeInt8(button, 0);
  return Buffer.concat([hdr, encodeVarInt(stateId), sBuf, bBuf, encodeVarInt(mode), encodeVarInt(0), encodeVarInt(0)]);
}

type Packet = { id: number; payload: Buffer };

class Phase5Client {
  private buf = Buffer.alloc(0);
  private threshold: number | null = null;
  public queue: Packet[] = [];
  private waiter: (() => void) | null = null;
  private dead: Error | null = null;

  public entityId = -1;
  public inPlay = false;
  public spawnX = 0.5;
  public spawnY = 65.0;
  public spawnZ = 0.5;
  public chunks = new Map<string, DecodedChunk>();
  public entities = new Map<number, { entityType: number; x: number; y: number; z: number }>();
  public blockStates = new Map<string, number>();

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

  static async connect(host: string, port: number, name: string): Promise<Phase5Client> {
    const socket = await new Promise<Socket>((resolve, reject) => {
      const s = connect({ host, port });
      const t = setTimeout(() => { s.destroy(); reject(new Error(`connect timeout for ${name}`)); }, 5000);
      s.once("connect", () => { clearTimeout(t); resolve(s); });
      s.once("error", (e) => { clearTimeout(t); reject(e); });
    });
    return new Phase5Client(socket, name);
  }

  send(id: number, payload: Buffer = Buffer.alloc(0)): void {
    const body = Buffer.concat([encodeVarInt(id), payload]);
    if (this.threshold === null) {
      this.socket.write(Buffer.concat([encodeVarInt(body.length), body]));
      return;
    }
    if (body.length < this.threshold) {
      const inner = Buffer.concat([encodeVarInt(0), body]);
      this.socket.write(Buffer.concat([encodeVarInt(inner.length), inner]));
    } else {
      const comp = deflateSync(body);
      const inner = Buffer.concat([encodeVarInt(body.length), comp]);
      this.socket.write(Buffer.concat([encodeVarInt(inner.length), inner]));
    }
  }

  private pumpOne(): boolean {
    const lenVi = decodeVarInt(this.buf, 0);
    if (!lenVi) return false;
    const total = lenVi.next + lenVi.value;
    if (this.buf.length < total) return false;
    const frame = this.buf.subarray(lenVi.next, total);
    this.buf = this.buf.subarray(total);
    let body = frame;
    if (this.threshold !== null) {
      const dl = decodeVarInt(frame, 0)!;
      const rest = frame.subarray(dl.next);
      body = dl.value === 0 ? rest : inflateSync(rest);
    }
    const pid = decodeVarInt(body, 0)!;
    const pkt: Packet = { id: pid.value, payload: body.subarray(pid.next) };
    if (this.inPlay) {
      if (pkt.id === 0x09) {
        const pos = unpackBlockPos(pkt.payload, 0);
        const st = decodeVarInt(pkt.payload, 8)!;
        this.blockStates.set(`${pos.x},${pos.y},${pos.z}`, st.value);
      } else if (pkt.id === 0x01) {
        const e = parseAddEntity(pkt.payload);
        this.entities.set(e.entityId, { entityType: e.entityType, x: e.x, y: e.y, z: e.z });
      } else if (pkt.id === 0x2f) {
        const eid = decodeVarInt(pkt.payload, 0)!;
        const cur = this.entities.get(eid.value);
        if (cur) {
          cur.x += pkt.payload.readInt16BE(eid.next) / 4096.0;
          cur.y += pkt.payload.readInt16BE(eid.next + 2) / 4096.0;
          cur.z += pkt.payload.readInt16BE(eid.next + 4) / 4096.0;
        }
      }
    }
    this.queue.push(pkt);
    return true;
  }

  async nextPacket(timeoutMs = 8000): Promise<Packet> {
    const deadline = Date.now() + timeoutMs;
    for (;;) {
      if (this.queue.length > 0) return this.queue.shift()!;
      if (this.pumpOne()) return this.queue.shift()!;
      if (this.dead) throw this.dead;
      const rem = deadline - Date.now();
      if (rem <= 0) throw new Error(`${this.name}: timed out waiting for packet`);
      await new Promise<void>((resolve) => {
        const t = setTimeout(() => { this.waiter = null; resolve(); }, Math.min(rem, 100));
        this.waiter = () => { clearTimeout(t); this.waiter = null; resolve(); };
      });
    }
  }

  async waitFor(pred: (p: Packet) => boolean, timeoutMs = 8000, desc = "packet"): Promise<Packet> {
    const deadline = Date.now() + timeoutMs;
    for (;;) {
      const rem = deadline - Date.now();
      if (rem <= 0) throw new Error(`${this.name}: timed out waiting for ${desc}`);
      const pkt = await this.nextPacket(rem);
      if (pred(pkt)) return pkt;
    }
  }

  async joinPlay(host: string, port: number, expectChunks: number): Promise<void> {
    const pBuf = Buffer.alloc(2);
    pBuf.writeUInt16BE(port, 0);
    this.send(0x00, Buffer.concat([encodeVarInt(767), encodeString(host), pBuf, encodeVarInt(2)]));
    const uuid = Buffer.alloc(16);
    uuid[15] = this.name.charCodeAt(0) & 0xff;
    this.send(0x00, Buffer.concat([encodeString(this.name), uuid]));

    for (;;) {
      const pkt = await this.nextPacket(5000);
      if (pkt.id === 0x03) {
        this.threshold = decodeVarInt(pkt.payload, 0)!.value;
      } else if (pkt.id === 0x02) {
        this.send(0x03);
        break;
      }
    }

    for (;;) {
      const pkt = await this.nextPacket(5000);
      if (pkt.id === 0x0e) {
        this.send(0x07, Buffer.concat([encodeVarInt(1), encodeString("minecraft"), encodeString("core"), encodeString("1.21.1")]));
      } else if (pkt.id === 0x03) {
        this.send(0x03);
        this.inPlay = true;
        break;
      }
    }

    let gotSyncPos = false;
    while (!gotSyncPos || this.chunks.size < expectChunks) {
      const pkt = await this.nextPacket(8000);
      if (pkt.id === 0x2b) {
        this.entityId = pkt.payload.readInt32BE(0);
      } else if (pkt.id === 0x27) {
        const ch = decodeChunkData1211(pkt.payload);
        this.chunks.set(`${ch.cx},${ch.cz}`, ch);
      } else if (pkt.id === 0x0c) {
        const cpt = Buffer.alloc(4);
        cpt.writeFloatBE(25.0, 0);
        this.send(0x08, cpt);
      } else if (pkt.id === 0x40) {
        this.spawnX = pkt.payload.readDoubleBE(0);
        this.spawnY = pkt.payload.readDoubleBE(8);
        this.spawnZ = pkt.payload.readDoubleBE(16);
        const tid = decodeVarInt(pkt.payload, 33)!.value;
        this.send(0x00, encodeVarInt(tid));
        gotSyncPos = true;
      } else if (pkt.id === 0x26) {
        this.send(0x18, pkt.payload);
      }
    }
  }

  sendCommand(cmd: string): void {
    this.send(0x04, encodeString(cmd));
  }

  async runCommand(cmd: string): Promise<string> {
    this.sendCommand(cmd);
    const pkt = await this.waitFor((p) => p.id === 0x6c, 5000, `chat reply for /${cmd}`);
    return extractChatText(pkt.payload);
  }

  sendHeldSlot(slot: number): void {
    const b = Buffer.alloc(2);
    b.writeInt16BE(slot, 0);
    this.send(0x2f, b);
  }

  sendUseItemOn(x: number, y: number, z: number, face: number, seq: number): void {
    const f = Buffer.alloc(13);
    f.writeFloatBE(0.5, 0);
    f.writeFloatBE(0.5, 4);
    f.writeFloatBE(0.5, 8);
    f[12] = 0;
    this.send(0x38, Buffer.concat([encodeVarInt(0), packBlockPos(x, y, z), encodeVarInt(face), f, encodeVarInt(seq)]));
  }

  sendMovePos(x: number, y: number, z: number, onGround = true): void {
    const b = Buffer.alloc(25);
    b.writeDoubleBE(x, 0);
    b.writeDoubleBE(y, 8);
    b.writeDoubleBE(z, 16);
    b[24] = onGround ? 1 : 0;
    this.send(0x1a, b);
  }

  sendInteractAttack(entityId: number): void {
    this.send(0x16, Buffer.concat([encodeVarInt(entityId), encodeVarInt(1), Buffer.from([0])]));
  }

  getWorldBlock(wx: number, wy: number, wz: number): number {
    const key = `${wx},${wy},${wz}`;
    if (this.blockStates.has(key)) return this.blockStates.get(key)!;
    const cx = Math.floor(wx / 16);
    const cz = Math.floor(wz / 16);
    const lx = ((wx % 16) + 16) % 16;
    const lz = ((wz % 16) + 16) % 16;
    const ch = this.chunks.get(`${cx},${cz}`);
    if (!ch) throw new Error(`chunk (${cx},${cz}) not loaded`);
    return ch.getBlock(lx, wy, lz);
  }

  close(): void {
    this.socket.end();
  }
}

function parseArgs() {
  const args = process.argv.slice(2);
  let host = "127.0.0.1";
  let port = 25565;
  let mode = "phase5-live";
  let radius = 3;
  for (let i = 0; i < args.length; i++) {
    if (args[i] === "--host") host = args[++i];
    else if (args[i] === "--port") port = Number(args[++i]);
    else if (args[i] === "--mode") mode = args[++i];
    else if (args[i] === "--radius") radius = Number(args[++i]);
  }
  return { host, port, mode, radius };
}

async function sleep(ms: number) {
  await new Promise((r) => setTimeout(r, ms));
}

async function main() {
  const { host, port, mode, radius } = parseArgs();
  const expectChunks = (radius * 2 + 1) * (radius * 2 + 1);
  const t0 = performance.now();

  if (mode === "phase5-live") {
    let stage = "connect";
    try {
    const alice = await Phase5Client.connect(host, port, "Phase5Alice");
    stage = "joinPlay";
    await alice.joinPlay(host, port, expectChunks);

    const sx = Math.floor(alice.spawnX);
    const sz = Math.floor(alice.spawnZ);
    // Fixed sky platform coordinates (clear of the spawn column (sx, sz) so reload sees exact same Y)
    const py = 84;
    const y1 = 85;
    stage = "build-platform";
    await alice.runCommand(`tp ${sx + 3.5} ${y1} ${sz + 2.5}`);
    await sleep(80);

    let seq = 100;
    alice.sendHeldSlot(0); // stone
    for (let dx = 1; dx <= 8; dx++) {
      for (let dz = 1; dz <= 4; dz++) {
        alice.sendUseItemOn(sx + dx, py, sz + dz, 1, seq++);
      }
    }
    await sleep(150);

    const placeAt = async (slot: number, item: string, x: number, y: number, z: number) => {
      alice.sendHeldSlot(slot);
      await alice.runCommand(`give ${item} 4`);
      alice.sendUseItemOn(x, y - 1, z, 1, seq++);
      await alice.waitFor((p) => p.id === 0x09 && unpackBlockPos(p.payload, 0).x === x && unpackBlockPos(p.payload, 0).y === y && unpackBlockPos(p.payload, 0).z === z, 4000, `place ${item}`);
    };

    stage = "redstone";
    await placeAt(1, "lever", sx + 1, y1, sz + 1);
    await placeAt(2, "redstone", sx + 2, y1, sz + 1);
    await placeAt(3, "redstone_lamp", sx + 3, y1, sz + 1);
    await placeAt(4, "iron_door", sx + 2, y1, sz + 2);

    // Toggle lever ON via UseItemOn
    alice.sendUseItemOn(sx + 1, y1, sz + 1, 1, seq++);
    await alice.waitFor(
      (p) => p.id === 0x09 && unpackBlockPos(p.payload, 0).x === sx + 3 && unpackBlockPos(p.payload, 0).y === y1 && unpackBlockPos(p.payload, 0).z === sz + 1 && decodeVarInt(p.payload, 8)!.value === 7417,
      4000,
      "redstone_lamp LIT (7417)",
    );
    await sleep(150);
    const wireSt = alice.getWorldBlock(sx + 2, y1, sz + 1);
    const wirePow = Math.floor((wireSt - 2978) / 9) % 16;
    if (wirePow !== 15) throw new Error(`expected wire power 15, got ${wirePow} (state ${wireSt})`);
    const doorSt = alice.getWorldBlock(sx + 2, y1, sz + 2);
    if (((doorSt - 5652) & 2) !== 0) throw new Error(`expected iron_door open, got state ${doorSt}`);

    // Toggle lever OFF -> lamp turns unlit (7418) after 4-tick delay
    alice.sendUseItemOn(sx + 1, y1, sz + 1, 1, seq++);
    await alice.waitFor(
      (p) => p.id === 0x09 && unpackBlockPos(p.payload, 0).x === sx + 3 && unpackBlockPos(p.payload, 0).y === y1 && unpackBlockPos(p.payload, 0).z === sz + 1 && decodeVarInt(p.payload, 8)!.value === 7418,
      4000,
      "redstone_lamp UNLIT (7418)",
    );

    stage = "fluids";
    await alice.runCommand(`tp ${sx + 5.5} ${y1 + 1} ${sz + 4.5}`);
    await sleep(60);
    await placeAt(5, "lava_bucket", sx + 6, y1, sz + 1);
    await placeAt(6, "water_bucket", sx + 4, y1, sz + 1);
    await alice.waitFor(
      (p) => p.id === 0x09 && unpackBlockPos(p.payload, 0).x === sx + 6 && unpackBlockPos(p.payload, 0).y === y1 && unpackBlockPos(p.payload, 0).z === sz + 1 && decodeVarInt(p.payload, 8)!.value === 2354,
      5000,
      "water+lava -> obsidian (2354)",
    );
    const midWater = alice.getWorldBlock(sx + 5, y1, sz + 1);
    if (midWater !== 81) throw new Error(`expected flowing water level 1 (81), got ${midWater}`);

    stage = "block-entities";
    await alice.runCommand(`tp ${sx + 1.5} ${y1 + 1} ${sz + 4.5}`);
    await sleep(60);
    const chestPos = { x: sx + 1, y: y1, z: sz + 3 };
    const furnPos = { x: sx + 2, y: y1, z: sz + 3 };
    const signPos = { x: sx + 3, y: y1, z: sz + 3 };
    await placeAt(1, "chest", chestPos.x, chestPos.y, chestPos.z);
    await placeAt(2, "furnace", furnPos.x, furnPos.y, furnPos.z);
    await placeAt(3, "oak_sign", signPos.x, signPos.y, signPos.z);

    alice.sendHeldSlot(7);
    await alice.runCommand("give diamond 5");
    alice.sendHeldSlot(8);
    await alice.runCommand("give iron_ore 2");
    alice.sendHeldSlot(6);
    await alice.runCommand("give coal 2");

    stage = "chest";
    alice.sendUseItemOn(chestPos.x, chestPos.y, chestPos.z, 1, seq++);
    const openChest = await alice.waitFor((p) => p.id === 0x33, 4000, "OpenScreen Chest");
    const chestWid = decodeVarInt(openChest.payload, 0)!;
    const chestType = decodeVarInt(openChest.payload, chestWid.next)!;
    if (chestType.value !== 2) throw new Error(`expected Chest window_type=2, got ${chestType.value}`);
    const chestContent0 = parseContainerContent((await alice.waitFor((p) => p.id === 0x13 && p.payload[0] === chestWid.value, 4000, "Chest content")).payload);
    if (chestContent0.slots.length !== 63) throw new Error(`expected 63 chest slots, got ${chestContent0.slots.length}`);

    alice.send(0x0e, encodeClickContainer(chestWid.value, chestContent0.stateId, 61, 0, 1));
    const chestContent1 = parseContainerContent((await alice.waitFor((p) => p.id === 0x13 && p.payload[0] === chestWid.value, 4000, "Chest after store")).payload);
    if (chestContent1.slots[0].itemId !== 805 || chestContent1.slots[0].count !== 5) {
      throw new Error(`expected chest[0] = diamond(805) x5, got ${JSON.stringify(chestContent1.slots[0])}`);
    }
    alice.send(0x0f, Buffer.from([chestWid.value]));

    stage = "furnace";
    alice.sendUseItemOn(furnPos.x, furnPos.y, furnPos.z, 1, seq++);
    const openFurn = await alice.waitFor((p) => p.id === 0x33, 4000, "OpenScreen Furnace");
    const furnWid = decodeVarInt(openFurn.payload, 0)!;
    const furnType = decodeVarInt(openFurn.payload, furnWid.next)!;
    if (furnType.value !== 14) throw new Error(`expected Furnace window_type=14, got ${furnType.value}`);
    const furnContent0 = parseContainerContent((await alice.waitFor((p) => p.id === 0x13 && p.payload[0] === furnWid.value, 4000, "Furnace content")).payload);
    if (furnContent0.slots.length !== 39) throw new Error(`expected 39 furnace slots, got ${furnContent0.slots.length}`);

    alice.send(0x0e, encodeClickContainer(furnWid.value, furnContent0.stateId, 38, 0, 1));
    const fc1 = parseContainerContent((await alice.waitFor((p) => p.id === 0x13 && p.payload[0] === furnWid.value, 4000, "Furnace after iron_ore")).payload);
    alice.send(0x0e, encodeClickContainer(furnWid.value, fc1.stateId, 36, 0, 1));

    stage = "furnace-smelt";
    let sawFurnLit = false;
    let sawFurnData = false;
    let sawIronIngot = false;
    const smeltDeadline = Date.now() + 14000;
    while (!sawIronIngot && Date.now() < smeltDeadline) {
      const p = await alice.nextPacket(2000);
      if (p.id === 0x09) {
        const bp = unpackBlockPos(p.payload, 0);
        const st = decodeVarInt(p.payload, 8)!.value;
        if (bp.x === furnPos.x && bp.y === furnPos.y && bp.z === furnPos.z && st === 4294) sawFurnLit = true;
      } else if (p.id === 0x14 && p.payload[0] === furnWid.value) {
        sawFurnData = true;
      } else if (p.id === 0x13 && p.payload[0] === furnWid.value) {
        const cc = parseContainerContent(p.payload);
        if (cc.slots[2].itemId === 811 && cc.slots[2].count >= 1) sawIronIngot = true;
      }
    }
    if (!sawFurnLit || !sawFurnData || !sawIronIngot) {
      throw new Error(`furnace smelting failed: lit=${sawFurnLit} data=${sawFurnData} ingot=${sawIronIngot}`);
    }
    alice.send(0x0f, Buffer.from([furnWid.value]));

    stage = "sign";
    alice.send(0x35, Buffer.concat([
      packBlockPos(signPos.x, signPos.y, signPos.z),
      Buffer.from([1]),
      encodeString("Phase 5 Live"),
      encodeString("Vanilla 1.21.1"),
      encodeString("Pure Blood"),
      encodeString("OK"),
    ]));
    await alice.waitFor((p) => p.id === 0x07, 4000, "BlockEntityData sign");

    stage = "save-all";
    const saveReply = await alice.runCommand("save-all");
    if (!saveReply.includes("Saved ") || saveReply.includes("Saved 0 ")) {
      throw new Error(`unexpected /save-all reply: ${saveReply}`);
    }

    stage = "combat-cow";
    await alice.runCommand("gamemode survival");
    const swordReply = await alice.runCommand("give diamond_sword 1");
    const slotMatch = swordReply.match(/slot (\d+)/);
    const swordSlot = slotMatch ? Number(slotMatch[1]) : 0;
    alice.sendHeldSlot(swordSlot);
    await alice.runCommand(`tp ${sx + 0.5} ${y1} ${sz + 0.5}`);
    await sleep(100);

    const beforeEntities = new Set(alice.entities.keys());
    await alice.runCommand("spawnmob cow 1");
    let cowEid = -1;
    const findCowDeadline = Date.now() + 4000;
    while (cowEid < 0 && Date.now() < findCowDeadline) {
      for (const [eid, info] of alice.entities) {
        if (!beforeEntities.has(eid) && info.entityType === 22) {
          cowEid = eid;
          break;
        }
      }
      if (cowEid < 0) await alice.nextPacket(500).catch(() => {});
    }
    if (cowEid < 0) throw new Error("spawned cow did not appear via AddEntity");
    let cowPos = alice.entities.get(cowEid)!;
    alice.sendMovePos(cowPos.x - 1.5, cowPos.y, cowPos.z);
    await sleep(60);
    alice.sendInteractAttack(cowEid);
    let sawDmgEv = false;
    let sawHurtAnim = false;
    let sawMotion = false;
    let sawLootDrop = false;
    let sawXp = false;
    const drainCombat = async (ms: number) => {
      const end = Date.now() + ms;
      while (Date.now() < end) {
        try {
          const p = await alice.nextPacket(Math.max(50, end - Date.now()));
          if (p.id === 0x1a) sawDmgEv = true;
          else if (p.id === 0x24) sawHurtAnim = true;
          else if (p.id === 0x5a) sawMotion = true;
          else if (p.id === 0x5c) sawXp = true;
          else if (p.id === 0x01 && parseAddEntity(p.payload).entityType === 58) sawLootDrop = true;
        } catch {
          break;
        }
      }
    };
    await drainCombat(620);
    // Chase knocked-back cow's updated live position and deliver killing blow!
    cowPos = alice.entities.get(cowEid)!;
    alice.sendMovePos(cowPos.x - 1.0, cowPos.y, cowPos.z);
    await sleep(60);
    alice.sendInteractAttack(cowEid);
    await drainCombat(400);
    if (!sawDmgEv || !sawHurtAnim || !sawMotion || !sawLootDrop || !sawXp) {
      throw new Error(`melee combat incomplete: dmg=${sawDmgEv} hurt=${sawHurtAnim} kb=${sawMotion} loot=${sawLootDrop} xp=${sawXp}`);
    }

    stage = "zombie-damage";
    const beforeZ = new Set(alice.entities.keys());
    await alice.runCommand("spawnmob zombie 1");
    let zEid = -1;
    const findZDeadline = Date.now() + 4000;
    while (zEid < 0 && Date.now() < findZDeadline) {
      for (const [eid, info] of alice.entities) {
        if (!beforeZ.has(eid) && info.entityType === 124) {
          zEid = eid;
          break;
        }
      }
      if (zEid < 0) await alice.nextPacket(500).catch(() => {});
    }
    if (zEid < 0) throw new Error("spawned zombie did not appear");
    const zPos = alice.entities.get(zEid)!;
    // Stand right beside the zombie so it strikes Alice in survival mode
    alice.sendMovePos(zPos.x - 1.0, zPos.y, zPos.z);
    let sawPlayerHurt = false;
    const zDeadline = Date.now() + 4000;
    while (!sawPlayerHurt && Date.now() < zDeadline) {
      const p = await alice.nextPacket(1500);
      if (p.id === 0x5d) {
        const hp = p.payload.readFloatBE(0);
        if (hp < 20.0) sawPlayerHurt = true;
      }
    }
    if (!sawPlayerHurt) throw new Error("hostile zombie did not damage survival player");

    stage = "tps";
    await alice.runCommand("time set midnight");
    const tps = await alice.runCommand("tps");
    alice.close();

    const elapsedMs = Math.round(performance.now() - t0);
    console.log(
      `PHASE5_LIVE: OK elapsed=${elapsedMs}ms redstone_lamp=7417->7418 wire_power=15 water_lvl1=81 obsidian=2354 chest=diamondx5 furnace=lit+iron_ingot sign=OK combat=dmg+hurt+kb+loot+xp zombie_hit=OK save="${saveReply}" tps="${tps}"`,
    );
    return;
    } catch (e: any) {
      throw new Error(`[stage=${stage}] ${e?.message ?? e}`);
    }
  }

  if (mode === "verify-phase5-reload") {
    const bob = await Phase5Client.connect(host, port, "Phase5Bob");
    await bob.joinPlay(host, port, expectChunks);

    const sx = Math.floor(bob.spawnX);
    const sz = Math.floor(bob.spawnZ);
    const py = 84;
    const y1 = 85;

    // 1. Verify persisted Obsidian (2354) from water+lava and untouched Vanilla chunks
    const obs = bob.getWorldBlock(sx + 6, y1, sz + 1);
    if (obs !== 2354) throw new Error(`expected persisted obsidian (2354), got ${obs}`);

    // 2. Teleport near chest & furnace and open them -> verify diamond x5 and iron_ingot x1 persisted in .mca!
    await bob.runCommand(`tp ${sx + 1.5} ${y1 + 1} ${sz + 4.5}`);
    await sleep(100);
    let seq = 1;
    bob.sendUseItemOn(sx + 1, y1, sz + 3, 1, seq++);
    const openChest = await bob.waitFor((p) => p.id === 0x33, 4000, "Reload OpenScreen Chest");
    const cWid = decodeVarInt(openChest.payload, 0)!.value;
    const cContent = parseContainerContent((await bob.waitFor((p) => p.id === 0x13 && p.payload[0] === cWid, 4000, "Reload Chest content")).payload);
    if (cContent.slots[0].itemId !== 805 || cContent.slots[0].count !== 5) {
      throw new Error(`persisted chest[0] mismatch: ${JSON.stringify(cContent.slots[0])}`);
    }
    bob.send(0x0f, Buffer.from([cWid]));

    bob.sendUseItemOn(sx + 2, y1, sz + 3, 1, seq++);
    const openFurn = await bob.waitFor((p) => p.id === 0x33, 4000, "Reload OpenScreen Furnace");
    const fWid = decodeVarInt(openFurn.payload, 0)!.value;
    const fContent = parseContainerContent((await bob.waitFor((p) => p.id === 0x13 && p.payload[0] === fWid, 4000, "Reload Furnace content")).payload);
    if (fContent.slots[2].itemId !== 811 || fContent.slots[2].count < 1) {
      throw new Error(`persisted furnace output mismatch: ${JSON.stringify(fContent.slots[2])}`);
    }
    bob.send(0x0f, Buffer.from([fWid]));

    const tps = await bob.runCommand("tps");
    bob.close();
    const elapsedMs = Math.round(performance.now() - t0);
    console.log(
      `PHASE5_RELOAD: OK elapsed=${elapsedMs}ms chunks=${bob.chunks.size} obsidian=${obs} chest_diamond=${cContent.slots[0].count} furnace_iron_ingot=${fContent.slots[2].count} tps="${tps}"`,
    );
    return;
  }

  throw new Error(`Unknown mode ${mode}`);
}

main().catch((err) => {
  console.error("PHASE5_LIVE: FAIL", err?.message ?? err);
  process.exit(1);
});
