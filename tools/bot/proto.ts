// Minecraft wire primitives for the bot swarm: VarInt/strings/UUIDs, a packet reader/writer, and length+zlib framing.
import { inflateSync, deflateSync } from "node:zlib";
import { createHash } from "node:crypto";

export class Reader {
  off = 0;
  constructor(public buf: Buffer) {}
  get left() { return this.buf.length - this.off; }
  varInt(): number {
    let v = 0, shift = 0, b: number;
    do {
      if (this.off >= this.buf.length) throw new RangeError("varint past end");
      b = this.buf[this.off++];
      v |= (b & 0x7f) << shift;
      shift += 7;
      if (shift > 35) throw new RangeError("varint too long");
    } while (b & 0x80);
    return v | 0;
  }
  u8() { return this.buf[this.off++]; }
  i8() { return this.buf.readInt8(this.off++); }
  bool() { return this.buf[this.off++] !== 0; }
  i32() { const v = this.buf.readInt32BE(this.off); this.off += 4; return v; }
  i64() { const v = this.buf.readBigInt64BE(this.off); this.off += 8; return v; }
  f32() { const v = this.buf.readFloatBE(this.off); this.off += 4; return v; }
  f64() { const v = this.buf.readDoubleBE(this.off); this.off += 8; return v; }
  bytes(n: number) { const b = this.buf.subarray(this.off, this.off + n); this.off += n; return b; }
  rest() { return this.bytes(this.left); }
  str() { const n = this.varInt(); return this.bytes(n).toString("utf8"); }
  uuid() { return this.bytes(16); }
}

export class Writer {
  parts: Buffer[] = [];
  len = 0;
  push(b: Buffer) { this.parts.push(b); this.len += b.length; return this; }
  varInt(v: number) {
    const out: number[] = [];
    v >>>= 0;
    do { let b = v & 0x7f; v >>>= 7; if (v) b |= 0x80; out.push(b); } while (v);
    return this.push(Buffer.from(out));
  }
  u8(v: number) { return this.push(Buffer.from([v & 0xff])); }
  bool(v: boolean) { return this.u8(v ? 1 : 0); }
  i32(v: number) { const b = Buffer.alloc(4); b.writeInt32BE(v); return this.push(b); }
  i64(v: bigint) { const b = Buffer.alloc(8); b.writeBigInt64BE(v); return this.push(b); }
  f32(v: number) { const b = Buffer.alloc(4); b.writeFloatBE(v); return this.push(b); }
  f64(v: number) { const b = Buffer.alloc(8); b.writeDoubleBE(v); return this.push(b); }
  u16(v: number) { const b = Buffer.alloc(2); b.writeUInt16BE(v); return this.push(b); }
  str(s: string) { const b = Buffer.from(s, "utf8"); return this.varInt(b.length).push(b); }
  done() { return Buffer.concat(this.parts, this.len); }
}

export function varIntSize(v: number) { v >>>= 0; let n = 1; while (v >= 0x80) { v >>>= 7; n++; } return n; }

/** Offline-mode UUID: the same name-based v3 UUID the server derives from "OfflinePlayer:<name>". */
export function offlineUuid(name: string): Buffer {
  const h = createHash("md5").update("OfflinePlayer:" + name).digest();
  h[6] = (h[6] & 0x0f) | 0x30;
  h[8] = (h[8] & 0x3f) | 0x80;
  return h;
}

/** Splits a TCP byte stream into packets (id + body), applying zlib once the server enables compression. */
export class Framer {
  private pending: Buffer = Buffer.alloc(0);
  threshold = -1;
  bytesIn = 0;
  bytesInflated = 0;
  constructor(private onPacket: (id: number, body: Reader) => void) {}

  feed(data: Buffer) {
    this.bytesIn += data.length;
    let buf = this.pending.length ? Buffer.concat([this.pending, data]) : data;
    let off = 0;
    while (true) {
      // read frame length varint
      let len = 0, shift = 0, p = off, complete = false;
      while (p < buf.length) {
        const b = buf[p++];
        len |= (b & 0x7f) << shift;
        shift += 7;
        if (!(b & 0x80)) { complete = true; break; }
        if (shift > 35) throw new RangeError("bad frame length");
      }
      if (!complete || p + len > buf.length) break;
      const frame = buf.subarray(p, p + len);
      off = p + len;
      let payload: Buffer = frame;
      if (this.threshold >= 0) {
        const r = new Reader(frame);
        const dataLen = r.varInt();
        payload = dataLen === 0 ? frame.subarray(r.off) : inflateSync(frame.subarray(r.off));
        if (dataLen) this.bytesInflated += payload.length;
      }
      const r = new Reader(payload);
      const id = r.varInt();
      this.onPacket(id, r);
    }
    this.pending = off >= buf.length ? Buffer.alloc(0) : Buffer.from(buf.subarray(off));
  }

  frame(id: number, body: Buffer): Buffer {
    const idLen = varIntSize(id);
    const raw = Buffer.allocUnsafe(idLen + body.length);
    new Writer().varInt(id).done().copy(raw, 0);
    body.copy(raw, idLen);
    let inner: Buffer;
    if (this.threshold >= 0) {
      inner = raw.length >= this.threshold
        ? new Writer().varInt(raw.length).push(deflateSync(raw)).done()
        : new Writer().varInt(0).push(raw).done();
    } else inner = raw;
    return new Writer().varInt(inner.length).push(inner).done();
  }
}

/** Best-effort printable text from a chat component (JSON string or NBT), for logging disconnect reasons. */
export function printable(b: Buffer) { return b.toString("latin1").replace(/[^\x20-\x7e]+/g, " ").trim().slice(0, 400); }
