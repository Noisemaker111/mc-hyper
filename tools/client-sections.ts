// Exports real chunk sections from a world save (Anvil regions, 1.18+ section format) for the meshing floor kernel in client/floor.
//   bun tools/client-sections.ts <world dir> <out.bin> [--cx 0 --cz 0 --r 8]
// Output: "SECT" u32 count, then per column: i32 cx, i32 cz, u32 nsec, per section: i32 y, u8 flags, 4096 x u16 block ids (YZX order),
// then the opacity table: u32 n, n x u8 (1 = full opaque cube), from block names (approximate; see OPEN below).
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { gunzipSync, inflateSync } from "node:zlib";

type Tag = number | bigint | string | Tag[] | { [k: string]: Tag } | BigInt64Array | Int32Array | Int8Array;

function readNbt(b: Uint8Array): { [k: string]: Tag } {
  const dv = new DataView(b.buffer, b.byteOffset, b.byteLength);
  let o = 0;
  const str = () => {
    const n = dv.getUint16(o);
    o += 2;
    const s = new TextDecoder().decode(b.subarray(o, o + n));
    o += n;
    return s;
  };
  const payload = (t: number): Tag => {
    switch (t) {
      case 1: return dv.getInt8(o++);
      case 2: { const v = dv.getInt16(o); o += 2; return v; }
      case 3: { const v = dv.getInt32(o); o += 4; return v; }
      case 4: { const v = dv.getBigInt64(o); o += 8; return v; }
      case 5: { const v = dv.getFloat32(o); o += 4; return v; }
      case 6: { const v = dv.getFloat64(o); o += 8; return v; }
      case 7: { const n = dv.getInt32(o); o += 4; const v = new Int8Array(b.slice(o, o + n)); o += n; return v; }
      case 8: return str();
      case 9: {
        const et = dv.getUint8(o++);
        const n = dv.getInt32(o);
        o += 4;
        const a: Tag[] = [];
        for (let i = 0; i < n; i++) a.push(payload(et));
        return a;
      }
      case 10: {
        const c: { [k: string]: Tag } = {};
        for (;;) {
          const ct = dv.getUint8(o++);
          if (ct === 0) break;
          const name = str();
          c[name] = payload(ct);
        }
        return c;
      }
      case 11: { const n = dv.getInt32(o); o += 4; const v = new Int32Array(n); for (let i = 0; i < n; i++) v[i] = dv.getInt32(o + i * 4); o += n * 4; return v; }
      case 12: { const n = dv.getInt32(o); o += 4; const v = new BigInt64Array(n); for (let i = 0; i < n; i++) v[i] = dv.getBigInt64(o + i * 8); o += n * 8; return v; }
      default: throw new Error(`NBT tag ${t}`);
    }
  };
  const t = dv.getUint8(o++);
  if (t !== 10) throw new Error("root is not a compound");
  str();
  return payload(10) as { [k: string]: Tag };
}

function readChunk(world: string, cx: number, cz: number): { [k: string]: Tag } | null {
  const f = join(world, "region", `r.${cx >> 5}.${cz >> 5}.mca`);
  if (!existsSync(f)) return null;
  const b = readFileSync(f);
  const i = ((cx & 31) + (cz & 31) * 32) * 4;
  const off = ((b[i] << 16) | (b[i + 1] << 8) | b[i + 2]) * 4096;
  if (!off) return null;
  const len = b.readUInt32BE(off);
  const kind = b[off + 4];
  const data = b.subarray(off + 5, off + 4 + len);
  const raw = kind === 1 ? gunzipSync(data) : kind === 2 ? inflateSync(data) : kind === 3 ? data : null;
  if (!raw) throw new Error(`chunk compression ${kind} not supported (set region-file-compression=deflate)`);
  return readNbt(new Uint8Array(raw));
}

// Names that are not full opaque cubes. Approximate on purpose: the floor kernel only needs a realistic face count.
const OPEN = /(^|_)(air|water|lava|glass|pane|leaves|grass$|short_grass|tall_grass|fern|flower|poppy|dandelion|tulip|orchid|allium|bluet|daisy|cornflower|lily|rose|bush|sapling|vine|torch|sign|door|trapdoor|fence|wall$|slab|stairs|snow$|carpet|rail|button|pressure|lever|ladder|kelp|seagrass|coral|mushroom$|sugar_cane|bamboo|cactus|chest|bed|banner|candle|lantern|chain|bars|pointed_dripstone|amethyst_cluster|bud$|moss_carpet|lichen|roots|sprouts|dripleaf|azalea$|spore|hanging|pot|head|skull|cobweb|ice$|frogspawn|petals|vein|leaf_litter|bush$|firefly)/;

