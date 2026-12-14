#!/usr/bin/env bun
// Look at server map rows the way a reviewer checks them: the row's facts and its method's bytecode, every
// instruction with its loop depth, the matched instruction marked.
//
//   bun tools/map/inspect.ts map/<corpus>.jsonl --mods <mods-dir> [--finder F1] [--random N --seed S | --top N | --class <text>] [--brief]
//
// --random draws N rows with a seeded shuffle (the same seed gives the same rows); --top takes the highest scores
// (F1: loop depth x list growth). --brief prints only the facts and the invokes around the match.
import { readFileSync, existsSync } from "node:fs";
import { join } from "node:path";
import { zipEntries, parseClass, type ClassFile } from "../lib/jar.ts";
import { analyzeMethod, cfg, insnLength } from "./bytecode.ts";
import type { Row } from "./corpus.ts";

const args = process.argv.slice(2);
const opt = (k: string) => { const i = args.indexOf(k); return i >= 0 ? args[i + 1] : undefined; };
const file = args.find((a, i) => !a.startsWith("--") && !(args[i - 1] ?? "").startsWith("--"));
const mods = opt("--mods");
if (!file || !mods || !existsSync(file) || !existsSync(mods)) {
  console.error("usage: bun tools/map/inspect.ts <rows.jsonl> --mods <mods-dir> [--finder F1] [--random N --seed S | --top N | --class <text>] [--brief]");
  process.exit(2);
}
let rows: Row[] = readFileSync(file, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l));
if (opt("--finder")) rows = rows.filter((r) => r.finder === opt("--finder"));
if (opt("--class")) rows = rows.filter((r) => r.where.class.includes(opt("--class")!));
if (opt("--top")) rows = [...rows].sort((a, b) => b.score - a.score || a.where.class.localeCompare(b.where.class)).slice(0, Number(opt("--top")));
if (opt("--random")) {
  let s = Number(opt("--seed") ?? 1) >>> 0;
  const rnd = () => ((s = (Math.imul(s, 1664525) + 1013904223) >>> 0) / 2 ** 32);
  const a = [...rows];
  for (let i = a.length - 1; i > 0; i--) { const j = Math.floor(rnd() * (i + 1)); [a[i], a[j]] = [a[j], a[i]]; }
  rows = a.slice(0, Number(opt("--random")));
}

const jarCache = new Map<string, Map<string, Buffer>>();
function classBytes(r: Row): Buffer | undefined {
  const key = `${r.jar.file}!${r.jar.nested ?? ""}`;
  let m = jarCache.get(key);
  if (!m) {
    let entries = zipEntries(readFileSync(join(mods!, r.jar.file)));
    if (r.jar.nested) { const e = entries.find((x) => x.name === r.jar.nested); entries = e ? zipEntries(e.read()) : []; }
    m = new Map(entries.filter((e) => e.name.endsWith(".class")).map((e) => [e.name.slice(0, -6), e.read()]));
    jarCache.set(key, m);
  }
  return m.get(r.where.class);
}

