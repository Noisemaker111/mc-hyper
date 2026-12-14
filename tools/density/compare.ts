// compare.ts: diffs two terrain noise-fill dumps in the format DensityBench.java
// --dump writes (one little-endian u16 per block position + a <dump>.names.txt sidecar,
// one block registry name per line, line N = index N), resolving indices through each
// side's own name table — the two writers need not assign indices in the same order.
// Comparison is by block name (state properties are not in the format).
//
//   bun tools/density/compare.ts <a.dump> <b.dump> [--size 32] [--min-y -64] [--height 384]
//                                [--a-names <file>] [--b-names <file>]
//
// Position order (must match the writers): chunks x-major then z (chunk index
// cx*size+cz, world x/z ranges starting at 0), sections bottom-to-top, then y, z, x
// within a section. Prints total mismatches, mismatched positions per chunk, and the
// first mismatch with world coordinates and both block names. Exit 0 = identical,
// 1 = mismatches found, 2 = usage/IO/format error.
import { readFileSync } from "node:fs";

function fail(msg: string): never {
  console.error(`compare: ${msg}`);
  process.exit(2);
}

const args = process.argv.slice(2);
const opts: Record<string, string> = {};
const positionals: string[] = [];
for (let i = 0; i < args.length; i++) {
  const a = args[i];
  if (a.startsWith("--")) {
    if (i + 1 >= args.length) fail(`${a} needs a value`);
    opts[a.slice(2)] = args[++i];
  } else positionals.push(a);
}
if (positionals.length !== 2) fail("usage: compare.ts <a.dump> <b.dump> [--size N] [--min-y N] [--height N] [--a-names f] [--b-names f]");

const minY = opts["min-y"] !== undefined ? Number(opts["min-y"]) : -64;
const height = opts["height"] !== undefined ? Number(opts["height"]) : 384;
if (!Number.isInteger(minY) || !Number.isInteger(height) || height <= 0 || height % 16 !== 0)
  fail(`bad --min-y/--height (minY=${opts["min-y"]}, height=${opts["height"]})`);
const sectionsPerChunk = height / 16;
const perChunk = sectionsPerChunk * 16 * 16 * 16;

function loadDump(path: string, namesOverride: string | undefined): { ids: Uint16Array; names: string[] } {
  let buf: Buffer;
  try { buf = readFileSync(path); } catch (e) { fail(`cannot read ${path}: ${(e as Error).message}`); }
  if (buf!.length % 2 !== 0) fail(`${path}: odd byte length ${buf!.length} (want u16 stream)`);
  const namesPath = namesOverride ?? `${path}.names.txt`;
  let text: string;
  try { text = readFileSync(namesPath, "utf8"); } catch (e) { fail(`cannot read name table ${namesPath}: ${(e as Error).message}`); }
  const names = text!.split("\n");
  if (names.length && names[names.length - 1] === "") names.pop();
  if (names.length === 0) fail(`${namesPath}: empty name table`);
  const ids = new Uint16Array(buf!.length / 2);
  for (let i = 0; i < ids.length; i++) ids[i] = buf![2 * i] | (buf![2 * i + 1] << 8);
  return { ids, names };
}

const a = loadDump(positionals[0], opts["a-names"]);
const b = loadDump(positionals[1], opts["b-names"]);
if (a.ids.length !== b.ids.length) fail(`length mismatch: ${positionals[0]} has ${a.ids.length} entries, ${positionals[1]} has ${b.ids.length}`);
if (a.ids.length % perChunk !== 0) fail(`${a.ids.length} entries is not a whole number of ${perChunk}-entry chunks (height ${height})`);
const chunks = a.ids.length / perChunk;
let size: number;
if (opts["size"] !== undefined) {
  size = Number(opts["size"]);
  if (!Number.isInteger(size) || size * size !== chunks) fail(`--size ${opts["size"]} implies ${size * size} chunks, dump has ${chunks}`);
} else {
  size = Math.sqrt(chunks);
  if (!Number.isInteger(size)) fail(`cannot derive --size: ${chunks} chunks is not a square; pass --size`);
}

let mismatches = 0;
const perChunkCount = new Map<number, number>();
let first: string | undefined;
const describe = (index: number): string => {
  const chunkIndex = Math.floor(index / perChunk);
  const cx = Math.floor(chunkIndex / size);
  const cz = chunkIndex % size;
  const local = index % perChunk;
  const section = Math.floor(local / 4096);
  const rem = local % 4096;
  // within-section order is y, then z, then x (x innermost): offset = y*256 + z*16 + x
  const wy = minY + section * 16 + Math.floor(rem / 256);
  const wz = cz * 16 + Math.floor((rem % 256) / 16);
  const wx = cx * 16 + (rem % 16);
  return `index=${index} chunk=(${cx},${cz}) block=(${wx},${wy},${wz})`;
};

for (let i = 0; i < a.ids.length; i++) {
  const an = a.names[a.ids[i]];
  const bn = b.names[b.ids[i]];
  if (an === undefined) fail(`${positionals[0]} index ${i} uses id ${a.ids[i]} but its name table has ${a.names.length} entries`);
  if (bn === undefined) fail(`${positionals[1]} index ${i} uses id ${b.ids[i]} but its name table has ${b.names.length} entries`);
  if (an !== bn) {
    mismatches++;
    const chunkIndex = Math.floor(i / perChunk);
    perChunkCount.set(chunkIndex, (perChunkCount.get(chunkIndex) ?? 0) + 1);
    if (first === undefined) first = `first_mismatch ${describe(i)} a=${an} b=${bn}`;
  }
}

console.log(`compare size=${size} entries=${a.ids.length} chunks=${chunks} names_a=${a.names.length} names_b=${b.names.length}`);
console.log(`mismatches=${mismatches} chunks_with_mismatches=${perChunkCount.size}/${chunks}`);
for (const [chunkIndex, n] of [...perChunkCount.entries()].sort((x, y) => x[0] - y[0])) {
  console.log(`chunk cx=${Math.floor(chunkIndex / size)} cz=${chunkIndex % size} mismatches=${n}`);
}
console.log(first ?? "first_mismatch none");
process.exit(mismatches === 0 ? 0 : 1);
