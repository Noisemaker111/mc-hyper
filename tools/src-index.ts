// Whole-engine symbol index: a flat TSV over every class/field/method in a jar (or directory of jars),
// optionally deobfuscated through Mojang ProGuard mappings, so later tools answer "where is X" in <50ms
// instead of re-scanning bytecode. Zero JVM: jars are read with tools/lib/jar.ts and method shape hashes
// come from tools/map/bytecode.ts shapeHash.
// Mojang mapping files list the deobfuscated name first (`moj -> obf:` class lines, member lines indented
// under them); the parse below inverts them so obfuscated bytecode names resolve to human-readable ones.
import { existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { parseClass, zipEntries } from "./lib/jar.ts";
import { shapeHash } from "./map/bytecode.ts";

export type IndexRow = {
  symbol: string;
  kind: "class" | "method" | "field";
  owner: string;
  member: string;
  desc: string;
  jar: string;
  shapeHash: string;
};

export const INDEX_HEADER = "symbol\tkind\towner\tmember\tdesc\tjar\tshape_hash";

export type ProguardMappings = {
  /** obfuscated internal name (slash form) -> deobfuscated dotted name */
  classByObf: Map<string, string>;
  /** `${obfOwnerInternal}.${obfFieldName}` -> deobfuscated field name */
  fieldByObf: Map<string, string>;
  /** `${obfOwnerInternal}.${obfMethodName}${obfDesc}` -> deobfuscated method name */
  methodByObf: Map<string, string>;
};

const clean = (s: string) => s.replace(/[\t\r\n]+/g, " ").trim();
/** Dotted (mapping-file) type -> internal slash type, remapped through known classes when possible. */
function typeToInternal(descType: string, mojToObf: Map<string, string>): string {
  let prefix = "";
  let t = descType.trim();
  while (t.startsWith("...")) { prefix += "["; t = t.slice(3); }
  while (t.startsWith("[]")) { prefix += "["; t = t.slice(2); }
  while (t.endsWith("[]")) { prefix = "[" + prefix; t = t.slice(0, -2); }
  if (!t) return prefix + "Ljava/lang/Object;";
  const prim = { void: "V", boolean: "Z", byte: "B", char: "C", short: "S", int: "I", long: "J", float: "F", double: "D" }[t];
  if (prim) return prefix + prim;
  if (t.length === 1) return prefix + t;
  const obf = mojToObf.get(t);
  if (obf !== undefined) return `${prefix}L${obf};`;
  return `${prefix}L${t.replaceAll(".", "/")};`;
}

/** Parses Mojang ProGuard mappings (`moj -> obf:`), inverting to obfuscated -> deobfuscated lookups. */
export function parseProguardMappings(text: string): ProguardMappings {
  const classByObf = new Map<string, string>();
  const fieldByObf = new Map<string, string>();
  const methodByObf = new Map<string, string>();
  // First pass over class lines so member descriptors can be remapped moj-type -> obf-type.
  const mojToObf = new Map<string, string>();
  const lines = text.split(/\r?\n/);
  let curMoj = "";
  let curObfInternal = "";
  const memberLines: { mojOwner: string; obfOwner: string; line: string }[] = [];
  for (const raw of lines) {
    if (!raw.trim() || raw.trimStart().startsWith("#")) continue;
    if (!/^\s/.test(raw)) {
      const m = raw.match(/^(\S+)\s+->\s+(\S+):\s*$/);
      if (!m) continue;
      curMoj = m[1];
      curObfInternal = m[2].replaceAll(".", "/");
      classByObf.set(curObfInternal, curMoj);
      mojToObf.set(curMoj, curObfInternal);
    } else if (curMoj) {
      memberLines.push({ mojOwner: curMoj, obfOwner: curObfInternal, line: raw.trim() });
    }
  }
  for (const { obfOwner, line } of memberLines) {
    // Method: [range:]<returnType> <name>(<params>) -> <obfName>
    const mm = line.match(/^(?:\d+:\d+:)?(\S+)\s+([^\s(]+)\(([^)]*)\)\s+->\s+(\S+)$/);
    if (mm) {
      const [, retType, mojName, params, obfName] = mm;
      const paramTypes = params.trim() ? params.split(",").map((p) => typeToInternal(p, mojToObf)) : [];
      const obfDesc = `(${paramTypes.join("")})${typeToInternal(retType, mojToObf)}`;
      methodByObf.set(`${obfOwner}.${obfName}${obfDesc}`, mojName);
      continue;
    }
    // Field: <type> <name> -> <obfName>
    const fm = line.match(/^(\S+)\s+(\S+)\s+->\s+(\S+)$/);
    if (fm) fieldByObf.set(`${obfOwner}.${fm[3]}`, fm[2]);
  }
  return { classByObf, fieldByObf, methodByObf };
}

function codeBytesOf(attrs: { name: string; body: Buffer }[]): Buffer | undefined {
  const a = attrs.find((x) => x.name === "Code");
  if (!a) return undefined;
  const len = a.body.readUInt32BE(4);
  return a.body.subarray(8, 8 + len);
}

/** Indexes one class file's bytes. With mappings, `symbol` carries deobfuscated names while
 * `owner`/`member` keep the raw obfuscated names, so both spellings stay searchable. */
export function indexClassBytes(bytes: Buffer, jarName: string, mappings?: ProguardMappings): IndexRow[] {
  const cf = parseClass(bytes, { code: false });
  const jar = clean(jarName);
  const mojOwner = mappings?.classByObf.get(cf.name);
  const rows: IndexRow[] = [];
  rows.push({
    symbol: clean(mojOwner ?? cf.name),
    kind: "class",
    owner: clean(cf.name),
    member: clean(cf.name),
    desc: "",
    jar,
    shapeHash: "",
  });
  for (const f of cf.fields) {
    const mojName = mappings?.fieldByObf.get(`${cf.name}.${f.name}`);
    rows.push({
      symbol: clean(mojOwner ? `${mojOwner}.${mojName ?? f.name}` : `${cf.name}.${f.name}`),
      kind: "field",
      owner: clean(cf.name),
      member: clean(f.name),
      desc: clean(f.desc),
      jar,
      shapeHash: "",
    });
  }
  for (const m of cf.methods) {
    const mojName = mappings?.methodByObf.get(`${cf.name}.${m.name}${m.desc}`);
    const code = codeBytesOf(m.attrs);
    let hash = "";
    if (code) { try { hash = shapeHash(cf.cp, code); } catch { hash = ""; } }
    rows.push({
      symbol: clean(mojOwner ? `${mojOwner}.${mojName ?? m.name}` : `${cf.name}.${m.name}`),
      kind: "method",
      owner: clean(cf.name),
      member: clean(m.name),
      desc: clean(m.desc),
      jar,
      shapeHash: hash,
    });
  }
  return rows;
}

function cmpRow(a: IndexRow, b: IndexRow): number {
  for (const k of ["symbol", "kind", "owner", "member", "desc", "jar"] as const) {
    if (a[k] < b[k]) return -1;
    if (a[k] > b[k]) return 1;
  }
  return 0;
}

/** Deterministic sorted TSV (header + rows, trailing newline). */
export function formatIndexTsv(rows: IndexRow[]): string {
  const sorted = [...rows].sort(cmpRow);
  const lines = [INDEX_HEADER, ...sorted.map((r) => [r.symbol, r.kind, r.owner, r.member, r.desc, r.jar, r.shapeHash].map(clean).join("\t"))];
  return lines.join("\n") + "\n";
}

export type QueryOpts = { pattern: string; kind?: string; limit?: number };
export type QueryResult = { matches: IndexRow[]; total: number };

/** Case-insensitive substring lookup over symbol/owner/member, or /regex/ when wrapped in slashes. */
export function queryIndexTsv(tsv: string, opts: QueryOpts): QueryResult {
  const limit = opts.limit ?? 25;
  let test: (r: IndexRow) => boolean;
  const isRegex = opts.pattern.length > 1 && opts.pattern.startsWith("/") && opts.pattern.endsWith("/");
  if (isRegex) {
    const re = new RegExp(opts.pattern.slice(1, -1), "i");
    test = (r) => re.test(r.symbol) || re.test(r.owner) || re.test(r.member);
  } else {
    const needle = opts.pattern.toLowerCase();
    test = (r) => r.symbol.toLowerCase().includes(needle) || r.owner.toLowerCase().includes(needle) || r.member.toLowerCase().includes(needle);
  }
  const all: IndexRow[] = [];
  for (const line of tsv.split("\n")) {
    if (!line || line === INDEX_HEADER) continue;
    const [symbol = "", kind = "", owner = "", member = "", desc = "", jar = "", shapeHash = ""] = line.split("\t");
    if (kind !== "class" && kind !== "method" && kind !== "field") continue;
    const row: IndexRow = { symbol, kind, owner, member, desc, jar, shapeHash };
    if (opts.kind && kind !== opts.kind) continue;
    if (test(row)) all.push(row);
  }
  return { matches: all.slice(0, Math.max(0, limit)), total: all.length };
}

function collectJarFiles(target: string): string[] {
  const st = statSync(target);
  if (!st.isDirectory()) return [target];
  const out: string[] = [];
  const walk = (d: string) => {
    for (const name of readdirSync(d).sort()) {
      const p = join(d, name);
      if (statSync(p).isDirectory()) walk(p);
      else if (p.endsWith(".jar") || p.endsWith(".class")) out.push(p);
    }
  };
  walk(target);
  return out;
}

function indexJarBuffer(buf: Buffer, jarLabel: string, mappings: ProguardMappings | undefined, rows: IndexRow[]): void {
  for (const e of zipEntries(buf)) {
    if (e.name.endsWith(".class")) {
      try { rows.push(...indexClassBytes(e.read(), jarLabel, mappings)); } catch { /* unparsable entry: skip it, index the rest */ }
    } else if (e.name.endsWith(".jar")) {
      // Bundler / fat jars nest their payload jars; recurse so the real classes are indexed too.
      try { indexJarBuffer(e.read(), `${jarLabel}!${e.name}`, mappings, rows); } catch { /* skip unreadable nested jar */ }
    }
  }
}

function buildIndex(target: string, mappings: ProguardMappings | undefined): IndexRow[] {
  const rows: IndexRow[] = [];
  for (const file of collectJarFiles(target)) {
    const label = basename(file);
    if (file.endsWith(".class")) {
      rows.push(...indexClassBytes(readFileSync(file), label, mappings));
    } else {
      indexJarBuffer(readFileSync(file), label, mappings, rows);
    }
  }
  return rows;
}

function parseFlags(args: string[], valueFlags: string[], boolFlags: string[]): { pos: string[]; vals: Map<string, string>; bools: Set<string> } | null {
  const pos: string[] = [];
  const vals = new Map<string, string>();
  const bools = new Set<string>();
  for (let i = 0; i < args.length; i++) {
    const a = args[i];
    if (valueFlags.includes(a)) {
      const v = args[++i];
      if (v === undefined) return null;
      vals.set(a, v);
    } else if (boolFlags.includes(a)) {
      bools.add(a);
    } else if (a.startsWith("-")) {
      return null;
    } else {
      pos.push(a);
    }
  }
  return { pos, vals, bools };
}

const usage = "usage: bun tools/src-index.ts build <jar-or-dir> [--mappings <mojang.txt>] [--out <path.tsv>] [--json]\n" +
  "       bun tools/src-index.ts query <pattern> [--index <path.tsv>] [--kind <class|method|field>] [--limit N] [--json]";

function main(): void {
  const [cmd, ...rest] = process.argv.slice(2);
  if (cmd === "build") {
    const parsed = parseFlags(rest, ["--mappings", "--out"], ["--json", "-h", "--help"]);
    if (!parsed || parsed.pos.length !== 1 || parsed.bools.has("-h") || parsed.bools.has("--help")) {
      console.error(usage);
      process.exit(2);
    }
    const target = parsed.pos[0];
    const out = parsed.vals.get("--out") ?? ".runs/index.tsv";
    const asJson = parsed.bools.has("--json");
    if (!existsSync(target)) { console.error(`not found: ${target}`); process.exit(1); }
    const mapsText = parsed.vals.get("--mappings");
    let mappings: ProguardMappings | undefined;
    if (mapsText !== undefined) {
      if (!existsSync(mapsText)) { console.error(`not found: ${mapsText}`); process.exit(1); }
      mappings = parseProguardMappings(readFileSync(mapsText, "utf8"));
    }
    const t0 = performance.now();
    const rows = buildIndex(target, mappings);
    const elapsedMs = Math.round(performance.now() - t0);
    mkdirSync(dirname(out) || ".", { recursive: true });
    writeFileSync(out, formatIndexTsv(rows));
    const classes = rows.filter((r) => r.kind === "class").length;
    const methods = rows.filter((r) => r.kind === "method").length;
    const fields = rows.filter((r) => r.kind === "field").length;
    if (asJson) console.log(JSON.stringify({ classes, methods, fields, out, elapsedMs }));
    else console.log(`indexed classes=${classes} methods=${methods} fields=${fields} out=${out} elapsedMs=${elapsedMs}`);
    return;
  }
  if (cmd === "query") {
    const parsed = parseFlags(rest, ["--index", "--kind", "--limit"], ["--json", "-h", "--help"]);
    if (!parsed || parsed.pos.length !== 1 || parsed.bools.has("-h") || parsed.bools.has("--help")) {
      console.error(usage);
      process.exit(2);
    }
    const kind = parsed.vals.get("--kind");
    if (kind !== undefined && kind !== "class" && kind !== "method" && kind !== "field") {
      console.error(`invalid --kind ${kind}\n${usage}`);
      process.exit(2);
    }
    let limit = 25;
    const limitText = parsed.vals.get("--limit");
    if (limitText !== undefined) {
      limit = Number(limitText);
      if (!Number.isInteger(limit) || limit < 0) { console.error(`invalid --limit ${limitText}`); process.exit(2); }
    }
    const indexPath = parsed.vals.get("--index") ?? ".runs/index.tsv";
    if (!existsSync(indexPath)) { console.error(`not found: ${indexPath}`); process.exit(1); }
    let result: QueryResult;
    try {
      result = queryIndexTsv(readFileSync(indexPath, "utf8"), { pattern: parsed.pos[0], kind, limit });
    } catch (e) {
      console.error(`invalid pattern: ${(e as Error).message}`);
      process.exit(2);
    }
    if (parsed.bools.has("--json")) {
      console.log(JSON.stringify({ pattern: parsed.pos[0], total: result.total, matches: result.matches }));
    } else {
      const lines = result.matches.map((r) => `${r.symbol} ${r.kind} ${r.owner}#${r.member} ${r.desc}`.slice(0, 180));
      lines.push(result.total > limit ? `matches=${result.total} shown=${limit}` : `matches=${result.total}`);
      console.log(lines.join("\n"));
    }
    return;
  }
  console.error(usage);
  process.exit(2);
}

if (import.meta.main) main();
