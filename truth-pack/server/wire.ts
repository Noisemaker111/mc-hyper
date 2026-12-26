// Any release's packets, read and written by the layout the pack keeps for it (`pack/version-<v>.json.gz`,
// made by `record.ts version <v>` from minecraft-data's layouts, corrected by Mojang's own registry report).
import { Reader, nbtPayload, type Nbt } from "./facts.ts";
import { load } from "./pack.ts";

type Type = string | [string, any];
type Dir = "toClient" | "toServer";
export type State = "handshaking" | "login" | "configuration" | "play";
/** A block's states are `from` on, one for each combination of its properties, the last turning fastest. */
export type VersionData = {
  protocol: number;
  types: Record<string, Type>;
  states: Partial<Record<State, Record<Dir, { types: Record<string, Type>; names: Record<string, string> }>>>;
  blocks: [name: string, from: number, to: number, properties: [string, string[]][]][];
  items: Record<number, string>; entities: Record<number, string>; objects: Record<number, string>; sounds: Record<number, string>; effects: Record<number, string>;
};

const held = new Map<string, Version>();
export const version = (v: string): Version => held.get(v) ?? held.set(v, new Version(load<VersionData>(`version-${v}`))).get(v)!;

/** What was two blocks before 1.13, one for each state, and has been one with a state since: by its bare name it is the same block. */
const ONE_BLOCK: Record<string, string> = {
  lit_redstone_lamp: "redstone_lamp", lit_furnace: "furnace", lit_redstone_ore: "redstone_ore", unlit_redstone_torch: "redstone_torch",
  unpowered_repeater: "repeater", powered_repeater: "repeater", unpowered_comparator: "comparator", powered_comparator: "comparator",
};

export class Version {
  private readonly ids = new Map<string, number>();
  constructor(readonly data: VersionData) {
    for (const [state, dirs] of Object.entries(data.states)) for (const [dir, { names }] of Object.entries(dirs)) for (const [id, name] of Object.entries(names)) this.ids.set(`${state} ${dir} ${name}`, Number(id));
  }
  get protocol() { return this.data.protocol; }
  /** Packet ids start at 0, so a missing one is null. */
  id = (state: State, dir: Dir, name: string) => this.ids.get(`${state} ${dir} ${name}`) ?? null;
  name = (state: State, dir: Dir, id: number) => this.data.states[state]?.[dir].names[id];

  /** The codec of one state and direction, and what it calls a packet's body. */
  private codec(state: State, dir: Dir, name: string): [Codec, Type] {
    const { types } = this.data.states[state]![dir], key = `${state} ${dir}`;
    const codec = this.codecs.get(key) ?? this.codecs.set(key, new Codec({ ...this.data.types, ...types })).get(key)!;
    const body = (types.packet as any)[1][1].type[1].fields[name];
    if (!body) throw new Error(`protocol ${this.protocol} has no layout for ${key} ${name}`);
    return [codec, body];
  }
  private readonly codecs = new Map<string, Codec>();
  read(state: State, dir: Dir, name: string, body: Buffer): any {
    const [codec, type] = this.codec(state, dir, name);
    return codec.read(new Reader(body), type, []);
  }
  write(state: State, dir: Dir, name: string, value: any): Buffer {
    const id = this.id(state, dir, name);
    if (id === null) throw new Error(`protocol ${this.protocol} has no ${state} ${dir} ${name}`);
    const out: Buffer[] = [varint(id)];
    const [codec, type] = this.codec(state, dir, name);
    codec.write(out, type, value, []);
    return Buffer.concat(out);
  }

  /** `chest[facing=north,type=single]`, or with `plain` its bare name; before the flattening `chest:3`. */
  block(id: number, plain = false): string {
    const { blocks } = this.data;
    let lo = 0, hi = blocks.length - 1;
    while (lo < hi) { const mid = (lo + hi + 1) >> 1; if (blocks[mid][1] <= id) lo = mid; else hi = mid - 1; }
    const [name, from, to, properties] = blocks[lo];
    if (id < from || id > to) return `state ${id}`;
    if (plain) return ONE_BLOCK[name] ?? name;
    if (this.protocol < 393) return id === from ? name : `${name}:${id - from}`;
    let rest = id - from;
    const said = properties.toReversed().map(([k, values]) => { const v = values[rest % values.length]; rest = Math.floor(rest / values.length); return `${k}=${v}`; }).reverse();
    return said.length ? `${name}[${said.join(",")}]` : name;
  }
}

export function varint(v: number): Buffer {
  const out: number[] = [];
  for (v >>>= 0; v > 127; v >>>= 7) out.push((v & 127) | 128);
  return Buffer.from([...out, v]);
}

