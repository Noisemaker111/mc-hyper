#!/usr/bin/env bun
// Live MC 1.21.1 (protocol 767) end-to-end verifier for `mchyper-blood --world <dir>`:
//   - Full 1.21.1 ChunkData (0x27) wire decoder (heightmap NBT + all 24 paletted sections)
//   - `--mode edit-and-save`: Alice joins, breaks (2, 64, 2), places cobblestone at (3, 65, 2),
//     runs /save-all, then places oak_planks at (-4, 65, -4) for SIGTERM flush verification.
//   - `--mode verify-persisted`: Bob joins after server restart and verifies Alice's exact
//     broken & placed blocks directly from the streamed ChunkData (0x27) packets loaded from .mca!
//   - `--mode verify-vanilla`: Connects to a real Vanilla 1.21.1 world booted via --world <dir>
//     and verifies non-empty terrain & diverse Vanilla 1.21.1 block states in r.0.0.mca chunks.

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

function translationKey(payload: Buffer): string {
  const idx = payload.indexOf(Buffer.from("translate", "utf8"));
  if (idx < 0 || idx + 11 > payload.length) return "";
  const len = payload.readUInt16BE(idx + 9);
  return payload.subarray(idx + 11, idx + 11 + len).toString("utf8");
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
    case 7: {
      const n = buf.readInt32BE(off);
      return off + 4 + n;
    }
    case 8: {
      const n = buf.readUInt16BE(off);
      return off + 2 + n;
    }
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
    case 11: {
      const n = buf.readInt32BE(off);
      return off + 4 + n * 4;
    }
    case 12: {
      const n = buf.readInt32BE(off);
      return off + 4 + n * 8;
    }
    default:
      throw new Error(`invalid NBT tag ${tagId}`);
  }
}

