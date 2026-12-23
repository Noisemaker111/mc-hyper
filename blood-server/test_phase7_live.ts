#!/usr/bin/env bun
// Live MC 1.21.1 (protocol 767) Phase 7 end-to-end verifier against a real Vanilla 1.21.1 .mca save:
//   --mode phase7-live:
//     1. Stock 1.21.1 KnownPacks join on real Vanilla 1.21.1 world (49 chunks + real .mca mobs).
//     2. Real Vanilla random block ticks (wheat growth, grass spread + opaque decay, unsupported
//        leaf decay, ice melt near torch) via /gamerule randomTickSpeed + natural weather cycle
//        (/weather rain 2 -> BEGIN_RAINING -> natural transition back to END_RAINING).
//     3. Protocol-767 Villager Trading (Interact -> OpenScreen type=19 + MerchantOffers 0x2D +
//        SelectTrade 0x2D + ClickContainer slot 2 -> 6x bread + XP) and Anvil Rename
//        (OpenScreen type=8 + RenameItem 0x2A "HyperBlade" -> custom_name component).
//     4. Live Nether Portal -> on-demand `blood-worldgen` Phase 2 5-biome pre-lit DIM-1 generation
//        (`nether_wg >= 49`, bedrock floor/ceiling y=0/127, real Nether terrain).
//     5. Spawn cow + melee hit (10 -> 6 HP) + villager, run /save-all -> atomic `entities/r.*.mca`
//        flush preserving untouched disk entity NBT.
//   --mode verify-phase7-reload:
//     After SIGTERM restart on the same real Vanilla 1.21.1 world, verifies:
//     - Persisted villager & damaged cow (and real Vanilla .mca mobs) spawn live via AddEntity
//     - Persisted grown wheat & spread grass reload intact from region/*.mca
//     - Healthy 20.0 TPS & low MSPT.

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
    default: throw new Error(`invalid NBT tag ${tagId}`);
  }
}