const NUMBERS: Record<string, [size: number, read: (r: Reader) => any, write: (b: Buffer, v: any) => void]> = {
  u8: [1, (r) => r.byte(), (b, v) => b.writeUInt8(v & 255)], i8: [1, (r) => r.sbyte(), (b, v) => b.writeInt8(v)], bool: [1, (r) => r.byte() !== 0, (b, v) => b.writeUInt8(v ? 1 : 0)],
  u16: [2, (r) => r.short() & 0xffff, (b, v) => b.writeUInt16BE(v)], i16: [2, (r) => r.short(), (b, v) => b.writeInt16BE(v)],
  u32: [4, (r) => r.int() >>> 0, (b, v) => b.writeUInt32BE(v)], i32: [4, (r) => r.int(), (b, v) => b.writeInt32BE(v)],
  i64: [8, (r) => r.long(), (b, v) => b.writeBigInt64BE(BigInt(v))], u64: [8, (r) => BigInt.asUintN(64, r.long()), (b, v) => b.writeBigUInt64BE(BigInt(v))],
  f32: [4, (r) => r.float(), (b, v) => b.writeFloatBE(v)], f64: [8, (r) => r.double(), (b, v) => b.writeDoubleBE(v)],
};

/** One reading or writing of a layout. `path` holds the containers being filled, innermost last. */
class Codec {
  constructor(private readonly types: Record<string, Type>) {}

  private at(path: any[], ref: string): any {
    let up = path.length - 1;
    const parts = ref.split("/").filter((p) => p !== ".." || (up--, false));
    return parts.flatMap((p) => p.split(".")).reduce((v, p) => v?.[p], path[up]);
  }
  private field(fields: any, args: any, on: any): Type {
    return fields[String(on)] ?? args.default ?? (() => { throw new Error(`no layout for ${String(on)}`); })();
  }

  read(r: Reader, type: Type, path: any[]): any {
    if (typeof type === "string") {
      if (NUMBERS[type]) return NUMBERS[type][1](r);
      switch (type) {
        case "varint": return r.varint();
        case "optvarint": return r.varint();
        case "varlong": return r.varlong();
        case "void": return undefined;
        case "UUID": return r.bytes(16).toString("hex");
        case "restBuffer": return r.rest();
        case "anonymousNbt": case "anonOptionalNbt": { const t = r.byte(); return t ? nbtPayload(r, t) : ""; }
        case "nbt": case "optionalNbt": { const t = r.byte(); if (!t) return ""; r.bytes(r.short() & 0xffff); return nbtPayload(r, t); }
        case "lpVec3": { const a = r.byte(); if (a) { r.bytes(5); if (a & 4) r.varint(); } return "motion"; }
      }
      const known = this.types[type];
      if (!known || known === "native") throw new Error(`type ${type}`);
      return this.read(r, known, path);
    }
    const [kind, a] = type;
    switch (kind) {
      case "container": {
        const out: any = {};
        path.push(out);
        for (const f of a) { const v = this.read(r, f.type, path); if (f.anon) Object.assign(out, v); else out[f.name] = v; }
        path.pop();
        return out;
      }
      case "switch": return this.read(r, this.field(a.fields, a, a.compareTo !== undefined ? this.at(path, a.compareTo) : a.compareToValue), path);
      case "option": return r.byte() ? this.read(r, a, path) : undefined;
      case "mapper": { const v = this.read(r, a.type, path); return a.mappings[v] ?? a.mappings[`0x${Number(v).toString(16).padStart(2, "0")}`] ?? v; }
      case "array": return Array.from({ length: this.count(r, a, path) }, () => this.read(r, a.type, path));
      case "pstring": return r.bytes(this.count(r, a, path)).toString("utf8");
      case "buffer": return r.bytes(this.count(r, a, path));
      case "bitflags": { const v = BigInt(this.read(r, a.type, path)); return Object.fromEntries((Array.isArray(a.flags) ? a.flags : Object.keys(a.flags)).map((f: string, i: number) => [f, ((v >> BigInt(Array.isArray(a.flags) ? i : Math.log2(a.flags[f]))) & 1n) === 1n])); }
      case "bitfield": {
        const bits = a.reduce((n: number, f: any) => n + f.size, 0), out: any = {};
        let v = 0n, left = BigInt(bits);
        for (const b of r.bytes(bits / 8)) v = (v << 8n) | BigInt(b);
        for (const f of a) { left -= BigInt(f.size); const raw = (v >> left) & ((1n << BigInt(f.size)) - 1n); out[f.name] = Number(f.signed ? BigInt.asIntN(f.size, raw) : raw); }
        return out;
      }
      case "entityMetadataLoop": { const out: any[] = []; while (r.data[r.at] !== a.endVal) out.push(this.read(r, a.type, path)); r.byte(); return out; }
      case "topBitSetTerminatedArray": {
        for (const out: any[] = [];;) {
          const more = r.data[r.at] & 128;
          r.data[r.at] &= 127;
          out.push(this.read(r, a.type, path));
          if (!more) return out;
        }
      }
      case "registryEntryHolder": { const n = r.varint(); return n ? { [a.baseName]: n - 1 } : { [a.otherwise.name]: this.read(r, a.otherwise.type, path) }; }
      case "registryEntryHolderSet": {
        const n = r.varint();
        return n ? { [a.otherwise.name]: Array.from({ length: n - 1 }, () => this.read(r, a.otherwise.type, path)) } : { [a.base.name]: this.read(r, a.base.type, path) };
      }
    }
    return this.read(r, this.named(kind, a), path);
  }
  private count(r: Reader, a: any, path: any[]): number {
    return a.countType ? Number(this.read(r, a.countType, path)) : typeof a.count === "number" ? a.count : Number(this.at(path, a.count));
  }
  /** A type of the version's own that takes arguments (`$name` in its layout). */
  private named(kind: string, args: any): Type {
    const known = this.types[kind];
    if (!known || known === "native") throw new Error(`type ${kind}`);
    const fill = (n: any): any => typeof n === "string" && n.startsWith("$") ? args[n.slice(1)] : Array.isArray(n) ? n.map(fill)
      : n && typeof n === "object" ? Object.fromEntries(Object.entries(n).map(([k, v]) => [k, fill(v)])) : n;
    return fill(known);
  }

