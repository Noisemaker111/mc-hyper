// Where blood-jvm's own CPU time goes. Run the VM (built with `--symbols`) with `BLOOD_JVM_PROFILE=<file>`; it
// samples every millisecond of CPU (`blood-jvm/sampler.c`). Then:
//   bun tools/jvm-profile.ts <blood-jvm binary> <file> [top N] [regex]
// prints the share of samples per VM function where the sample landed (self), the same with the library code it called
// (map probes, copies, frees) charged to it, per function anywhere on the sampled
// frame chain (total), and per caller of compiled Java code. Addresses in anonymous executable memory are compiled
// Java code ("[compiled]"). With a regex, it also prints the caller chains of the functions it matches.
import { existsSync, readFileSync, realpathSync, writeFileSync, mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { spawnSync } from "node:child_process";

const [bin, file, topArg, focusArg] = process.argv.slice(2);
const focus = focusArg ? new RegExp(focusArg) : undefined;
if (!bin || !file) {
  console.error("usage: bun tools/jvm-profile.ts <blood-jvm binary built with --symbols> <profile file> [top N]");
  process.exit(2);
}
const top = Number(topArg ?? 40);
const DEPTH = 16;
const raw = readFileSync(file);
const words = new BigUint64Array(raw.buffer, raw.byteOffset, Math.floor(raw.byteLength / 8));
const samples = Math.floor(words.length / DEPTH);
if (samples === 0) throw new Error(`${file} holds no samples: was BLOOD_JVM_PROFILE set and did the VM exit or get SIGTERM?`);

type Range = { lo: bigint; hi: bigint; off: bigint; path: string; exec: boolean };
const maps: Range[] = readFileSync(`${file}.maps`, "utf8").split("\n").filter(Boolean).map((line) => {
  const [range, perms, off, , , path = ""] = line.split(/\s+/);
  const [lo, hi] = range.split("-").map((h) => BigInt(`0x${h}`));
  return { lo, hi, off: BigInt(`0x${off}`), path, exec: perms.includes("x") };
});
const realBin = realpathSync(bin);
const binMaps = maps.filter((m) => m.path === realBin);
if (binMaps.length === 0) throw new Error(`${realBin} is not in ${file}.maps: profile a run of this same binary`);
const base = binMaps.reduce((a, m) => (m.lo - m.off < a ? m.lo - m.off : a), binMaps[0].lo - binMaps[0].off);

const nm = spawnSync("nm", ["-n", "-C", bin], { maxBuffer: 1 << 28 }).stdout.toString();
const syms = nm.split("\n").map((l) => l.match(/^([0-9a-f]+) [tTwW] (.*)$/)).filter(Boolean)
  .map((m) => ({ at: BigInt(`0x${m![1]}`), name: m![2].replace(/_[0-9a-f]{32}$/, "") }));
if (syms.length === 0) throw new Error(`${bin} has no symbols: build it with \`blood build ... --symbols\``);

// Compiled methods (`<file>.jit`): start, size, name, and where each instruction's code starts.
type Jit = { lo: bigint; hi: bigint; name: string; pcs: [number, number][] };
const jits: Jit[] = existsSync(`${file}.jit`) ? readFileSync(`${file}.jit`, "utf8").split("\n").filter((l) => /^[0-9a-f]+ [0-9a-f]+ /.test(l)).map((line) => {
  const [start, size, name, ...rest] = line.split(" ");
  const lo = BigInt(`0x${start}`);
  const pcs = rest.map((p) => p.split(":")).map(([pc, off]) => [Number(pc), parseInt(off, 16)] as [number, number]).sort((a, b) => a[1] - b[1]);
  return { lo, hi: lo + BigInt(`0x${size}`), name, pcs };
}).sort((a, b) => (a.lo < b.lo ? -1 : 1)) : [];
function jitAt(addr: bigint): { name: string; pc: number } | undefined {
  let lo = 0, hi = jits.length - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (jits[mid].lo <= addr) lo = mid; else hi = mid - 1;
  }
  const j = jits[lo];
  if (!j || addr < j.lo || addr >= j.hi) return undefined;
  const off = Number(addr - j.lo);
  let pc = -1;
  for (const [p, o] of j.pcs) { if (o <= off) pc = p; else break; }
  return { name: j.name, pc };
}

const cache = new Map<bigint, string>();
function name(addr: bigint): string {
  const hit = cache.get(addr);
  if (hit) return hit;
  let out = "[unknown]";
  const m = maps.find((r) => addr >= r.lo && addr < r.hi);
  if (m && m.path === realBin) {
    const rel = addr - base;
    let lo = 0, hi = syms.length - 1;
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1;
      if (syms[mid].at <= rel) lo = mid; else hi = mid - 1;
    }
    out = syms[lo].at <= rel ? syms[lo].name : "[binary]";
  } else if (m && m.exec && (m.path === "" || m.path.startsWith("["))) out = "[compiled]";
  else if (m) out = `[${m.path.split("/").pop()}]`;
  cache.set(addr, out);
  return out;
}

