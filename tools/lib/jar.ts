// Zero-dependency jar and class-file reader, shared by tools/mixins.ts (mixin census) and tools/map (server map).
// Zip: central directory, stored and deflated entries (what jars use); a .jmod's 4-byte header is skipped.
// Class files: the whole constant pool (resolved lazily), fields, methods with their Code attribute, and the
// attributes the readers need (Signature, BootstrapMethods, annotations, LocalVariableTable/TypeTable).
import { inflateRawSync } from "node:zlib";

export type Entry = { name: string; size: number; read: () => Buffer };

export function zipEntries(bufIn: Buffer): Entry[] {
  // jmod files are "JM\x01\x00" followed by a plain zip whose offsets start after the header
  const buf = bufIn.length > 4 && bufIn[0] === 0x4a && bufIn[1] === 0x4d && bufIn[2] === 1 && bufIn[3] === 0 ? bufIn.subarray(4) : bufIn;
  let eocd = -1;
  for (let i = buf.length - 22; i >= Math.max(0, buf.length - 65557); i--) {
    if (buf.readUInt32LE(i) === 0x06054b50) { eocd = i; break; }
  }
  if (eocd < 0) throw new Error("no end-of-central-directory record");
  const count = buf.readUInt16LE(eocd + 10);
  let p = buf.readUInt32LE(eocd + 16);
  const out: Entry[] = [];
  for (let n = 0; n < count; n++) {
    if (buf.readUInt32LE(p) !== 0x02014b50) throw new Error("bad central directory entry");
    const method = buf.readUInt16LE(p + 10);
    const csize = buf.readUInt32LE(p + 20);
    const usize = buf.readUInt32LE(p + 24);
    const nameLen = buf.readUInt16LE(p + 28);
    const extraLen = buf.readUInt16LE(p + 30);
    const commentLen = buf.readUInt16LE(p + 32);
    const local = buf.readUInt32LE(p + 42);
    const name = buf.toString("utf8", p + 46, p + 46 + nameLen);
    out.push({
      name,
      size: usize,
      read: () => {
        const start = local + 30 + buf.readUInt16LE(local + 26) + buf.readUInt16LE(local + 28);
        const data = buf.subarray(start, start + csize);
        if (method === 0) return data;
        if (method === 8) return inflateRawSync(data);
        throw new Error(`zip method ${method} in ${name}`);
      },
    });
    p += 46 + nameLen + extraLen + commentLen;
  }
  return out;
}

// ---- class files ----

export const ACC_PUBLIC = 0x0001, ACC_PRIVATE = 0x0002, ACC_STATIC = 0x0008, ACC_FINAL = 0x0010,
  ACC_INTERFACE = 0x0200, ACC_ABSTRACT = 0x0400, ACC_NATIVE = 0x0100, ACC_SYNTHETIC = 0x1000;

export type Ref = { owner: string; name: string; desc: string };
export type Attr = { name: string; body: Buffer };
export type Handler = { start: number; end: number; handler: number; type: string | null };
export type Code = { maxStack: number; maxLocals: number; bytes: Buffer; handlers: Handler[]; attrs: Attr[] };
export type Member = { access: number; name: string; desc: string; attrs: Attr[]; signature?: string };
export type MethodInfo = Member & { code?: Code };
export type MethodHandle = { kind: number; ref: Ref };
export type Bootstrap = { handle: MethodHandle; args: number[] };

export class ConstPool {
  readonly tags: Uint8Array;
  readonly off: Int32Array;
  private strs: (string | undefined)[];
  constructor(readonly buf: Buffer, count: number) {
    this.tags = new Uint8Array(count);
    this.off = new Int32Array(count);
    this.strs = new Array(count);
  }
  utf8(i: number): string {
    let s = this.strs[i];
    if (s === undefined) {
      if (this.tags[i] !== 1) throw new Error(`cp#${i} is not utf8`);
      const o = this.off[i];
      s = decodeModifiedUtf8(this.buf, o + 2, this.buf.readUInt16BE(o));
      this.strs[i] = s;
    }
    return s;
  }
  /** CONSTANT_Class (7), MethodType (16), Module (19), Package (20), String (8): the utf8 they point at */
  name(i: number): string { return this.utf8(this.buf.readUInt16BE(this.off[i])); }
  /** Fieldref/Methodref/InterfaceMethodref */
  private refs: (Ref | undefined)[] = [];
  /** Fieldref/Methodref/InterfaceMethodref (one shared, frozen object per index) */
  ref(i: number): Ref {
    let r = this.refs[i];
    if (!r) {
      const o = this.off[i];
      const nt = this.off[this.buf.readUInt16BE(o + 2)];
      r = Object.freeze({ owner: this.name(this.buf.readUInt16BE(o)), name: this.utf8(this.buf.readUInt16BE(nt)), desc: this.utf8(this.buf.readUInt16BE(nt + 2)) });
      this.refs[i] = r;
    }
    return r;
  }
  /** InvokeDynamic / Dynamic: bootstrap index, name, desc */
  indy(i: number): { bsm: number; name: string; desc: string } {
    const o = this.off[i];
    const nt = this.off[this.buf.readUInt16BE(o + 2)];
    return { bsm: this.buf.readUInt16BE(o), name: this.utf8(this.buf.readUInt16BE(nt)), desc: this.utf8(this.buf.readUInt16BE(nt + 2)) };
  }
  handle(i: number): MethodHandle {
    const o = this.off[i];
    return { kind: this.buf[o], ref: this.ref(this.buf.readUInt16BE(o + 1)) };
  }
  /** A loadable constant as text (for shape hashes and facts) */
  constant(i: number): string {
    const t = this.tags[i], o = this.off[i];
    switch (t) {
      case 1: return this.utf8(i);
      case 3: return `i${this.buf.readInt32BE(o)}`;
      case 4: return `f${this.buf.readFloatBE(o)}`;
      case 5: return `l${this.buf.readBigInt64BE(o)}`;
      case 6: return `d${this.buf.readDoubleBE(o)}`;
      case 7: return `c${this.name(i)}`;
      case 8: return `s${this.name(i)}`;
      case 15: { const h = this.handle(i); return `h${h.kind}:${h.ref.owner}.${h.ref.name}${h.ref.desc}`; }
      case 16: return `t${this.name(i)}`;
      case 17: { const d = this.indy(i); return `y${d.name}${d.desc}`; }
      default: return `?${t}`;
    }
  }
}