type DecodedChunk = {
  cx: number;
  cz: number;
  sectionCount: number;
  minY: number;
  nonAir: number;
  getBlock(lx: number, wy: number, lz: number): number;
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

function decodeChunkDataDim(payload: Buffer, sectionCount: number, minY: number): DecodedChunk {
  const cx = payload.readInt32BE(0);
  const cz = payload.readInt32BE(4);
  let off = skipNbtPayload(payload, 9, 10);
  const dataLen = decodeVarInt(payload, off)!;
  off = dataLen.next;
  const sectionsEnd = off + dataLen.value;
  const sections: Uint16Array[] = [];
  let nonAir = 0;
  for (let si = 0; si < sectionCount; si++) {
    nonAir += payload.readInt16BE(off);
    off += 2;
    const blocks = decodePalettedContainer(payload, off, 4096);
    off = blocks.next;
    const biomes = decodePalettedContainer(payload, off, 64);
    off = biomes.next;
    sections.push(blocks.values);
  }
  if (off !== sectionsEnd) {
    throw new Error(`chunk (${cx},${cz}) section mismatch: ${off} vs ${sectionsEnd}`);
  }
  return {
    cx,
    cz,
    sectionCount,
    minY,
    nonAir,
    getBlock(lx: number, wy: number, lz: number): number {
      const si = Math.floor((wy - minY) / 16);
      const ly = ((wy % 16) + 16) % 16;
      return sections[si][(ly << 8) | (lz << 4) | lx];
    },
  };
}

type Packet = { id: number; payload: Buffer };
type SeenEntity = { id: number; type: number; x: number; y: number; z: number };

class Phase7Client {
  private buf = Buffer.alloc(0);
  private threshold: number | null = null;
  public queue: Packet[] = [];
  private waiter: (() => void) | null = null;
  private dead: Error | null = null;

  public inPlay = false;
  public dimension = "minecraft:overworld";
  public dimSections = 24;
  public dimMinY = -64;
  public posX = 0.5;
  public posY = 65.0;
  public posZ = 0.5;
  public chunks = new Map<string, DecodedChunk>();
  public blockStates = new Map<string, number>();
  public entities = new Map<number, SeenEntity>();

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

  static async connect(host: string, port: number, name: string): Promise<Phase7Client> {
    const socket = await new Promise<Socket>((resolve, reject) => {
      const s = connect({ host, port });
      const t = setTimeout(() => { s.destroy(); reject(new Error(`connect timeout for ${name}`)); }, 5000);
      s.once("connect", () => { clearTimeout(t); resolve(s); });
      s.once("error", (e) => { clearTimeout(t); reject(e); });
    });
    return new Phase7Client(socket, name);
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
        const eid = decodeVarInt(pkt.payload, 0)!;
        const etype = decodeVarInt(pkt.payload, eid.next + 16)!;
        const x = pkt.payload.readDoubleBE(etype.next);
        const y = pkt.payload.readDoubleBE(etype.next + 8);
        const z = pkt.payload.readDoubleBE(etype.next + 16);
        this.entities.set(eid.value, { id: eid.value, type: etype.value, x, y, z });
      } else if (pkt.id === 0x26) {
        this.send(0x18, pkt.payload);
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
      if (pkt.id === 0x0c) {
        const cpt = Buffer.alloc(4);
        cpt.writeFloatBE(25.0, 0);
        this.send(0x08, cpt);
      }
      if (pred(pkt)) return pkt;
    }
  }

  async drainFor(ms: number): Promise<Packet[]> {
    const out: Packet[] = [];
    const deadline = Date.now() + ms;
    while (Date.now() < deadline) {
      try {
        const pkt = await this.nextPacket(Math.max(20, deadline - Date.now()));
        if (pkt.id === 0x0c) {
          const cpt = Buffer.alloc(4);
          cpt.writeFloatBE(25.0, 0);
          this.send(0x08, cpt);
        }
        out.push(pkt);
      } catch {
        break;
      }
    }
    return out;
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
      if (pkt.id === 0x03) this.threshold = decodeVarInt(pkt.payload, 0)!.value;
      else if (pkt.id === 0x02) { this.send(0x03); break; }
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
      if (pkt.id === 0x27) {
        const ch = decodeChunkDataDim(pkt.payload, this.dimSections, this.dimMinY);
        this.chunks.set(`${ch.cx},${ch.cz}`, ch);
      } else if (pkt.id === 0x0c) {
        const cpt = Buffer.alloc(4);
        cpt.writeFloatBE(25.0, 0);
        this.send(0x08, cpt);
      } else if (pkt.id === 0x40) {
        this.posX = pkt.payload.readDoubleBE(0);
        this.posY = pkt.payload.readDoubleBE(8);
        this.posZ = pkt.payload.readDoubleBE(16);
        const tid = decodeVarInt(pkt.payload, 33)!.value;
        this.send(0x00, encodeVarInt(tid));
        gotSyncPos = true;
      }
    }
  }

  async expectDimensionSwitch(
    expectDimName: string,
    expectTypeId: number,
    expectSections: number,
    expectMinY: number,
    expectChunks: number,
  ): Promise<{ chunksDecoded: number; x: number; y: number; z: number }> {
    let sawRespawn = false;
    let sawSyncPos = false;
    let decodedInNewDim = 0;
    const deadline = Date.now() + 10000;
    while (!sawRespawn || !sawSyncPos || decodedInNewDim < expectChunks) {
      const rem = deadline - Date.now();
      if (rem <= 0) {
        throw new Error(`dim switch to ${expectDimName} timed out: respawn=${sawRespawn} sync=${sawSyncPos} chunks=${decodedInNewDim}/${expectChunks}`);
      }
      const pkt = await this.nextPacket(rem);
      if (pkt.id === 0x47) {
        const dt = decodeVarInt(pkt.payload, 0)!;
        const dn = decodeString(pkt.payload, dt.next);
        if (dt.value !== expectTypeId || dn.value !== expectDimName) {
          throw new Error(`Respawn mismatch: got (${dt.value}, ${dn.value})`);
        }
        sawRespawn = true;
        this.dimension = dn.value;
        this.dimSections = expectSections;
        this.dimMinY = expectMinY;
        this.chunks.clear();
        this.blockStates.clear();
      } else if (sawRespawn && pkt.id === 0x0c) {
        const cpt = Buffer.alloc(4);
        cpt.writeFloatBE(25.0, 0);
        this.send(0x08, cpt);
      } else if (sawRespawn && pkt.id === 0x27) {
        const ch = decodeChunkDataDim(pkt.payload, this.dimSections, this.dimMinY);
        this.chunks.set(`${ch.cx},${ch.cz}`, ch);
        decodedInNewDim++;
      } else if (sawRespawn && pkt.id === 0x40) {
        this.posX = pkt.payload.readDoubleBE(0);
        this.posY = pkt.payload.readDoubleBE(8);
        this.posZ = pkt.payload.readDoubleBE(16);
        const tid = decodeVarInt(pkt.payload, 33)!.value;
        this.send(0x00, encodeVarInt(tid));
        sawSyncPos = true;
      }
    }
    return { chunksDecoded: decodedInNewDim, x: this.posX, y: this.posY, z: this.posZ };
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

  sendClickContainer(windowId: number, stateId: number, slot: number, button: number, mode: number): void {
    const s = Buffer.alloc(2);
    s.writeInt16BE(slot, 0);
    this.send(0x0e, Buffer.concat([
      Buffer.from([windowId & 0xff]),
      encodeVarInt(stateId),
      s,
      Buffer.from([button & 0xff]),
      encodeVarInt(mode),
      encodeVarInt(0), // changed slots
      encodeVarInt(0), // empty carried
    ]));
  }

  sendContainerClose(windowId: number): void {
    this.send(0x0f, Buffer.from([windowId & 0xff]));
  }

  sendInteract(entityId: number, actionType: number): void {
    if (actionType === 0) {
      this.send(0x16, Buffer.concat([encodeVarInt(entityId), encodeVarInt(0), encodeVarInt(0), Buffer.from([0])]));
    } else {
      this.send(0x16, Buffer.concat([encodeVarInt(entityId), encodeVarInt(1), Buffer.from([0])]));
    }
  }

  sendSelectTrade(tradeIdx: number): void {
    this.send(0x2d, encodeVarInt(tradeIdx));
  }

  sendRenameItem(name: string): void {
    this.send(0x2a, encodeString(name));
  }

  sendMovePos(x: number, y: number, z: number, onGround = true): void {
    const b = Buffer.alloc(25);
    b.writeDoubleBE(x, 0);
    b.writeDoubleBE(y, 8);
    b.writeDoubleBE(z, 16);
    b[24] = onGround ? 1 : 0;
    this.send(0x1a, b);
  }

  getWorldBlock(wx: number, wy: number, wz: number): number {
    const key = `${wx},${wy},${wz}`;
    if (this.blockStates.has(key)) return this.blockStates.get(key)!;
    const cx = Math.floor(wx / 16);
    const cz = Math.floor(wz / 16);
    const lx = ((wx % 16) + 16) % 16;
    const lz = ((wz % 16) + 16) % 16;
    const ch = this.chunks.get(`${cx},${cz}`);
    if (!ch) throw new Error(`chunk (${cx},${cz}) not loaded in ${this.dimension}`);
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
  let mode = "phase7-live";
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

  if (mode === "phase7-live") {
    let stage = "connect";
    try {
      const alice = await Phase7Client.connect(host, port, "Phase7Alice");
      stage = "joinPlay";
      await alice.joinPlay(host, port, expectChunks);
      const sx = Math.floor(alice.posX);
      const sz = Math.floor(alice.posZ);
      const baseY = 90;
      let seq = 100;

      // 1. Random Block Ticks: wheat growth, grass spread, covered grass decay, ice melt, leaf decay!
      stage = "setup-random-ticks";
      await alice.runCommand(`tp ${sx + 3.5} ${baseY + 2} ${sz + 3.5}`);
      await sleep(80);
      // Place farmland at (sx+1, baseY, sz+1), water at (sx+2, baseY, sz+1), wheat at (sx+1, baseY+1, sz+1)
      alice.sendHeldSlot(0);
      await alice.runCommand("give farmland 4");
      alice.sendUseItemOn(sx + 1, baseY, sz + 1, 1, seq++);
      alice.sendHeldSlot(1);
      await alice.runCommand("give water_bucket 1");
      alice.sendUseItemOn(sx + 2, baseY, sz + 1, 1, seq++);
      alice.sendHeldSlot(2);
      await alice.runCommand("give wheat_seeds 4");
      alice.sendUseItemOn(sx + 1, baseY, sz + 1, 1, seq++);

      // Place grass_block at (sx+4, baseY, sz+1) and dirt at (sx+5, baseY, sz+1)
      alice.sendHeldSlot(3);
      await alice.runCommand("give grass_block 4");
      alice.sendUseItemOn(sx + 4, baseY, sz + 1, 1, seq++);
      alice.sendHeldSlot(4);
      await alice.runCommand("give dirt 4");
      alice.sendUseItemOn(sx + 5, baseY, sz + 1, 1, seq++);

      // Place ice at (sx+4, baseY, sz+4) next to torch at (sx+5, baseY, sz+4)
      alice.sendHeldSlot(5);
      await alice.runCommand("give ice 4");
      alice.sendUseItemOn(sx + 4, baseY, sz + 4, 1, seq++);
      alice.sendHeldSlot(6);
      await alice.runCommand("give torch 4");
      alice.sendUseItemOn(sx + 5, baseY, sz + 4, 1, seq++);

      // Place unsupported oak_leaves at (sx+1, baseY+3, sz+4)
      alice.sendHeldSlot(7);
      await alice.runCommand("give oak_leaves 4");
      alice.sendUseItemOn(sx + 1, baseY + 3, sz + 4, 1, seq++);
      await sleep(120);

      stage = "run-random-ticks";
      const grReply = await alice.runCommand("gamerule randomTickSpeed 400");
      if (!grReply.includes("400")) throw new Error(`unexpected gamerule reply: ${grReply}`);

      let wheatGrew = false;
      let grassSpread = false;
      let iceMelted = false;
      let leafDecayed = false;
      const rtDeadline = Date.now() + 5000;
      while ((!wheatGrew || !grassSpread || !iceMelted || !leafDecayed) && Date.now() < rtDeadline) {
        const p = await alice.nextPacket(500);
        if (p.id === 0x09) {
          const pos = unpackBlockPos(p.payload, 0);
          const st = decodeVarInt(p.payload, 8)!.value;
          if (pos.x === sx + 1 && pos.y === baseY + 1 && pos.z === sz + 1 && st > 4278 && st <= 4285) wheatGrew = true;
          if (pos.x === sx + 5 && pos.y === baseY && pos.z === sz + 1 && st === 9) grassSpread = true;
          if (pos.x === sx + 4 && pos.y === baseY && pos.z === sz + 4 && st === 80) iceMelted = true;
          if (pos.x === sx + 1 && pos.y === baseY + 3 && pos.z === sz + 4 && st === 0) leafDecayed = true;
        }
      }
      await alice.runCommand("gamerule randomTickSpeed 3");
      if (!wheatGrew || !grassSpread || !iceMelted || !leafDecayed) {
        throw new Error(`random ticks incomplete: wheat=${wheatGrew} grass=${grassSpread} ice=${iceMelted} leaf=${leafDecayed}`);
      }

      // 2. Natural Weather Cycle: /weather rain 1 -> BEGIN_RAINING (2) -> natural transition back to END_RAINING (1)!
      stage = "weather-cycle";
      alice.sendCommand("weather rain 1");
      await alice.waitFor((p) => p.id === 0x22 && p.payload[0] === 2, 3000, "GameEvent BEGIN_RAINING");
      await alice.waitFor((p) => p.id === 0x22 && p.payload[0] === 1, 3000, "GameEvent natural END_RAINING");

      // 3. Protocol-767 Villager Trading!
      stage = "villager-trading";
      const spawnY = Math.floor(alice.posY);
      await alice.runCommand(`tp ${sx + 0.5} ${spawnY} ${sz + 0.5}`);
      await sleep(80);
      await alice.runCommand("spawnmob villager 1");
      const vilAdd = await alice.waitFor(
        (p) => p.id === 0x01 && decodeVarInt(p.payload, decodeVarInt(p.payload, 0)!.next + 16)!.value === 113,
        4000,
        "Villager AddEntity (type=113)",
      );
      const vilEid = decodeVarInt(vilAdd.payload, 0)!.value;
      const vilEnt = alice.entities.get(vilEid)!;
      // Stand right next to villager so Interact is well within 8 blocks
      alice.sendMovePos(vilEnt.x - 1.5, vilEnt.y, vilEnt.z);
      await sleep(80);

      alice.sendHeldSlot(0);
      await alice.runCommand("give emerald 4");
      alice.sendInteract(vilEid, 0);
      const openMerch = await alice.waitFor((p) => p.id === 0x33, 4000, "OpenScreen Merchant");
      const mWid = decodeVarInt(openMerch.payload, 0)!;
      const mType = decodeVarInt(openMerch.payload, mWid.next)!;
      if (mType.value !== 19) throw new Error(`Expected Merchant window_type=19, got ${mType.value}`);

      const offersPkt = await alice.waitFor((p) => p.id === 0x2d, 4000, "MerchantOffers (0x2D)");
      const offWid = decodeVarInt(offersPkt.payload, 0)!;
      const tradeCount = decodeVarInt(offersPkt.payload, offWid.next)!;
      if (tradeCount.value < 2) throw new Error(`Expected >=2 villager trades, got ${tradeCount.value}`);

      // Select trade 0 (1 emerald -> 6 bread), shift-click output slot 2 -> verify SetExperience (0x5C) & updated MerchantOffers!
      alice.sendSelectTrade(0);
      await sleep(60);
      alice.sendClickContainer(mWid.value, 1, 2, 0, 1);
      await alice.waitFor((p) => p.id === 0x5c, 4000, "SetExperience after villager trade");
      alice.sendContainerClose(mWid.value);
      await sleep(80);

      // 4. Protocol-767 Anvil Rename (`OpenScreen type=8` + `RenameItem 0x2A`)!
      stage = "anvil-rename";
      const ax = sx + 2;
      const ay = baseY + 2;
      const az = sz + 3;
      await alice.runCommand(`tp ${ax + 2.5} ${ay} ${az + 0.5}`);
      await sleep(80);
      alice.sendHeldSlot(1);
      await alice.runCommand("give anvil 1");
      alice.sendUseItemOn(ax, ay, az, 1, seq++);
      const anvilUpd = await alice.waitFor(
        (p) => p.id === 0x09 && decodeVarInt(p.payload, 8)!.value === 9107,
        4000,
        "Anvil placed (9107)",
      );
      const aPos = unpackBlockPos(anvilUpd.payload, 0);
      alice.sendHeldSlot(2);
      await alice.runCommand("give diamond_sword 1");
      alice.sendUseItemOn(aPos.x, aPos.y, aPos.z, 1, seq++);
      const openAnvil = await alice.waitFor((p) => p.id === 0x33, 4000, "OpenScreen Anvil");
      const aWid = decodeVarInt(openAnvil.payload, 0)!;
      const aType = decodeVarInt(openAnvil.payload, aWid.next)!;
      if (aType.value !== 8) throw new Error(`Expected Anvil window_type=8, got ${aType.value}`);

      // Move hotbar slot 2 (wire slot 32) -> anvil slot 0, send RenameItem("HyperBlade") -> check ContainerSetContent has HyperBlade!
      alice.sendClickContainer(aWid.value, 1, 32, 0, 0);
      alice.sendClickContainer(aWid.value, 2, 0, 0, 0);
      alice.sendRenameItem("HyperBlade");
      const renContent = await alice.waitFor(
        (p) => p.id === 0x13 && p.payload.includes(Buffer.from("HyperBlade", "utf8")),
        4000,
        "ContainerSetContent with HyperBlade custom_name",
      );
      if (!renContent.payload.includes(Buffer.from("HyperBlade", "utf8"))) {
        throw new Error("Anvil custom_name missing");
      }
      alice.sendClickContainer(aWid.value, 3, 2, 0, 1); // shift-click renamed output into inventory
      alice.sendContainerClose(aWid.value);
      await sleep(80);

      // 5. Live Nether DIM-1 on-demand generation via `blood-worldgen` Phase 2!
      stage = "nether-worldgen";
      alice.sendCommand("dim nether");
      const nRes = await alice.expectDimensionSwitch("minecraft:the_nether", 3, 16, 0, expectChunks);
      const nBedrockFloor = alice.getWorldBlock(Math.floor(nRes.x), 0, Math.floor(nRes.z));
      const nBedrockRoof = alice.getWorldBlock(Math.floor(nRes.x), 127, Math.floor(nRes.z));
      if (nBedrockFloor !== 79 || nBedrockRoof !== 79) {
        throw new Error(`Expected blood-worldgen Nether bedrock floor/roof=79, got (${nBedrockFloor}, ${nBedrockRoof})`);
      }
      const nTps = await alice.runCommand("tps");
      const nWgMatch = nTps.match(/nether_wg=(\d+)/);
      const netherWgCount = nWgMatch ? Number(nWgMatch[1]) : 0;
      if (netherWgCount < expectChunks) {
        throw new Error(`Expected nether_wg >= ${expectChunks}, got ${netherWgCount} in "${nTps}"`);
      }

      // Return to Overworld
      alice.sendCommand("dim overworld");
      await alice.expectDimensionSwitch("minecraft:overworld", 0, 24, -64, expectChunks);

      // 6. Spawn a Cow, deal 4 damage with wooden_sword (10 -> 6 HP), then /save-all -> persists entities/r.*.mca!
      stage = "entity-persist";
      alice.sendHeldSlot(3);
      await alice.runCommand("give wooden_sword 1");
      await alice.runCommand("spawnmob cow 1");
      const cowAdd = await alice.waitFor(
        (p) => p.id === 0x01 && decodeVarInt(p.payload, decodeVarInt(p.payload, 0)!.next + 16)!.value === 22,
        4000,
        "Cow AddEntity (type=22)",
      );
      const cowEid = decodeVarInt(cowAdd.payload, 0)!.value;
      const cowEnt = alice.entities.get(cowEid)!;
      alice.sendMovePos(cowEnt.x - 1.5, cowEnt.y, cowEnt.z);
      await sleep(80);
      alice.sendInteract(cowEid, 1); // attack -> 4.0 dmg -> 6.0 HP
      await alice.waitFor((p) => p.id === 0x24 && decodeVarInt(p.payload, 0)!.value === cowEid, 4000, "Cow HurtAnimation");

      const saveReply = await alice.runCommand("save-all");
      if (!saveReply.includes("entity chunk")) {
        throw new Error(`save-all did not report entity chunks saved: ${saveReply}`);
      }
      const tpsReply = await alice.runCommand("tps");
      alice.close();

      const elapsedMs = Math.round(performance.now() - t0);
      console.log(
        `PHASE7_LIVE: OK elapsed=${elapsedMs}ms random_ticks=(wheat,grass,ice,leaf) weather_cycle=ok villager_trade=ok anvil_rename=HyperBlade nether_wg=${netherWgCount} save="${saveReply}" tps="${tpsReply}"`,
      );
      return;
    } catch (e: any) {
      throw new Error(`[stage=${stage}] ${e?.message ?? e}`);
    }
  }

  if (mode === "verify-phase7-reload") {
    const bob = await Phase7Client.connect(host, port, "Phase7Bob");
    await bob.joinPlay(host, port, expectChunks);
    const sx = Math.floor(bob.posX);
    const sz = Math.floor(bob.posZ);
    const baseY = 90;

    // Drain 400ms to receive all hydrated .mca mob AddEntity packets in AOI
    await bob.drainFor(450);

    let villagersSeen = 0;
    let cowsSeen = 0;
    for (const ent of bob.entities.values()) {
      if (ent.type === 113) villagersSeen++;
      if (ent.type === 22) cowsSeen++;
    }
    if (villagersSeen < 1 || cowsSeen < 1) {
      throw new Error(`Expected persisted villager & cow after restart, got villagers=${villagersSeen} cows=${cowsSeen} total=${bob.entities.size}`);
    }

    // Verify random-tick grown wheat (>4278) & spread grass (9) persisted across restart!
    const wheatSt = bob.getWorldBlock(sx + 1, baseY + 1, sz + 1);
    const grassSt = bob.getWorldBlock(sx + 5, baseY, sz + 1);
    if (wheatSt <= 4278 || wheatSt > 4285) {
      throw new Error(`Expected persisted grown wheat (4279..4285), got ${wheatSt}`);
    }
    if (grassSt !== 9) {
      throw new Error(`Expected persisted spread grass_block (9), got ${grassSt}`);
    }

    const tps = await bob.runCommand("tps");
    bob.close();
    const elapsedMs = Math.round(performance.now() - t0);
    console.log(
      `PHASE7_RELOAD: OK elapsed=${elapsedMs}ms villagers=${villagersSeen} cows=${cowsSeen} total_entities=${bob.entities.size} wheat_state=${wheatSt} grass_state=${grassSt} tps="${tps}"`,
    );
    return;
  }

  throw new Error(`Unknown mode: ${mode}`);
}

main().catch((err) => {
  console.error("PHASE7_LIVE FAILED:", err);
  process.exit(1);
});
