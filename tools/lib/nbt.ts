// Reads saved Minecraft data without the game: big-endian NBT (.dat, gzip or raw), Anvil region files (.mca) and
// paletted 1.18+ block-state sections. Used by the parity oracle to compare worlds and command storage between runs.
import { gunzipSync, inflateSync } from "node:zlib";
import { readFileSync, existsSync } from "node:fs";

export type Nbt = number | bigint | string | Nbt[] | { [k: string]: Nbt } | Int8Array | Int32Array | BigInt64Array;

class R {
  o = 0;
  constructor(public b: Buffer) {}
  u8() { return this.b[this.o++]; }
  i8() { return this.b.readInt8(this.o++); }
  i16() { const v = this.b.readInt16BE(this.o); this.o += 2; return v; }
  u16() { const v = this.b.readUInt16BE(this.o); this.o += 2; return v; }
  i32() { const v = this.b.readInt32BE(this.o); this.o += 4; return v; }
  i64() { const v = this.b.readBigInt64BE(this.o); this.o += 8; return v; }
  f32() { const v = this.b.readFloatBE(this.o); this.o += 4; return v; }
  f64() { const v = this.b.readDoubleBE(this.o); this.o += 8; return v; }
  str() { const n = this.u16(); const s = this.b.toString("utf8", this.o, this.o + n); this.o += n; return s; }
}

function payload(r: R, t: number): Nbt {
  switch (t) {
    case 1: return r.i8();
    case 2: return r.i16();
    case 3: return r.i32();
    case 4: return r.i64();
    case 5: return r.f32();
    case 6: return r.f64();
    case 7: { const n = r.i32(); const a = new Int8Array(n); for (let i = 0; i < n; i++) a[i] = r.i8(); return a; }
    case 8: return r.str();
    case 9: { const et = r.u8(), n = r.i32(); const a: Nbt[] = []; for (let i = 0; i < n; i++) a.push(payload(r, et)); return a; }
    case 10: { const o: Record<string, Nbt> = {}; for (;;) { const ct = r.u8(); if (ct === 0) return o; const k = r.str(); o[k] = payload(r, ct); } }
    case 11: { const n = r.i32(); const a = new Int32Array(n); for (let i = 0; i < n; i++) a[i] = r.i32(); return a; }
    case 12: { const n = r.i32(); const a = new BigInt64Array(n); for (let i = 0; i < n; i++) a[i] = r.i64(); return a; }
  }
  throw new Error(`bad NBT tag ${t} at ${r.o}`);
}

export function parseNbt(buf: Buffer): Record<string, Nbt> {
  if (buf[0] === 0x1f && buf[1] === 0x8b) buf = gunzipSync(buf);
  const r = new R(buf);
  const t = r.u8();
  if (t !== 10) throw new Error("root is not a compound");
  r.str();
  return payload(r, 10) as Record<string, Nbt>;
}

export const readNbtFile = (f: string) => parseNbt(readFileSync(f));

/** Every chunk NBT in one region file, keyed by "cx,cz". */
export function readRegion(file: string): Map<string, Record<string, Nbt>> {
  const out = new Map<string, Record<string, Nbt>>();
  if (!existsSync(file)) return out;
  const b = readFileSync(file);
  const [rx, rz] = file.match(/r\.(-?\d+)\.(-?\d+)\.mca$/)!.slice(1).map(Number);
  for (let i = 0; i < 1024; i++) {
    const loc = b.readUInt32BE(i * 4);
    const off = (loc >>> 8) * 4096;
    if (!off) continue;
    const len = b.readUInt32BE(off);
    const comp = b[off + 4];
    const data = b.subarray(off + 5, off + 4 + len);
    let raw: Buffer;
    if (comp === 1) raw = gunzipSync(data);
    else if (comp === 2) raw = inflateSync(data);
    else if (comp === 3) raw = data;
    else throw new Error(`region ${file}: compression ${comp} not supported (set region-file-compression=deflate)`);
    out.set(`${rx * 32 + (i & 31)},${rz * 32 + (i >> 5)}`, parseNbt(raw));
  }
  return out;
}

/** Block state names (with properties) of one 16^3 section, index y*256+z*16+x. */
export function sectionBlocks(sec: any): string[] | null {
  const bs = sec.block_states;
  if (!bs) return null;
  const pal: string[] = bs.palette.map((p: any) => p.Name + (p.Properties ? "[" + Object.entries(p.Properties).sort().map(([k, v]) => `${k}=${v}`).join(",") + "]" : ""));
  if (pal.length === 1 || !bs.data) return new Array(4096).fill(pal[0]);
  const bits = Math.max(4, Math.ceil(Math.log2(pal.length)));
  const per = Math.floor(64 / bits);
  const mask = (1n << BigInt(bits)) - 1n;
  const out: string[] = new Array(4096);
  const data = bs.data as BigInt64Array;
  for (let i = 0; i < 4096; i++) {
    const word = BigInt.asUintN(64, data[Math.floor(i / per)]);
    out[i] = pal[Number((word >> BigInt((i % per) * bits)) & mask)];
  }
  return out;
}