function decodeModifiedUtf8(b: Buffer, start: number, len: number): string {
  // ASCII fast path; otherwise Java's modified UTF-8 (two-byte NUL, surrogate pairs as 3+3 bytes)
  let ascii = true;
  for (let i = start, e = start + len; i < e; i++) if (b[i] & 0x80) { ascii = false; break; }
  if (ascii) return b.latin1Slice(start, start + len);
  let s = "";
  for (let i = start, e = start + len; i < e;) {
    const c = b[i];
    if (c < 0x80) { s += String.fromCharCode(c); i++; }
    else if ((c & 0xe0) === 0xc0) { s += String.fromCharCode(((c & 0x1f) << 6) | (b[i + 1] & 0x3f)); i += 2; }
    else { s += String.fromCharCode(((c & 0x0f) << 12) | ((b[i + 1] & 0x3f) << 6) | (b[i + 2] & 0x3f)); i += 3; }
  }
  return s;
}

export type ClassFile = {
  version: number;
  access: number;
  name: string;
  superName: string | null;
  interfaces: string[];
  fields: Member[];
  methods: MethodInfo[];
  attrs: Attr[];
  cp: ConstPool;
  signature?: string;
  bootstraps: Bootstrap[];
};

// Attributes some reader uses; the rest (LineNumberTable, StackMapTable, Exceptions, ...) are skipped unsliced,
// which is most of a class file's attribute bytes.
const KEEP = new Set(["Code", "Signature", "BootstrapMethods", "RuntimeVisibleAnnotations", "RuntimeInvisibleAnnotations", "LocalVariableTable", "LocalVariableTypeTable"]);
function readAttrs(b: Buffer, cp: ConstPool, i: number): [Attr[], number] {
  const n = b.readUInt16BE(i); i += 2;
  const out: Attr[] = [];
  for (let k = 0; k < n; k++) {
    const len = b.readUInt32BE(i + 2);
    const name = cp.utf8(b.readUInt16BE(i));
    if (KEEP.has(name)) out.push({ name, body: b.subarray(i + 6, i + 6 + len) });
    i += 6 + len;
  }
  return [out, i];
}

const sigOf = (attrs: Attr[], cp: ConstPool) => { const a = attrs.find((x) => x.name === "Signature"); return a ? cp.utf8(a.body.readUInt16BE(0)) : undefined; };