const own = new Map<string, number>(), ownCaller = new Map<string, number>();
const vmName = (n: string) => n.startsWith("blood$") && !n.startsWith("blood$std.");
const short = (n: string) => n.replace(/^blood\$/, "").replace(/[_$][0-9a-f]{20,}.*$/, "");
const self = new Map<string, number>(), total = new Map<string, number>(), compiledCaller = new Map<string, number>();
const byMethod = new Map<string, number>(), byPc = new Map<string, number>(), chains = new Map<string, number>();
const hotRip = new Map<bigint, number>();
const bump = (map: Map<string, number>, k: string) => map.set(k, (map.get(k) ?? 0) + 1);
for (let s = 0; s < samples; s++) {
  const row = words.subarray(s * DEPTH, s * DEPTH + DEPTH);
  const names: string[] = [];
  for (const a of row) if (a !== 0n) names.push(name(a));
  bump(self, names[0]);
  const at0 = names[0] === "[compiled]" ? 0 : names.findIndex(vmName);
  bump(own, at0 < 0 ? names[0] : short(names[at0]));
  if (at0 > 0) bump(ownCaller, `${short(names[at0])} -> ${short(names[at0 - 1])}`);
  if (focus && focus.test(names[0])) bump(chains, names.slice(0, 5).map((n) => n.replace(/^blood\$jvm_jvm\./, "").replace(/[_$][0-9a-f]{20,}.*$/, "")).join(" < "));
  for (const n of new Set(names)) bump(total, n);
  if (names[0] === "[compiled]") {
    bump(compiledCaller, names.find((n) => n !== "[compiled]") ?? "[none]");
    const at = jitAt(row[0]);
    hotRip.set(row[0], (hotRip.get(row[0]) ?? 0) + 1);
    bump(byMethod, at ? at.name : "[not in the map]");
    if (at) bump(byPc, `${at.name} pc ${at.pc}`);
  }
}
const show = (title: string, map: Map<string, number>) => {
  console.log(`\n${title}`);
  for (const [k, v] of [...map].sort((a, b) => b[1] - a[1]).slice(0, top))
    console.log(`${((100 * v) / samples).toFixed(1).padStart(6)}%  ${k}`);
};
console.log(`${samples} samples (${(samples / 1000).toFixed(1)} CPU s)`);
show("self", self);
show("self, with the library code it calls", own);
show("library code, by the VM function that calls it", ownCaller);
show("total (on the frame chain)", total);
show("compiled code, by the first VM function under it", compiledCaller);
if (focus) show(`caller chains of ${focus}`, chains);
if (jits.length) {
  show("compiled code, by method", byMethod);
  show("compiled code, by method and the instruction whose code the sample is in", byPc);
}

// With `<file>.code` (the compiled bytes), the hottest compiled methods disassembled, samples per instruction.
if (existsSync(`${file}.code`)) {
  const code = readFileSync(`${file}.code`);
  const blobs: { lo: bigint; bytes: Buffer }[] = [];
  for (let at = 0; at + 16 <= code.length;) {
    const lo = code.readBigUInt64LE(at), size = Number(code.readBigUInt64LE(at + 8));
    blobs.push({ lo, bytes: code.subarray(at + 16, at + 16 + size) });
    at += 16 + size;
  }
  const dir = mkdtempSync(`${tmpdir()}/jvm-profile-`);
  for (const [name] of [...byMethod].sort((a, b) => b[1] - a[1]).slice(0, Number(process.env.JVM_PROFILE_DISASM ?? 0))) {
    const j = jits.find((x) => x.name === name);
    const blob = j && blobs.find((b) => b.lo === j.lo);
    if (!j || !blob) continue;
    writeFileSync(`${dir}/code.bin`, blob.bytes);
    const asm = spawnSync("objdump", ["-D", "-b", "binary", "-mi386:x86-64", `--adjust-vma=0x${j.lo.toString(16)}`, `${dir}/code.bin`]).stdout.toString();
    console.log(`\n${name}: samples per instruction (only instructions with samples, and their neighbours)`);
    const lines = asm.split("\n").filter((l) => /^\s+[0-9a-f]+:/.test(l));
    const counts = lines.map((l) => hotRip.get(BigInt(`0x${l.trim().split(":")[0]}`)) ?? 0);
    lines.forEach((l, i) => {
      if (counts.slice(Math.max(0, i - 2), i + 3).some((c) => c > 0)) console.log(`${String(counts[i] || "").padStart(6)} ${l.trim().replace(/\s+/g, " ")}`);
    });
  }
}