const args = process.argv.slice(2);
const get = (k: string, d: number) => { const i = args.indexOf(`--${k}`); return i >= 0 ? +args[i + 1] : d; };
const [world, outFile] = args.filter((a, i) => !a.startsWith("--") && !args[i - 1]?.startsWith("--"));
if (!world || !outFile) {
  console.log(readFileSync(import.meta.path, "utf8").split("\n").filter((l) => l.startsWith("//")).join("\n"));
  process.exit(1);
}
const cx0 = get("cx", 0), cz0 = get("cz", 0), r = get("r", 8);
const ids = new Map<string, number>([["minecraft:air", 0]]);
const parts: Uint8Array[] = [];
let columns = 0, sections = 0, nonEmpty = 0;
for (let cz = cz0 - r; cz <= cz0 + r; cz++) for (let cx = cx0 - r; cx <= cx0 + r; cx++) {
  const c = readChunk(world, cx, cz);
  if (!c) continue;
  const secs = (c.sections ?? (c.Level as { [k: string]: Tag })?.Sections ?? []) as { [k: string]: Tag }[];
  const out: Uint8Array[] = [];
  for (const s of secs) {
    const bs = s.block_states as { palette: ({ Name: string } | string)[]; data?: BigInt64Array } | undefined;
    if (!bs?.palette) continue;
    const pal = bs.palette.map((p) => {
      // {Name, Properties} (1.18-26.2), 26.3's {id, properties}, plain strings, or wrapped list entries {"": "minecraft:stone"}.
      const w = p as { Name?: string; id?: string; ""?: string | { Name: string } };
      const inner = typeof p === "string" ? p : w.Name ?? w.id ?? w[""];
      const name = typeof inner === "string" ? inner : inner?.Name;
      if (typeof name !== "string") throw new Error(`unexpected palette entry ${JSON.stringify(p, (_, v) => (typeof v === "bigint" ? String(v) : v)).slice(0, 300)}`);
      if (!ids.has(name)) ids.set(name, ids.size);
      return ids.get(name)!;
    });
    const blocks = new Uint16Array(4096);
    if (bs.data && pal.length > 1) {
      const bits = Math.max(4, Math.ceil(Math.log2(pal.length)));
      const per = Math.floor(64 / bits);
      const mask = (1n << BigInt(bits)) - 1n;
      for (let i = 0; i < 4096; i++) {
        const word = bs.data[Math.floor(i / per)];
        blocks[i] = pal[Number((BigInt.asUintN(64, word) >> BigInt((i % per) * bits)) & mask)] ?? 0;
      }
    } else blocks.fill(pal[0] ?? 0);
    sections++;
    if (blocks.some((x) => x !== 0)) nonEmpty++;
    const rec = new Uint8Array(5 + 8192);
    const dv = new DataView(rec.buffer);
    dv.setInt32(0, Number(s.Y), true);
    rec[4] = 0;
    rec.set(new Uint8Array(blocks.buffer), 5);
    out.push(rec);
  }
  const head = new Uint8Array(12);
  const hv = new DataView(head.buffer);
  hv.setInt32(0, cx, true);
  hv.setInt32(4, cz, true);
  hv.setUint32(8, out.length, true);
  parts.push(head, ...out);
  columns++;
}
const names = [...ids.keys()];
const opac = new Uint8Array(names.length);
names.forEach((n, i) => (opac[i] = OPEN.test(n.replace(/^minecraft:/, "")) ? 0 : 1));
const tail = new Uint8Array(4 + opac.length);
new DataView(tail.buffer).setUint32(0, opac.length, true);
tail.set(opac, 4);
const head = new Uint8Array(8);
head.set(new TextEncoder().encode("SECT"));
new DataView(head.buffer).setUint32(4, columns, true);
const all = [head, ...parts, tail];
const buf = new Uint8Array(all.reduce((n, p) => n + p.length, 0));
let o = 0;
for (const p of all) { buf.set(p, o); o += p.length; }
writeFileSync(outFile, buf);
console.log(JSON.stringify({ columns, sections, nonEmpty, blockTypes: names.length, opaqueTypes: opac.reduce((a, b) => a + b, 0), out: outFile, bytes: buf.length }));