  /** Fields the value does not name are written as nothing: zero, empty, absent. */
  write(out: Buffer[], type: Type, v: any, path: any[]): void {
    if (typeof type === "string") {
      if (NUMBERS[type]) { const b = Buffer.alloc(NUMBERS[type][0]); NUMBERS[type][2](b, v ?? 0); out.push(b); return; }
      switch (type) {
        case "varint": case "optvarint": out.push(varint(v ?? 0)); return;
        case "void": return;
        case "UUID": out.push(Buffer.from(v ?? "0".repeat(32), "hex")); return;
        case "restBuffer": out.push(v ?? Buffer.alloc(0)); return;
        case "lpVec3": out.push(Buffer.of(0)); return;
        case "anonymousNbt": case "anonOptionalNbt": case "nbt": case "optionalNbt": if (v) throw new Error("no nbt is written"); out.push(Buffer.of(0)); return;
      }
      const known = this.types[type];
      if (!known || known === "native") throw new Error(`type ${type}`);
      return this.write(out, known, v, path);
    }
    const [kind, a] = type;
    const count = (n: number) => { if (a.countType) this.write(out, a.countType, n, path); };
    switch (kind) {
      case "container": {
        path.push(v ?? {});
        for (const f of a) this.write(out, f.type, f.anon ? v : v?.[f.name], path);
        path.pop();
        return;
      }
      case "switch": return this.write(out, this.field(a.fields, a, a.compareTo !== undefined ? this.at(path, a.compareTo) : a.compareToValue), v, path);
      case "option": out.push(Buffer.of(v === undefined || v === null ? 0 : 1)); if (v !== undefined && v !== null) this.write(out, a, v, path); return;
      case "mapper": { const at = Object.entries(a.mappings).find(([, name]) => name === v)?.[0]; return this.write(out, a.type, at === undefined ? v : Number(at), path); }
      case "array": count(v?.length ?? 0); for (const x of v ?? []) this.write(out, a.type, x, path); return;
      case "pstring": { const b = Buffer.from(v ?? "", "utf8"); count(b.length); out.push(b); return; }
      case "buffer": count(v?.length ?? 0); out.push(v ?? Buffer.alloc(typeof a.count === "number" ? a.count : 0)); return;
      case "bitflags": return this.write(out, a.type, (Array.isArray(a.flags) ? a.flags : Object.keys(a.flags)).reduce((n: number, f: string, i: number) => n | (v?.[f] ? (Array.isArray(a.flags) ? 1 << i : a.flags[f]) : 0), 0), path);
      case "bitfield": {
        const bits = a.reduce((n: number, f: any) => n + f.size, 0), b = Buffer.alloc(bits / 8);
        let n = 0n;
        for (const f of a) n = (n << BigInt(f.size)) | (BigInt(Math.trunc(v?.[f.name] ?? 0)) & ((1n << BigInt(f.size)) - 1n));
        for (let i = b.length - 1; i >= 0; i--, n >>= 8n) b[i] = Number(n & 255n);
        out.push(b);
        return;
      }
    }
    return this.write(out, this.named(kind, a), v, path);
  }
}

export type { Nbt };