const NAMES = "nop aconst_null iconst_m1 iconst_0 iconst_1 iconst_2 iconst_3 iconst_4 iconst_5 lconst_0 lconst_1 fconst_0 fconst_1 fconst_2 dconst_0 dconst_1 bipush sipush ldc ldc_w ldc2_w iload lload fload dload aload iload_0 iload_1 iload_2 iload_3 lload_0 lload_1 lload_2 lload_3 fload_0 fload_1 fload_2 fload_3 dload_0 dload_1 dload_2 dload_3 aload_0 aload_1 aload_2 aload_3 iaload laload faload daload aaload baload caload saload istore lstore fstore dstore astore istore_0 istore_1 istore_2 istore_3 lstore_0 lstore_1 lstore_2 lstore_3 fstore_0 fstore_1 fstore_2 fstore_3 dstore_0 dstore_1 dstore_2 dstore_3 astore_0 astore_1 astore_2 astore_3 iastore lastore fastore dastore aastore bastore castore sastore pop pop2 dup dup_x1 dup_x2 dup2 dup2_x1 dup2_x2 swap iadd ladd fadd dadd isub lsub fsub dsub imul lmul fmul dmul idiv ldiv fdiv ddiv irem lrem frem drem ineg lneg fneg dneg ishl lshl ishr lshr iushr lushr iand land ior lor ixor lxor iinc i2l i2f i2d l2i l2f l2d f2i f2l f2d d2i d2l d2f i2b i2c i2s lcmp fcmpl fcmpg dcmpl dcmpg ifeq ifne iflt ifge ifgt ifle if_icmpeq if_icmpne if_icmplt if_icmpge if_icmpgt if_icmple if_acmpeq if_acmpne goto jsr ret tableswitch lookupswitch ireturn lreturn freturn dreturn areturn return getstatic putstatic getfield putfield invokevirtual invokespecial invokestatic invokeinterface invokedynamic new newarray anewarray arraylength athrow checkcast instanceof monitorenter monitorexit wide multianewarray ifnull ifnonnull goto_w jsr_w".split(" ");
const short = (s: string) => s.replace(/(^|[(;L])([a-z0-9_$]+\/)+/g, "$1");

function disasm(cf: ClassFile, r: Row, brief: boolean): string[] {
  const m = cf.methods.find((x) => x.name === r.where.method && x.desc === r.where.desc);
  if (!m?.code) return ["  (method has no code)"];
  const code = m.code.bytes, cp = cf.cp;
  const g = cfg(code, m.code.handlers);
  const out: string[] = [];
  for (let pc = 0; pc < code.length; pc += insnLength(code, pc)) {
    const op = code[pc];
    const b = g.blocks[g.blockAt[pc] >= 0 ? g.blockAt[pc] : 0];
    let arg = "";
    if ((op >= 178 && op <= 185)) { const x = cp.ref(code.readUInt16BE(pc + 1)); arg = `${short(x.owner)}.${x.name}${short(x.desc)}`; }
    else if (op === 186) { const x = cp.indy(code.readUInt16BE(pc + 1)); arg = `${x.name}${short(x.desc)}`; }
    else if (op === 187 || op === 189 || op === 192 || op === 193) arg = short(cp.name(code.readUInt16BE(pc + 1)));
    else if ((op >= 153 && op <= 168) || op === 198 || op === 199) arg = String(pc + code.readInt16BE(pc + 1));
    else if (op === 18) arg = cp.constant(code[pc + 1]).slice(0, 40);
    else if (op === 19 || op === 20) arg = cp.constant(code.readUInt16BE(pc + 1)).slice(0, 40);
    else if ((op >= 21 && op <= 25) || (op >= 54 && op <= 58)) arg = String(code[pc + 1]);
    else if (op === 132) arg = `${code[pc + 1]} ${code.readInt8(pc + 2)}`;
    const mark = pc === r.where.pc ? ">>" : "  ";
    if (brief && !(op >= 182 && op <= 186) && !(op >= 153 && op <= 167) && pc !== r.where.pc) continue;
    out.push(`  ${mark}${"|".repeat(b.depth).padEnd(3)} ${String(pc).padStart(4)}: ${NAMES[op]} ${arg}`);
  }
  return out;
}

for (const r of rows) {
  console.log(`\n=== ${r.finder} ${r.jar.modId} ${r.jar.version} ${r.where.class}.${r.where.method}${short(r.where.desc)} @${r.where.pc} score ${r.score}`);
  console.log(`    ${JSON.stringify(r.facts)}`);
  const b = classBytes(r);
  if (!b) { console.log("  (class not found in jar)"); continue; }
  const cf = parseClass(b);
  for (const l of disasm(cf, r, args.includes("--brief"))) console.log(l);
  void analyzeMethod;
}
