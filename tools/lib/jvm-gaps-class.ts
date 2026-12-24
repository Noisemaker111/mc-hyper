/** Minimal zip + JVMS §4 classfile reader for the JVM gap scan (only what reachability needs). */
import { inflateRawSync } from "node:zlib";

export interface ZipEntry { name: string; data: () => Buffer }

/** Central-directory walk; accepts the 4-byte `JM` prefix of .jmod files and ZIP64 counts. */
export function zipEntries(buf: Buffer): ZipEntry[] {
  let eocd = buf.length - 22;
  while (eocd >= 0 && buf.readUInt32LE(eocd) !== 0x06054b50) eocd--;
  if (eocd < 0) throw new Error("not a zip");
  let count = buf.readUInt16LE(eocd + 10);
  let size = buf.readUInt32LE(eocd + 12);
  let cd = buf.readUInt32LE(eocd + 16);
  let end = eocd;
  if (count === 0xffff || cd === 0xffffffff) {
    end = Number(buf.readBigUInt64LE(eocd - 20 + 8));
    const at = buf.readUInt32LE(end) === 0x06064b50 ? end : buf.lastIndexOf(Buffer.from([0x50, 0x4b, 6, 6]), eocd);
    end = at;
    count = Number(buf.readBigUInt64LE(at + 32));
    size = Number(buf.readBigUInt64LE(at + 40));
    cd = Number(buf.readBigUInt64LE(at + 48));
  }
  const skew = end - size - cd; // bytes prepended to the archive (jmod header, launcher stubs)
  const out: ZipEntry[] = [];
  let p = cd + skew;
  for (let i = 0; i < count; i++) {
    const method = buf.readUInt16LE(p + 10);
    const csize = buf.readUInt32LE(p + 20);
    const nlen = buf.readUInt16LE(p + 28);
    const local = buf.readUInt32LE(p + 42) + skew;
    const name = buf.toString("utf8", p + 46, p + 46 + nlen);
    p += 46 + nlen + buf.readUInt16LE(p + 30) + buf.readUInt16LE(p + 32);
    out.push({
      name,
      data: () => {
        const start = local + 30 + buf.readUInt16LE(local + 26) + buf.readUInt16LE(local + 28);
        const raw = buf.subarray(start, start + csize);
        return method === 0 ? raw : inflateRawSync(raw);
      },
    });
  }
  return out;
}

export const ACC_STATIC = 0x0008, ACC_NATIVE = 0x0100, ACC_ABSTRACT = 0x0400;

export interface Method { name: string; desc: string; flags: number; code?: Buffer; intrinsic: boolean }
export interface Klass {
  name: string;
  super: string;
  interfaces: string[];
  methods: Method[];
  /** constant pool: index -> [tag, a, b] (strings for utf8) */
  cp: any[];
  /** bootstrap method argument cp indexes, per BootstrapMethods entry */
  bsm: number[][];
}