/** Parses a class file. `headerOnly` stops after the class's own name, super and interfaces plus member names. */
export function parseClass(b: Buffer, opts: { code?: boolean } = {}): ClassFile {
  if (b.readUInt32BE(0) !== 0xcafebabe) throw new Error("not a class file");
  const version = b.readUInt16BE(6);
  const n = b.readUInt16BE(8);
  const cp = new ConstPool(b, n);
  let i = 10;
  for (let k = 1; k < n; k++) {
    const t = b[i];
    cp.tags[k] = t;
    cp.off[k] = i + 1;
    switch (t) {
      case 1: i += 3 + b.readUInt16BE(i + 1); break;
      case 5: case 6: i += 9; k++; break;
      case 7: case 8: case 16: case 19: case 20: i += 3; break;
      case 3: case 4: case 9: case 10: case 11: case 12: case 17: case 18: i += 5; break;
      case 15: i += 4; break;
      default: throw new Error(`bad constant tag ${t} at cp#${k}`);
    }
  }
  const access = b.readUInt16BE(i);
  const name = cp.name(b.readUInt16BE(i + 2));
  const sup = b.readUInt16BE(i + 4);
  const superName = sup ? cp.name(sup) : null;
  i += 6;
  const ni = b.readUInt16BE(i); i += 2;
  const interfaces: string[] = [];
  for (let k = 0; k < ni; k++, i += 2) interfaces.push(cp.name(b.readUInt16BE(i)));
  const members = (withCode: boolean): MethodInfo[] => {
    const c = b.readUInt16BE(i); i += 2;
    const out: MethodInfo[] = [];
    for (let m = 0; m < c; m++) {
      const acc = b.readUInt16BE(i), nm = cp.utf8(b.readUInt16BE(i + 2)), ds = cp.utf8(b.readUInt16BE(i + 4));
      const [attrs, j] = readAttrs(b, cp, i + 6);
      i = j;
      const mi: MethodInfo = { access: acc, name: nm, desc: ds, attrs, signature: sigOf(attrs, cp) };
      if (withCode) {
        const ca = attrs.find((a) => a.name === "Code");
        if (ca) {
          const cb = ca.body;
          const len = cb.readUInt32BE(4);
          const bytes = cb.subarray(8, 8 + len);
          let p = 8 + len;
          const hn = cb.readUInt16BE(p); p += 2;
          const handlers: Handler[] = [];
          for (let h = 0; h < hn; h++, p += 8) {
            const ct = cb.readUInt16BE(p + 6);
            handlers.push({ start: cb.readUInt16BE(p), end: cb.readUInt16BE(p + 2), handler: cb.readUInt16BE(p + 4), type: ct ? cp.name(ct) : null });
          }
          const [cattrs] = readAttrs(cb, cp, p);
          mi.code = { maxStack: cb.readUInt16BE(0), maxLocals: cb.readUInt16BE(2), bytes, handlers, attrs: cattrs };
        }
      }
      out.push(mi);
    }
    return out;
  };
  const fields = members(false);
  const methods = members(opts.code !== false);
  const [attrs] = readAttrs(b, cp, i);
  const bootstraps: Bootstrap[] = [];
  const bsa = attrs.find((a) => a.name === "BootstrapMethods");
  if (bsa) {
    const bb = bsa.body;
    let p = 2;
    for (let k = 0, c = bb.readUInt16BE(0); k < c; k++) {
      const h = cp.handle(bb.readUInt16BE(p));
      const na = bb.readUInt16BE(p + 2);
      const args: number[] = [];
      for (let a = 0; a < na; a++) args.push(bb.readUInt16BE(p + 4 + 2 * a));
      bootstraps.push({ handle: h, args });
      p += 4 + 2 * na;
    }
  }
  return { version, access, name, superName, interfaces, fields, methods, attrs, cp, signature: sigOf(attrs, cp), bootstraps };
}

/** Local variable names/types from LocalVariableTable(+TypeTable) of a Code attribute: [start, end, slot, desc, signature?] */
export function localVars(code: Code, cp: ConstPool): { start: number; end: number; slot: number; name: string; desc: string; sig?: string }[] {
  const out: { start: number; end: number; slot: number; name: string; desc: string; sig?: string }[] = [];
  for (const a of code.attrs) {
    if (a.name !== "LocalVariableTable" && a.name !== "LocalVariableTypeTable") continue;
    const b = a.body;
    for (let k = 0, n = b.readUInt16BE(0), p = 2; k < n; k++, p += 10) {
      const start = b.readUInt16BE(p), len = b.readUInt16BE(p + 2), slot = b.readUInt16BE(p + 8);
      const text = cp.utf8(b.readUInt16BE(p + 6));
      const name = cp.utf8(b.readUInt16BE(p + 4));
      if (a.name === "LocalVariableTable") out.push({ start, end: start + len, slot, name, desc: text });
      else {
        const v = out.find((x) => x.slot === slot && x.start === start);
        if (v) v.sig = text; else out.push({ start, end: start + len, slot, name, desc: "", sig: text });
      }
    }
  }
  return out;
}

/** Parameter descriptors of a method descriptor, e.g. "(ILjava/util/List;[J)V" -> ["I", "Ljava/util/List;", "[J"] */
const paramCache = new Map<string, string[]>();
export function paramTypes(desc: string): string[] {
  let out = paramCache.get(desc);
  if (!out) { out = parseParams(desc); if (paramCache.size < 200_000) paramCache.set(desc, out); }
  return out;
}
function parseParams(desc: string): string[] {
  const out: string[] = [];
  let i = 1;
  while (desc[i] !== ")") {
    const s = i;
    while (desc[i] === "[") i++;
    if (desc[i] === "L") i = desc.indexOf(";", i);
    i++;
    out.push(desc.slice(s, i));
  }
  return out;
}
export const returnType = (desc: string) => desc.slice(desc.indexOf(")") + 1);
/** "Ljava/util/List;" -> "java/util/List"; arrays and primitives stay descriptors */
export const internalOf = (d: string) => (d[0] === "L" ? d.slice(1, -1) : d);
