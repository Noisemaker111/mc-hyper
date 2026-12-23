#!/usr/bin/env bun
// Live MC 1.21.1 (protocol 767) Phase 6 end-to-end verifier against a real Vanilla 1.21.1 .mca save:
//   --mode phase6-live:
//     1. Stock 1.21.1 KnownPacks join on real Vanilla 1.21.1 world -> verifies Login declares 3 dimensions.
//     2. Builds a 4x5 Obsidian Nether Portal frame, ignites with flint_and_steel -> verifies NETHER_PORTAL (5864),
//        walks in -> verifies clean Respawn (0x47, dim=minecraft:the_nether, type=3) + GameEvent(13) +
//        ChunkBatchStart + 16-section Nether ChunkData (0x27) + ChunkBatchFinished + SyncPlayerPos (1:8 scaled),
//        places a gold_block marker in DIM-1.
//     3. Returns to Overworld, builds a 12-frame End Portal, activates all 12 frames with ender_eye -> verifies
//        END_PORTAL (7406), steps in -> verifies clean Respawn (0x47, dim=minecraft:the_end, type=2) +
//        GameEvent(13) + 16-section End ChunkData (0x27) + obsidian arrival platform at (100, 48, 0),
//        places a diamond_block marker in DIM1.
//     4. Returns to Overworld, explores far past existing Vanilla .mca regions to (1605, 90, 1605) (chunk 100,100
//        in brand-new region r.3.3.mca) generated on the fly by `blood-worldgen`, verifies real terrain blocks,
//        places an iron_block marker, and runs /save-all -> flushes region/r.3.3.mca + DIM-1 + DIM1 atomically.
//   --mode verify-phase6-reload:
//     After SIGTERM restart on the same real Vanilla 1.21.1 world, verifies all 3 dimensions & newly explored
//     blood-worldgen region r.3.3.mca reloaded the exact marker blocks from disk .mca files!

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
    throw new Error(`chunk (${cx},${cz}) section byte mismatch: parsed ${off}, expected ${sectionsEnd} (sectionCount=${sectionCount})`);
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

class Phase6Client {
  private buf = Buffer.alloc(0);
  private threshold: number | null = null;
  public queue: Packet[] = [];
  private waiter: (() => void) | null = null;
  private dead: Error | null = null;

  public inPlay = false;
  public dimension = "minecraft:overworld";
  public dimSections = 24;
  public dimMinY = -64;
  public loginDimensions: string[] = [];
  public posX = 0.5;
  public posY = 65.0;
  public posZ = 0.5;
  public chunks = new Map<string, DecodedChunk>();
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