type DecodedChunk = {
  cx: number;
  cz: number;
  nonAirTotal: number;
  uniqueStates: Set<number>;
  sections: Uint16Array[]; // 24 sections, Y = -4..=19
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

function decodeChunkData1211(payload: Buffer): DecodedChunk {
  const cx = payload.readInt32BE(0);
  const cz = payload.readInt32BE(4);
  if (payload[8] !== 0x0a) throw new Error(`ChunkData (${cx},${cz}) heightmaps not NBT compound`);
  let off = skipNbtPayload(payload, 9, 10);
  const dataLen = decodeVarInt(payload, off)!;
  off = dataLen.next;
  const secEnd = off + dataLen.value;

  const sections: Uint16Array[] = [];
  let nonAirTotal = 0;
  const uniqueStates = new Set<number>();

  for (let si = 0; si < 24; si++) {
    const nonAir = payload.readInt16BE(off);
    off += 2;
    nonAirTotal += nonAir;
    const blocks = decodePalettedContainer(payload, off, 4096);
    off = blocks.next;
    const biomes = decodePalettedContainer(payload, off, 64);
    off = biomes.next;
    for (let i = 0; i < 4096; i++) uniqueStates.add(blocks.values[i]);
    sections.push(blocks.values);
  }
  if (off !== secEnd) {
    throw new Error(`ChunkData (${cx},${cz}) section byte mismatch: decoded ${off} != ${secEnd}`);
  }

  return {
    cx,
    cz,
    nonAirTotal,
    uniqueStates,
    sections,
    getBlock(lx: number, wy: number, lz: number): number {
      const si = Math.floor((wy + 64) / 16);
      const ly = ((wy % 16) + 16) % 16;
      return sections[si][(ly << 8) | (lz << 4) | lx];
    },
  };
}

type Packet = { id: number; payload: Buffer };

class WorldClient {
  private buf = Buffer.alloc(0);
  private threshold: number | null = null;
  private queue: Packet[] = [];
  private waiter: (() => void) | null = null;
  private dead: Error | null = null;
  public chunks = new Map<string, DecodedChunk>();
  public spawnY = 65;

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

  static async connect(host: string, port: number, name: string): Promise<WorldClient> {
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
    return new WorldClient(socket, name);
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

  async waitFor(pred: (p: Packet) => boolean, desc: string, timeoutMs = 4000): Promise<Packet> {
    for (let i = 0; i < this.queue.length; i++) {
      if (pred(this.queue[i])) return this.queue.splice(i, 1)[0];
    }
    const deadline = Date.now() + timeoutMs;
    for (;;) {
      const rem = deadline - Date.now();
      if (rem <= 0) throw new Error(`${this.name}: timeout waiting for ${desc}`);
      const p = await this.next(rem).catch((e) => {
        throw new Error(`${this.name}: timeout waiting for ${desc} (${e instanceof Error ? e.message : String(e)})`);
      });
      if (p.id === 0x26 && p.payload.length >= 8) this.send(0x18, p.payload.subarray(0, 8));
      if (pred(p)) return p;
      this.queue.push(p);
    }
  }

  async joinPlay(host: string, port: number, uuidByte: number, expectChunks: number): Promise<void> {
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
    while (!(gotLogin && gotBatchEnd && gotPos && gotKa)) {
      const p = await this.next();
      if (p.id === 0x2b) gotLogin = true;
      else if (p.id === 0x27) {
        const dc = decodeChunkData1211(p.payload);
        this.chunks.set(`${dc.cx},${dc.cz}`, dc);
      } else if (p.id === 0x0c) {
        const batchSize = decodeVarInt(p.payload, 0)!.value;
        if (batchSize !== expectChunks) throw new Error(`expected batch ${expectChunks}, got ${batchSize}`);
        const f = Buffer.alloc(4);
        f.writeFloatBE(20.0, 0);
        this.send(0x08, f);
        gotBatchEnd = true;
      } else if (p.id === 0x40) {
        this.spawnY = p.payload.readDoubleBE(8);
        const tid = decodeVarInt(p.payload, 33)!.value;
        this.send(0x00, encodeVarInt(tid));
        gotPos = true;
      } else if (p.id === 0x26) {
        this.send(0x18, p.payload.subarray(0, 8));
        gotKa = true;
      } else {
        this.queue.push(p);
      }
    }
    if (this.chunks.size !== expectChunks) {
      throw new Error(`expected ${expectChunks} chunks, got ${this.chunks.size}`);
    }
  }

  close(): void {
    this.socket.destroy();
  }
}

async function main() {
  const args = process.argv.slice(2);
  let host = "127.0.0.1";
  let port = 25565;
  let expectChunks = 25;
  let mode = "edit-and-save";
  for (let i = 0; i < args.length; i++) {
    if (args[i] === "--host") host = args[++i];
    else if (args[i] === "--port") port = Number(args[++i]);
    else if (args[i] === "--expect-chunks") expectChunks = Number(args[++i]);
    else if (args[i] === "--mode") mode = args[++i];
  }

  const started = Date.now();
  if (mode === "edit-and-save") {
    const alice = await WorldClient.connect(host, port, "Alice");
    try {
      await alice.joinPlay(host, port, 1, expectChunks);
      const c00 = alice.chunks.get("0,0")!;
      const beforeBreak = c00.getBlock(2, 64, 2);
      const beforePlace1 = c00.getBlock(3, 65, 2);
      if (beforeBreak === 0) throw new Error(`expected non-air at (2,64,2) before break, got 0`);
      if (beforePlace1 !== 0) throw new Error(`expected air at (3,65,2) before place, got ${beforePlace1}`);

      // 1. Break (2, 64, 2) -> air (0)
      alice.send(0x24, Buffer.concat([encodeVarInt(0), packBlockPos(2, 64, 2), Buffer.from([1]), encodeVarInt(101)]));
      await alice.waitFor((p) => p.id === 0x05 && decodeVarInt(p.payload, 0)!.value === 101, "Ack break");
      await alice.waitFor((p) => {
        if (p.id !== 0x09 || p.payload.length < 9) return false;
        const pos = unpackBlockPos(p.payload, 0);
        return pos.x === 2 && pos.y === 64 && pos.z === 2 && decodeVarInt(p.payload, 8)!.value === 0;
      }, "BlockUpdate break=air");

      // 2. Select hotbar slot 1 (cobblestone=14) and place on top of (3, 64, 2) -> (3, 65, 2) = 14
      const slot1 = Buffer.alloc(2);
      slot1.writeInt16BE(1, 0);
      alice.send(0x2f, slot1);
      const cur = Buffer.alloc(13);
      cur.writeFloatBE(0.5, 0);
      cur.writeFloatBE(1.0, 4);
      cur.writeFloatBE(0.5, 8);
      cur[12] = 0;
      alice.send(0x38, Buffer.concat([encodeVarInt(0), packBlockPos(3, 64, 2), encodeVarInt(1), cur, encodeVarInt(102)]));
      await alice.waitFor((p) => p.id === 0x05 && decodeVarInt(p.payload, 0)!.value === 102, "Ack place cobble");
      await alice.waitFor((p) => {
        if (p.id !== 0x09 || p.payload.length < 9) return false;
        const pos = unpackBlockPos(p.payload, 0);
        return pos.x === 3 && pos.y === 65 && pos.z === 2 && decodeVarInt(p.payload, 8)!.value === 14;
      }, "BlockUpdate place=cobblestone(14)");

      // 3. Test /save-all command on chunk (0,0) -> r.0.0.mca
      alice.send(0x04, encodeString("save-all"));
      const saving = await alice.waitFor((p) => p.id === 0x6c, "/save-all start");
      const saved = await alice.waitFor((p) => p.id === 0x6c, "/save-all completion");
      const saveText = translationKey(saved.payload);
      if (translationKey(saving.payload) !== "commands.save.saving" || saveText !== "commands.save.success") {
        throw new Error("unexpected /save-all replies " + translationKey(saving.payload) + ", " + saveText);
      }

      // 4. Select hotbar slot 2 (oak_planks=15) and place on top of (-1, 64, -1) -> (-1, 65, -1) in r.-1.-1.mca
      //    WITHOUT /save-all so SIGTERM shutdown persistence is also proved end-to-end!
      const slot2 = Buffer.alloc(2);
      slot2.writeInt16BE(2, 0);
      alice.send(0x2f, slot2);
      alice.send(0x38, Buffer.concat([encodeVarInt(0), packBlockPos(-1, 64, -1), encodeVarInt(1), cur, encodeVarInt(103)]));
      await alice.waitFor((p) => p.id === 0x05 && decodeVarInt(p.payload, 0)!.value === 103, "Ack place planks");
      await alice.waitFor((p) => {
        if (p.id !== 0x09 || p.payload.length < 9) return false;
        const pos = unpackBlockPos(p.payload, 0);
        return pos.x === -1 && pos.y === 65 && pos.z === -1 && decodeVarInt(p.payload, 8)!.value === 15;
      }, "BlockUpdate place=oak_planks(15)");

      console.log(
        `PERSIST_EDIT: OK before_break=${beforeBreak} broke=(2,64,2)->0 placed=(3,65,2)->14 placed=(-1,65,-1)->15 save_all=${JSON.stringify(saveText)} elapsed_ms=${Date.now() - started}`,
      );
    } finally {
      alice.close();
    }
  } else if (mode === "verify-persisted") {
    const bob = await WorldClient.connect(host, port, "Bob");
    try {
      await bob.joinPlay(host, port, 2, expectChunks);
      const c00 = bob.chunks.get("0,0")!;
      const cm1 = bob.chunks.get("-1,-1")!;
      const gotBreak = c00.getBlock(2, 64, 2);
      const gotCobble = c00.getBlock(3, 65, 2);
      // World (-1, 65, -1) -> chunk (-1, -1), local (15, 65, 15)
      const gotPlanks = cm1.getBlock(15, 65, 15);
      const gotBedrock = c00.getBlock(2, -64, 2);
      if (gotBreak !== 0) throw new Error(`persistence FAIL: (2,64,2) expected 0 (air), got ${gotBreak}`);
      if (gotCobble !== 14) throw new Error(`persistence FAIL: (3,65,2) expected 14 (cobblestone), got ${gotCobble}`);
      if (gotPlanks !== 15) throw new Error(`persistence FAIL: (-1,65,-1) expected 15 (oak_planks), got ${gotPlanks}`);
      if (gotBedrock !== 79) throw new Error(`persistence FAIL: (2,-64,2) expected 79 (bedrock), got ${gotBedrock}`);
      console.log(
        `PERSIST_VERIFY: OK chunks=${bob.chunks.size} (2,64,2)=${gotBreak} (3,65,2)=${gotCobble} (-1,65,-1)=${gotPlanks} (2,-64,2)=${gotBedrock} elapsed_ms=${Date.now() - started}`,
      );
    } finally {
      bob.close();
    }
  } else if (mode === "verify-vanilla") {
    const probe = await WorldClient.connect(host, port, "VanillaProbe");
    try {
      await probe.joinPlay(host, port, 3, expectChunks);
      let r00NonAir = 0;
      const r00States = new Set<number>();
      for (let cz = 0; cz <= 2; cz++) {
        for (let cx = 0; cx <= 2; cx++) {
          const ch = probe.chunks.get(`${cx},${cz}`);
          if (!ch) throw new Error(`missing Vanilla chunk (${cx},${cz})`);
          if (ch.nonAirTotal < 10000) {
            throw new Error(`Vanilla chunk (${cx},${cz}) unexpectedly sparse: nonAir=${ch.nonAirTotal}`);
          }
          r00NonAir += ch.nonAirTotal;
          for (const st of ch.uniqueStates) r00States.add(st);
        }
      }
      const c00 = probe.chunks.get("0,0")!;
      if (r00States.size < 10) {
        throw new Error(`Vanilla r.0.0.mca chunks had too few distinct states: ${r00States.size}`);
      }
      console.log(
        `VANILLA_BOOT_VERIFY: OK chunks=${probe.chunks.size} r00_chunks=9 r00_non_air=${r00NonAir} r00_distinct_states=${r00States.size} c00_non_air=${c00.nonAirTotal} spawn_y=${probe.spawnY} join_ms=${Date.now() - started}`,
      );
    } finally {
      probe.close();
    }
  } else {
    throw new Error(`unknown --mode ${mode}`);
  }
}

main().catch((err) => {
  console.error(`WORLD_PERSISTENCE_LIVE: FAIL ${err instanceof Error ? err.message : String(err)}`);
  process.exit(1);
});