export function parseClass(b: Buffer): Klass {
  let p = 8;
  const u1 = () => b[p++];
  const u2 = () => { const v = b.readUInt16BE(p); p += 2; return v; };
  const u4 = () => { const v = b.readUInt32BE(p); p += 4; return v; };
  const n = u2();
  const cp: any[] = new Array(n);
  for (let i = 1; i < n; i++) {
    const tag = u1();
    switch (tag) {
      case 1: { const len = u2(); cp[i] = b.toString("utf8", p, p + len); p += len; break; }
      case 7: case 8: case 16: case 19: case 20: cp[i] = [tag, u2()]; break;
      case 15: cp[i] = [tag, u1(), u2()]; break;
      case 3: case 4: p += 4; break;
      case 5: case 6: p += 8; i++; break;
      case 9: case 10: case 11: case 12: case 17: case 18: cp[i] = [tag, u2(), u2()]; break;
      default: throw new Error(`constant pool tag ${tag}`);
    }
  }
  const className = (i: number): string => (i ? cp[cp[i][1]] : "");
  p += 2; // access flags
  const name = className(u2());
  const sup = className(u2());
  const interfaces = Array.from({ length: u2() }, () => className(u2()));
  const skipAttrs = () => { for (let a = u2(); a > 0; a--) { p += 2; const len = u4(); p += len; } };
  for (let f = u2(); f > 0; f--) { p += 6; skipAttrs(); }
  const methods: Method[] = [];
  for (let m = u2(); m > 0; m--) {
    const method: Method = { flags: u2(), name: cp[u2()], desc: cp[u2()], intrinsic: false };
    for (let a = u2(); a > 0; a--) {
      const an = cp[u2()];
      const len = u4();
      const next = p + len;
      if (an === "Code") {
        const codeLen = b.readUInt32BE(p + 4);
        method.code = b.subarray(p + 8, p + 8 + codeLen);
      } else if (an === "RuntimeVisibleAnnotations") {
        method.intrinsic = hasIntrinsicCandidate(b, p, cp);
      }
      p = next;
    }
    methods.push(method);
  }
  const bsm: number[][] = [];
  for (let a = u2(); a > 0; a--) {
    const an = cp[u2()];
    const len = u4();
    const next = p + len;
    if (an === "BootstrapMethods") {
      for (let k = u2(); k > 0; k--) {
        const handle = u2();
        bsm.push([handle, ...Array.from({ length: u2() }, () => u2())]);
      }
    }
    p = next;
  }
  return { name, super: sup, interfaces, methods, cp, bsm };
}

function hasIntrinsicCandidate(b: Buffer, p: number, cp: any[]): boolean {
  const u2 = () => { const v = b.readUInt16BE(p); p += 2; return v; };
  const value = () => {
    const tag = String.fromCharCode(b[p++]);
    if (tag === "@") annotation();
    else if (tag === "[") for (let n = u2(); n > 0; n--) value();
    else if (tag === "e") p += 4;
    else p += 2;
  };
  const annotation = (): string => {
    const type = cp[u2()];
    for (let n = u2(); n > 0; n--) { p += 2; value(); }
    return type;
  };
  for (let n = u2(); n > 0; n--) if (annotation() === "Ljdk/internal/vm/annotation/IntrinsicCandidate;") return true;
  return false;
}

/** Operand bytes after each opcode; -1 marks the variable-length ones. */
const LEN: number[] = (() => {
  const t = new Array(256).fill(0);
  for (const op of [0x10, 0x12, 0x15, 0x16, 0x17, 0x18, 0x19, 0x36, 0x37, 0x38, 0x39, 0x3a, 0xa9, 0xbc]) t[op] = 1;
  for (const op of [0x11, 0x13, 0x14, 0x84, 0xbb, 0xbd, 0xc0, 0xc1, 0xc6, 0xc7]) t[op] = 2;
  for (let op = 0x99; op <= 0xa8; op++) t[op] = 2;
  for (let op = 0xb2; op <= 0xb8; op++) t[op] = 2;
  t[0xc5] = 3;
  t[0xb9] = t[0xba] = t[0xc8] = t[0xc9] = 4;
  t[0xaa] = t[0xab] = t[0xc4] = -1;
  return t;
})();

/** Calls `visit(opcode, cpIndex)` for every instruction that names a constant-pool entry. */
export function walkCode(code: Buffer, visit: (op: number, index: number) => void): void {
  for (let pc = 0; pc < code.length;) {
    const op = code[pc];
    if (op === 0x12) visit(op, code[pc + 1]);
    else if (op === 0x13 || (op >= 0xb2 && op <= 0xbb)) visit(op, code.readUInt16BE(pc + 1));
    let len = LEN[op];
    if (len >= 0) pc += 1 + len;
    else if (op === 0xc4) pc += code[pc + 1] === 0x84 ? 6 : 4;
    else {
      let q = (pc + 4) & ~3;
      if (op === 0xaa) q += 12 + 4 * (code.readInt32BE(q + 8) - code.readInt32BE(q + 4) + 1);
      else q += 8 + 8 * code.readInt32BE(q + 4);
      pc = q;
    }
  }
}