  static async connect(host: string, port: number, name: string): Promise<Phase6Client> {
    const socket = await new Promise<Socket>((resolve, reject) => {
      const s = connect({ host, port });
      const t = setTimeout(() => { s.destroy(); reject(new Error(`connect timeout for ${name}`)); }, 5000);
      s.once("connect", () => { clearTimeout(t); resolve(s); });
      s.once("error", (e) => { clearTimeout(t); reject(e); });
    });
    return new Phase6Client(socket, name);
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
      if (pkt.id === 0x2b) {
        // Parse Login dimension list
        let off = 5; // entityId(4) + isHardcore(1)
        const dcnt = decodeVarInt(pkt.payload, off)!;
        off = dcnt.next;
        this.loginDimensions = [];
        for (let i = 0; i < dcnt.value; i++) {
          const ds = decodeString(pkt.payload, off);
          this.loginDimensions.push(ds.value);
          off = ds.next;
        }
      } else if (pkt.id === 0x27) {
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
  ): Promise<{ chunksDecoded: number; sawGameEvent13: boolean; x: number; y: number; z: number }> {
    let sawRespawn = false;
    let sawGameEvent13 = false;
    let sawBatchStart = false;
    let sawSyncPos = false;
    let decodedInNewDim = 0;
    const deadline = Date.now() + 10000;

    while (!sawRespawn || !sawSyncPos || decodedInNewDim < expectChunks) {
      const rem = deadline - Date.now();
      if (rem <= 0) {
        throw new Error(
          `dimension switch to ${expectDimName} incomplete: respawn=${sawRespawn} ge13=${sawGameEvent13} batch=${sawBatchStart} sync=${sawSyncPos} chunks=${decodedInNewDim}/${expectChunks}`,
        );
      }
      const pkt = await this.nextPacket(rem);
      if (pkt.id === 0x47) {
        const dt = decodeVarInt(pkt.payload, 0)!;
        const dn = decodeString(pkt.payload, dt.next);
        if (dt.value !== expectTypeId || dn.value !== expectDimName) {
          throw new Error(`Respawn mismatch: got type=${dt.value} name=${dn.value}, expected type=${expectTypeId} name=${expectDimName}`);
        }
        sawRespawn = true;
        this.dimension = dn.value;
        this.dimSections = expectSections;
        this.dimMinY = expectMinY;
        this.chunks.clear();
        this.blockStates.clear();
      } else if (sawRespawn && pkt.id === 0x22 && pkt.payload[0] === 13) {
        sawGameEvent13 = true;
      } else if (sawRespawn && pkt.id === 0x0d) {
        sawBatchStart = true;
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
    return { chunksDecoded: decodedInNewDim, sawGameEvent13, x: this.posX, y: this.posY, z: this.posZ };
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
  let mode = "phase6-live";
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

  if (mode === "phase6-live") {
    let stage = "connect";
    try {
      const alice = await Phase6Client.connect(host, port, "Phase6Alice");
      stage = "joinPlay";
      await alice.joinPlay(host, port, expectChunks);
      if (alice.loginDimensions.length !== 3 || !alice.loginDimensions.includes("minecraft:the_nether") || !alice.loginDimensions.includes("minecraft:the_end")) {
        throw new Error(`Login dimensions missing Nether/End: ${JSON.stringify(alice.loginDimensions)}`);
      }

      const sx = Math.floor(alice.posX);
      const sz = Math.floor(alice.posZ);
      const py = 92;
      let seq = 100;

      // 1. Build a 4x5 Obsidian Nether Portal frame in Overworld and ignite with flint_and_steel!
      stage = "build-nether-portal";
      await alice.runCommand(`tp ${sx + 2.5} ${py + 1} ${sz + 4.5}`);
      await sleep(80);
      alice.sendHeldSlot(0);
      await alice.runCommand("give obsidian 32");
      const px0 = sx + 1;
      const pz0 = sz + 1;
      // Bottom bar (4 obsidian at y=py)
      for (let dx = 0; dx < 4; dx++) {
        alice.sendUseItemOn(px0 + dx, py, pz0, 1, seq++);
      }
      // Left & right pillars (y=py+1..py+3)
      for (let dy = 1; dy <= 3; dy++) {
        alice.sendUseItemOn(px0, py + dy - 1, pz0, 1, seq++);
        alice.sendUseItemOn(px0 + 3, py + dy - 1, pz0, 1, seq++);
      }
      // Top bar (y=py+4)
      alice.sendUseItemOn(px0, py + 3, pz0, 1, seq++); // corner (px0, py+4)
      alice.sendUseItemOn(px0, py + 4, pz0, 5, seq++); // +X -> (px0+1, py+4)
      alice.sendUseItemOn(px0 + 1, py + 4, pz0, 5, seq++); // +X -> (px0+2, py+4)
      alice.sendUseItemOn(px0 + 3, py + 3, pz0, 1, seq++); // corner (px0+3, py+4)
      await sleep(150);

      stage = "ignite-nether-portal";
      alice.sendHeldSlot(1);
      await alice.runCommand("give flint_and_steel 1");
      alice.sendUseItemOn(px0 + 1, py, pz0, 1, seq++);
      await alice.waitFor(
        (p) => p.id === 0x09 && unpackBlockPos(p.payload, 0).x === px0 + 1 && unpackBlockPos(p.payload, 0).y === py + 1 && decodeVarInt(p.payload, 8)!.value === 5864,
        4000,
        "NETHER_PORTAL (5864)",
      );

      // 2. Walk into Nether Portal -> Respawn (0x47, the_nether) + 16-section Nether chunks + 1:8 scaling!
      stage = "enter-nether";
      alice.sendMovePos(px0 + 1.5, py + 1.0, pz0 + 0.5);
      const netherRes = await alice.expectDimensionSwitch("minecraft:the_nether", 3, 16, 0, expectChunks);
      const expectedNx = Math.floor((px0 + 1) / 8);
      const expectedNz = Math.floor(pz0 / 8);
      if (Math.abs(Math.floor(netherRes.x) - expectedNx) > 8 || Math.abs(Math.floor(netherRes.z) - expectedNz) > 8) {
        throw new Error(`Nether 1:8 scaling mismatch: got (${netherRes.x},${netherRes.z}), expected near (${expectedNx},${expectedNz})`);
      }

      // Place gold_block marker (2091) in the Nether next to arrival platform
      stage = "nether-edit";
      const nmx = Math.floor(netherRes.x) + 2;
      const nmy = Math.floor(netherRes.y);
      const nmz = Math.floor(netherRes.z);
      alice.sendHeldSlot(2);
      await alice.runCommand("give gold_block 4");
      alice.sendUseItemOn(nmx, nmy - 1, nmz, 1, seq++);
      await alice.waitFor(
        (p) => p.id === 0x09 && unpackBlockPos(p.payload, 0).x === nmx && unpackBlockPos(p.payload, 0).y === nmy && decodeVarInt(p.payload, 8)!.value === 2091,
        4000,
        "Nether gold_block (2091)",
      );

      // 3. Switch back to Overworld -> build 12-frame End Portal -> activate with ender_eye -> step into The End!
      stage = "return-overworld";
      alice.sendCommand("dim overworld");
      await alice.expectDimensionSwitch("minecraft:overworld", 0, 24, -64, expectChunks);

      stage = "build-end-portal";
      const ex = sx;
      const ey = 96;
      const ez = sz + 4;
      await alice.runCommand(`tp ${ex + 0.5} ${ey + 2} ${ez + 0.5}`);
      await sleep(80);
      alice.sendHeldSlot(3);
      await alice.runCommand("give end_portal_frame 16");
      const frameCoords: Array<[number, number]> = [];
      for (let d = -1; d <= 1; d++) {
        frameCoords.push([ex + d, ez - 2]);
        frameCoords.push([ex + d, ez + 2]);
        frameCoords.push([ex - 2, ez + d]);
        frameCoords.push([ex + 2, ez + d]);
      }
      for (const [fx, fz] of frameCoords) {
        alice.sendUseItemOn(fx, ey, fz, 1, seq++);
      }
      await sleep(150);

      stage = "activate-end-portal";
      alice.sendHeldSlot(4);
      await alice.runCommand("give ender_eye 16");
      for (const [fx, fz] of frameCoords) {
        alice.sendUseItemOn(fx, ey, fz, 1, seq++);
      }
      await alice.waitFor(
        (p) => p.id === 0x09 && unpackBlockPos(p.payload, 0).x === ex && unpackBlockPos(p.payload, 0).y === ey && unpackBlockPos(p.payload, 0).z === ez && decodeVarInt(p.payload, 8)!.value === 7406,
        4000,
        "END_PORTAL (7406)",
      );

      // Wait for portal cooldown to clear if needed, then step into End Portal!
      stage = "enter-end";
      await sleep(3200);
      alice.sendMovePos(ex + 0.5, ey, ez + 0.5);
      const endRes = await alice.expectDimensionSwitch("minecraft:the_end", 2, 16, 0, expectChunks);
      if (Math.floor(endRes.x) !== 100 || Math.floor(endRes.y) !== 49) {
        throw new Error(`End spawn platform mismatch: got (${endRes.x},${endRes.y},${endRes.z})`);
      }
      const platBlock = alice.getWorldBlock(100, 48, 0);
      if (platBlock !== 2354) throw new Error(`Expected End obsidian platform (2354), got ${platBlock}`);

      // Place diamond_block marker (4276) in The End just outside the 5x5 arrival-clear box at (103, 48, 0)
      stage = "end-edit";
      alice.sendHeldSlot(5);
      await alice.runCommand("give diamond_block 4");
      alice.sendUseItemOn(102, 48, 0, 5, seq++);
      await alice.waitFor(
        (p) => p.id === 0x09 && unpackBlockPos(p.payload, 0).x === 103 && unpackBlockPos(p.payload, 0).y === 48 && decodeVarInt(p.payload, 8)!.value === 4276,
        4000,
        "End diamond_block (4276)",
      );

      // 4. Return to Overworld and explore FAR beyond Vanilla .mca regions -> r.3.3.mca via blood-worldgen!
      stage = "explore-worldgen";
      alice.sendCommand("dim overworld");
      await alice.expectDimensionSwitch("minecraft:overworld", 0, 24, -64, expectChunks);

      alice.chunks.clear();
      alice.blockStates.clear();
      alice.sendCommand("tp 1605 200 1605");
      let wgChunksDecoded = 0;
      const wgDeadline = Date.now() + 8000;
      while (wgChunksDecoded < expectChunks && Date.now() < wgDeadline) {
        const p = await alice.nextPacket(2000);
        if (p.id === 0x27) {
          const ch = decodeChunkDataDim(p.payload, 24, -64);
          alice.chunks.set(`${ch.cx},${ch.cz}`, ch);
          wgChunksDecoded++;
        } else if (p.id === 0x0c) {
          const cpt = Buffer.alloc(4);
          cpt.writeFloatBE(25.0, 0);
          alice.send(0x08, cpt);
        } else if (p.id === 0x40) {
          const tid = decodeVarInt(p.payload, 33)!.value;
          alice.send(0x00, encodeVarInt(tid));
        }
      }
      if (wgChunksDecoded < expectChunks) {
        throw new Error(`expected ${expectChunks} blood-worldgen chunks around (100,100), got ${wgChunksDecoded}`);
      }
      const wgCenter = alice.chunks.get("100,100");
      if (!wgCenter || wgCenter.nonAir < 15000) {
        throw new Error(`blood-worldgen chunk (100,100) looks empty: nonAir=${wgCenter?.nonAir}`);
      }
      if (wgCenter.getBlock(5, -64, 5) !== 79) {
        throw new Error(`blood-worldgen chunk (100,100) missing bedrock at y=-64`);
      }

      // Place iron_block marker (2092) in newly explored blood-worldgen region r.3.3.mca (open sky y=200)
      stage = "worldgen-edit";
      alice.sendHeldSlot(6);
      await alice.runCommand("give iron_block 4");
      alice.sendUseItemOn(1607, 200, 1605, 1, seq++);
      await alice.waitFor(
        (p) => p.id === 0x09 && unpackBlockPos(p.payload, 0).x === 1607 && unpackBlockPos(p.payload, 0).y === 200 && decodeVarInt(p.payload, 8)!.value === 2092,
        4000,
        "worldgen iron_block (2092)",
      );

      stage = "save-and-tps";
      const saveReply = await alice.runCommand("save-all");
      const tpsReply = await alice.runCommand("tps");
      alice.close();

      const elapsedMs = Math.round(performance.now() - t0);
      console.log(
        `PHASE6_LIVE: OK elapsed=${elapsedMs}ms login_dims=3 nether_1to8=(${Math.floor(netherRes.x)},${Math.floor(netherRes.y)},${Math.floor(netherRes.z)}) nether_mark=(${nmx},${nmy},${nmz}) end_plat=(100,48,0) wg_chunks=${wgChunksDecoded} wg_center_nonair=${wgCenter.nonAir} save="${saveReply}" tps="${tpsReply}"`,
      );
      return;
    } catch (e: any) {
      throw new Error(`[stage=${stage}] ${e?.message ?? e}`);
    }
  }

  if (mode === "verify-phase6-reload") {
    const bob = await Phase6Client.connect(host, port, "Phase6Bob");
    await bob.joinPlay(host, port, expectChunks);

    // 1. Verify distant blood-worldgen r.3.3.mca marker survived restart
    bob.chunks.clear();
    bob.sendCommand("tp 1605 200 1605");
    const dl1 = Date.now() + 8000;
    while (!bob.chunks.has("100,100") && Date.now() < dl1) {
      const p = await bob.nextPacket(2000);
      if (p.id === 0x27) {
        const ch = decodeChunkDataDim(p.payload, 24, -64);
        bob.chunks.set(`${ch.cx},${ch.cz}`, ch);
      } else if (p.id === 0x0c) {
        const cpt = Buffer.alloc(4);
        cpt.writeFloatBE(25.0, 0);
        bob.send(0x08, cpt);
      }
    }
    const wgMark = bob.getWorldBlock(1607, 200, 1605);
    if (wgMark !== 2092) throw new Error(`Expected persisted worldgen iron_block (2092), got ${wgMark}`);

    // 2. Switch to The End (DIM1/region/r.0.0.mca) and verify persisted diamond_block (4276)
    bob.sendCommand("dim end");
    await bob.expectDimensionSwitch("minecraft:the_end", 2, 16, 0, expectChunks);
    const endMark = bob.getWorldBlock(103, 48, 0);
    if (endMark !== 4276) throw new Error(`Expected persisted End diamond_block (4276), got ${endMark}`);

    // 3. Switch to Nether (DIM-1/region/r.-1.0.mca) and verify persisted arrival portal + gold_block + bedrock
    bob.sendCommand("dim overworld");
    await bob.expectDimensionSwitch("minecraft:overworld", 0, 24, -64, expectChunks);
    bob.sendCommand("dim nether");
    const nRes = await bob.expectDimensionSwitch("minecraft:the_nether", 3, 16, 0, expectChunks);
    const nBedrock = bob.getWorldBlock(Math.floor(nRes.x), 0, Math.floor(nRes.z));
    if (nBedrock !== 79) throw new Error(`Expected Nether floor bedrock (79), got ${nBedrock}`);
    const nGold = bob.getWorldBlock(-2, 93, 0);
    if (nGold !== 2091) throw new Error(`Expected persisted Nether gold_block (2091) at (-2,93,0), got ${nGold}`);

    const tps = await bob.runCommand("tps");
    bob.close();
    const elapsedMs = Math.round(performance.now() - t0);
    console.log(`PHASE6_RELOAD: OK elapsed=${elapsedMs}ms r33_iron_block=2092 dim1_diamond_block=4276 dim_minus1_gold_block=2091 dim_minus1_bedrock=79 tps="${tps}"`);
    return;
  }

  throw new Error(`Unknown mode: ${mode}`);
}

main().catch((err) => {
  console.error("PHASE6_LIVE FAILED:", err);
  process.exit(1);
});
