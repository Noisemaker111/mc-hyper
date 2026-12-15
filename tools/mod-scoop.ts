#!/usr/bin/env bun
// <1s, $0 IR scoop for one mod artifact: a jar, a class file, or a Java source file.
//   bun tools/mod-scoop.ts <path.jar|path.class|path.java> [--class <substr>] [--method <name>] [--map <map.jsonl>] [--json]
// Default output is compact (at most 2 KB); --json prints the full record. Unknown flags exit 2.
// Structural only: every fact is read from the artifact itself, never from a name list.
import { readFileSync } from "node:fs";
import { basename } from "node:path";
import { zipEntries, parseClass, type ClassFile } from "./lib/jar.ts";
import { analyzeMethod, shapeHash, prescan } from "./map/bytecode.ts";
import { modIdentity } from "./map/jarscan.ts";

export type MapRowLike = {
  finder?: string;
  status?: string;
  where?: { class?: string; method?: string; shapeHash?: string; desc?: string };
  [k: string]: unknown;
};

export type ScoopOpts = {
  classFilter?: string;
  method?: string;
  mapRows?: MapRowLike[];
  fileName?: string;
};

export type MethodScoop = {
  className: string;
  name: string;
  desc: string;
  signature: string;
  shapeHash: string | null;
  loops: number;
  invokes: string[];
  invokesCount: number;
  codeLength: number;
  mapMatches: number;
};

export type ClassScoop = {
  className: string;
  superName: string | null;
  interfaces: string[];
  methods: number;
  fields: number;
  externalPackages: string[];
  mixinAnnotated: boolean;
  filteredMethods: MethodScoop[];
};

export type JarScoop = {
  kind: "jar";
  file: string;
  modId: string;
  version: string;
  loader: string;
  classes: number;
  methods: number;
  mixinConfigs: string[];
  nestedJars: number;
  externalPackages: string[];
  filteredMethods: MethodScoop[];
  filteredClasses: ClassScoop[];
};

export type ClassBytesScoop = {
  kind: "class";
  file: string;
  className: string;
  superName: string | null;
  interfaces: string[];
  methods: number;
  fields: number;
  externalPackages: string[];
  filteredMethods: MethodScoop[];
};

export type JavaTypeDecl = { kind: string; name: string; annotations: string[] };
export type JavaMethod = {
  name: string;
  owner: string | null;
  signature: string;
  params: string;
  annotations: string[];
  loops: number;
  patterns: { contains: number; indexOf: number; remove: number; add: number };
};
export type JavaScoop = {
  kind: "java";
  file: string;
  pkg: string | null;
  imports: string[];
  types: JavaTypeDecl[];
  annotations: string[];
  methods: JavaMethod[];
  filteredMethods: JavaMethod[];
  patterns: { loops: number; contains: number; indexOf: number; remove: number; add: number };
};

const uniq = (xs: string[]): string[] => [...new Set(xs)];
const normWs = (s: string): string => s.replace(/\s+/g, " ").trim();

function packageOf(owner: string): string {
  const i = owner.lastIndexOf("/");
  return i >= 0 ? owner.slice(0, i) : owner;
}

function typesInDescriptor(desc: string): string[] {
  return [...desc.matchAll(/L([\w/$]+);/g)].map((m) => m[1]);
}

/** Descriptors in the constant pool that name an annotation type ending in Mixin (structural suffix check). */
function annotationDescriptors(cf: ClassFile): string[] {
  const out: string[] = [];
  for (let i = 1; i < cf.cp.tags.length; i++) {
    if (cf.cp.tags[i] !== 1) continue;
    let s: string;
    try { s = cf.cp.utf8(i); } catch { continue; }
    if (/^L[\w/$]+;$/.test(s)) out.push(s);
  }
  return out;
}

function isMixinAnnotated(cf: ClassFile): boolean {
  return annotationDescriptors(cf).some((d) => d === "LMixin;" || d.endsWith("/Mixin;"));
}

function externalPackagesOf(cf: ClassFile, top = 8): string[] {
  const counts = new Map<string, number>();
  const bump = (owner: string) => { const p = packageOf(owner); counts.set(p, (counts.get(p) ?? 0) + 1); };
  if (cf.superName) bump(cf.superName);
  for (const i of cf.interfaces) bump(i);
  for (const f of cf.fields) for (const t of typesInDescriptor(f.desc)) bump(t);
  for (const m of cf.methods) {
    for (const t of typesInDescriptor(m.desc)) bump(t);
    if (!m.code) continue;
    try {
      const pre = prescan(cf.cp, m.code.bytes, cf.bootstraps);
      for (const c of pre.calls) bump(c.owner);
    } catch { /* keep whatever was collected */ }
  }
  return [...counts.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0])).slice(0, top).map(([p]) => p);
}

export function matchMapRows(rows: MapRowLike[] | undefined, className: string, method: string, hash: string | null): MapRowLike[] {
  if (!rows?.length) return [];
  return rows.filter((r) => {
    const w = r.where;
    if (!w) return false;
    if (w.class !== className) return false;
    if (w.method !== method) return false;
    if (hash && w.shapeHash && w.shapeHash !== hash) return false;
    return true;
  });
}

function scoopMethod(cf: ClassFile, m: ClassFile["methods"][number], opts: ScoopOpts): MethodScoop {
  let hash: string | null = null;
  let loops = 0;
  let invokes: string[] = [];
  let invokesCount = 0;
  if (m.code) {
    try { hash = shapeHash(cf.cp, m.code.bytes); } catch { hash = null; }
    try {
      const facts = analyzeMethod(cf, m);
      if (facts) {
        loops = facts.loops.length;
        invokesCount = facts.invokes.length;
        invokes = facts.invokes.slice(0, 20).map((v) => `${v.owner}.${v.name}${v.desc}`);
      }
    } catch {
      try {
        const pre = prescan(cf.cp, m.code.bytes, cf.bootstraps);
        invokesCount = pre.calls.length;
        loops = pre.loops ? 1 : 0;
        invokes = pre.calls.slice(0, 20).map((c) => `${c.owner}.${c.name}${c.desc}`);
      } catch { /* leave zeroes */ }
    }
  }
  return {
    className: cf.name,
    name: m.name,
    desc: m.desc,
    signature: `${m.name}${m.desc}`,
    shapeHash: hash,
    loops,
    invokes,
    invokesCount,
    codeLength: m.code?.bytes.length ?? 0,
    mapMatches: matchMapRows(opts.mapRows, cf.name, m.name, hash).length,
  };
}

function classMatches(cf: ClassFile, opts: ScoopOpts): boolean {
  return !opts.classFilter || cf.name.includes(opts.classFilter);
}

function filteredMethodsOf(cf: ClassFile, opts: ScoopOpts): MethodScoop[] {
  if (!classMatches(cf, opts)) return [];
  const ms = opts.method ? cf.methods.filter((m) => m.name === opts.method) : cf.methods;
  return ms.map((m) => scoopMethod(cf, m, opts));
}

/** Pure scoop of one compiled class file's bytes. */
export function scoopClassBytes(buf: Buffer, opts: ScoopOpts = {}): ClassBytesScoop {
  const cf = parseClass(buf);
  return {
    kind: "class",
    file: opts.fileName ?? cf.name,
    className: cf.name,
    superName: cf.superName,
    interfaces: [...cf.interfaces],
    methods: cf.methods.length,
    fields: cf.fields.length,
    externalPackages: externalPackagesOf(cf),
    filteredMethods: filteredMethodsOf(cf, opts),
  };
}

/** Pure scoop of one jar's bytes (stored or deflated entries, as jars are produced). */
export function scoopJarBytes(buf: Buffer, opts: ScoopOpts = {}): JarScoop {
  const file = opts.fileName ?? "input.jar";
  const entries = zipEntries(buf);
  const base = basename(file).replace(/\.jar$/, "");
  const id = modIdentity(entries, base);
  const mixinConfigs = entries.filter((e) => e.name.endsWith(".mixins.json")).map((e) => e.name);
  const nestedJars = entries.filter((e) => e.name.endsWith(".jar") && e.name !== file).length;
  const classes: ClassFile[] = [];
  const pkgCounts = new Map<string, number>();
  const bumpPkg = (p: string) => pkgCounts.set(p, (pkgCounts.get(p) ?? 0) + 1);
  for (const e of entries) {
    if (!e.name.endsWith(".class") || e.name.startsWith("META-INF/") || e.name.endsWith("module-info.class") || e.name.endsWith("package-info.class")) continue;
    let cf: ClassFile;
    try { cf = parseClass(e.read()); } catch { continue; }
    classes.push(cf);
    for (const p of externalPackagesOf(cf, 64)) bumpPkg(p);
  }
  const wantsFilter = !!(opts.classFilter || opts.method);
  const filteredClasses: ClassScoop[] = [];
  const filteredMethods: MethodScoop[] = [];
  if (wantsFilter) {
    for (const cf of classes) {
      if (!classMatches(cf, opts)) continue;
      const fm = filteredMethodsOf(cf, opts);
      filteredMethods.push(...fm);
      filteredClasses.push({
        className: cf.name,
        superName: cf.superName,
        interfaces: [...cf.interfaces],
        methods: cf.methods.length,
        fields: cf.fields.length,
        externalPackages: externalPackagesOf(cf),
        mixinAnnotated: isMixinAnnotated(cf),
        filteredMethods: fm,
      });
    }
  }
  const externalPackages = [...pkgCounts.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0])).slice(0, 8).map(([p]) => p);
  return {
    kind: "jar",
    file,
    modId: id.modId,
    version: id.version,
    loader: id.loader,
    classes: classes.length,
    methods: classes.reduce((a, c) => a + c.methods.length, 0),
    mixinConfigs,
    nestedJars,
    externalPackages,
    filteredMethods,
    filteredClasses,
  };
}

// ---- Java source (lightweight pure-TS parsing, no deps) ----

function stripCommentsAndStrings(text: string): string {
  const out: string[] = [];
  let i = 0;
  const blank = (c: string) => out.push(c === "\n" ? "\n" : " ");
  while (i < text.length) {
    const c = text[i], n = text[i + 1] ?? "";
    if (c === "/" && n === "/") { blank(c); blank(n); i += 2; while (i < text.length && text[i] !== "\n") { blank(text[i]); i++; } continue; }
    if (c === "/" && n === "*") { blank(c); blank(n); i += 2; while (i < text.length && !(text[i] === "*" && text[i + 1] === "/")) { blank(text[i]); i++; } if (i < text.length) { blank("*"); blank("/"); i += 2; } continue; }
    if (c === '"' && text[i + 1] === '"' && text[i + 2] === '"') {
      blank(c); blank(n); blank('"'); i += 3;
      while (i < text.length && !(text[i] === '"' && text[i + 1] === '"' && text[i + 2] === '"')) { blank(text[i]); i++; }
      if (i < text.length) { blank('"'); blank('"'); blank('"'); i += 3; }
      continue;
    }
    if (c === '"' || c === "'") {
      const q = c; blank(c); i++;
      while (i < text.length && text[i] !== q) { if (text[i] === "\\") { blank(text[i]); i++; if (i < text.length) { blank(text[i]); i++; } } else { blank(text[i]); i++; } }
      if (i < text.length) { blank(text[i]); i++; }
      continue;
    }
    out.push(c); i++;
  }
  return out.join("");
}

function annotationNames(segment: string): string[] {
  return [...segment.matchAll(/@([A-Za-z_$][\w$]*)/g)].map((m) => m[1]);
}

/** The segment with every @Annotation (and its balanced argument list) blanked out. */
function stripAnnotations(segment: string): string {
  let out = "";
  let i = 0;
  while (i < segment.length) {
    const m = /^@([A-Za-z_$][\w$]*)/.exec(segment.slice(i));
    if (!m) { out += segment[i]; i++; continue; }
    i += m[0].length;
    let j = i;
    while (j < segment.length && /\s/.test(segment[j])) j++;
    if (segment[j] === "(") {
      let depth = 0;
      while (j < segment.length) {
        if (segment[j] === "(") depth++;
        else if (segment[j] === ")") { depth--; if (depth === 0) { j++; break; } }
        j++;
      }
      i = j;
    }
    out += " ";
  }
  return out;
}

function segmentBefore(text: string, idx: number): string {
  const start = Math.max(text.lastIndexOf(";", idx - 1), text.lastIndexOf("{", idx - 1), text.lastIndexOf("}", idx - 1)) + 1;
  return text.slice(start, idx);
}

function braceEnd(text: string, openIdx: number): number {
  let depth = 0;
  for (let i = openIdx; i < text.length; i++) {
    if (text[i] === "{") depth++;
    else if (text[i] === "}") { depth--; if (depth === 0) return i; }
  }
  return text.length - 1;
}

function parenEnd(text: string, openIdx: number): number {
  let depth = 0;
  for (let i = openIdx; i < text.length; i++) {
    if (text[i] === "(") depth++;
    else if (text[i] === ")") { depth--; if (depth === 0) return i; }
  }
  return -1;
}

function countMatches(re: RegExp, s: string): number {
  return [...s.matchAll(re)].length;
}

function patternsIn(body: string) {
  return {
    contains: countMatches(/\.contains\s*\(/g, body),
    indexOf: countMatches(/\.indexOf\s*\(/g, body),
    remove: countMatches(/\.remove\s*\(/g, body),
    add: countMatches(/\.add\s*\(/g, body),
  };
}

const CONTROL = new Set(["if", "for", "while", "switch", "catch", "synchronized", "return", "new", "throw", "throws", "assert", "case", "do", "else", "try", "super", "this"]);

/** Pure scoop of one Java source file's text. */
export function scoopJavaSource(textIn: string, fileName: string, opts: ScoopOpts = {}): JavaScoop {
  const text = stripCommentsAndStrings(textIn);
  const pkg = text.match(/^\s*package\s+([\w.]+)\s*;/m)?.[1] ?? null;
  const imports = uniq([...text.matchAll(/^\s*import\s+(?:static\s+)?([\w.*]+)\s*;/gm)].map((m) => m[1]));
  const annotations = uniq(annotationNames(text));

  const types: JavaTypeDecl[] = [];
  const typePos: { name: string; idx: number }[] = [];
  for (const m of text.matchAll(/\b(class|interface|enum|record)\s+([A-Za-z_$][\w$]*)/g)) {
    const idx = m.index ?? 0;
    if (idx > 0 && text[idx - 1] === ".") continue;
    const before = segmentBefore(text, idx);
    types.push({ kind: m[1], name: m[2], annotations: uniq(annotationNames(before)) });
    typePos.push({ name: m[2], idx });
  }
  const typeNames = new Set(types.map((t) => t.name));
  const ownerOf = (idx: number): string | null => {
    let owner: string | null = null;
    for (const t of typePos) if (t.idx <= idx) owner = t.name;
    return owner;
  };

  const methods: JavaMethod[] = [];
  for (const m of text.matchAll(/([A-Za-z_$][\w$]*)\s*\(/g)) {
    const name = m[1];
    const idx = m.index ?? 0;
    if (CONTROL.has(name)) continue;
    if (idx > 0 && text[idx - 1] === ".") continue;
    const openParen = text.indexOf("(", idx);
    const closeParen = parenEnd(text, openParen);
    if (closeParen < 0) continue;
    // header ends at the first body brace, abstract semicolon, or field equals sign after the params
    let j = closeParen + 1;
    while (j < text.length && text[j] !== "{" && text[j] !== ";" && text[j] !== "=") j++;
    if (j >= text.length || text[j] === "=") continue;
    const between = text.slice(closeParen + 1, j);
    if (between.trim() !== "" && !/^\s*(throws\b[\w\s.,<>[\]]*)?$/.test(between)) continue;
    const before = segmentBefore(text, idx);
    const beforeClean = normWs(stripAnnotations(before));
    if (beforeClean.includes("=")) continue;
    const tokens = beforeClean.split(" ").filter(Boolean);
    if (tokens.includes("new") || tokens.includes("return") || tokens.includes("record") || tokens.includes("class") || tokens.includes("interface") || tokens.includes("enum")) continue;
    const isConstructor = typeNames.has(name) && (tokens.length === 0 || tokens.every((t) => ["public", "private", "protected"].includes(t)));
    if (!isConstructor && tokens.length === 0) continue;
    const params = normWs(text.slice(openParen + 1, closeParen));
    const prefix = beforeClean;
    const signature = normWs(`${prefix} ${name}(${params})`);
    let loops = 0;
    let pats = { contains: 0, indexOf: 0, remove: 0, add: 0 };
    if (text[j] === "{") {
      const body = text.slice(j, braceEnd(text, j) + 1);
      loops = countMatches(/\b(for|while|do)\b/g, body);
      pats = patternsIn(body);
    }
    methods.push({ name, owner: ownerOf(idx), signature, params, annotations: uniq(annotationNames(before)), loops, patterns: pats });
  }

  const filteredMethods = methods.filter((mm) =>
    (!opts.method || mm.name === opts.method) &&
    (!opts.classFilter || (mm.owner !== null && mm.owner.includes(opts.classFilter))));

  const total = patternsIn(text);
  return {
    kind: "java",
    file: fileName,
    pkg,
    imports,
    types,
    annotations,
    methods,
    filteredMethods: (opts.classFilter || opts.method) ? filteredMethods : methods,
    patterns: { loops: countMatches(/\b(for|while|do)\b/g, text), ...total },
  };
}

// ---- compact formatting (at most 2 KB) ----

function truncate(text: string, max = 2048): string {
  return text.length <= max ? text : `${text.slice(0, max - 3)}...`;
}

export function formatScoop(r: JarScoop | ClassBytesScoop | JavaScoop): string {
  const lines: string[] = [];
  if (r.kind === "jar") {
    lines.push(`jar ${r.file} id=${r.modId} v=${r.version} loader=${r.loader} classes=${r.classes} methods=${r.methods} nested=${r.nestedJars}`);
    lines.push(`mixins: ${r.mixinConfigs.length ? r.mixinConfigs.join(",") : "(none)"}`);
    lines.push(`ext: ${r.externalPackages.join(",") || "(none)"}`);
    for (const m of r.filteredMethods) lines.push(`${m.className}.${m.signature} hash=${m.shapeHash ?? "?"} loops=${m.loops} invokes=${m.invokesCount} map=${m.mapMatches}`);
  } else if (r.kind === "class") {
    lines.push(`class ${r.className} super=${r.superName ?? "(none)"} methods=${r.methods} fields=${r.fields}`);
    lines.push(`ext: ${r.externalPackages.join(",") || "(none)"}`);
    for (const m of r.filteredMethods) lines.push(`${m.className}.${m.signature} hash=${m.shapeHash ?? "?"} loops=${m.loops} invokes=${m.invokesCount} map=${m.mapMatches}`);
  } else {
    lines.push(`java ${r.file} pkg=${r.pkg ?? "(default)"} types=${r.types.map((t) => `${t.kind} ${t.name}`).join(",") || "(none)"}`);
    lines.push(`imports=${r.imports.length} methods=${r.methods.length} annotations=${r.annotations.join(",") || "(none)"}`);
    lines.push(`patterns loops=${r.patterns.loops} contains=${r.patterns.contains} indexOf=${r.patterns.indexOf} remove=${r.patterns.remove} add=${r.patterns.add}`);
    for (const m of r.filteredMethods) lines.push(`${m.signature} loops=${m.loops} contains=${m.patterns.contains} indexOf=${m.patterns.indexOf} remove=${m.patterns.remove}`);
  }
  return truncate(lines.join("\n"));
}

function loadMapRows(path: string): MapRowLike[] {
  const rows: MapRowLike[] = [];
  for (const line of readFileSync(path, "utf8").split("\n")) {
    const t = line.trim();
    if (!t) continue;
    try { rows.push(JSON.parse(t) as MapRowLike); } catch { /* skip malformed rows */ }
  }
  return rows;
}

const USAGE = "Usage: bun tools/mod-scoop.ts <path.jar|path.class|path.java> [--class <substr>] [--method <name>] [--map <map.jsonl>] [--json]";

if (import.meta.main) {
  const args = process.argv.slice(2);
  let input: string | undefined;
  let asJson = false;
  const opts: ScoopOpts = {};
  for (let i = 0; i < args.length; i++) {
    const a = args[i];
    if (a === "--json") asJson = true;
    else if (a === "-h" || a === "--help") { console.log(USAGE); process.exit(0); }
    else if (a === "--class") { const v = args[++i]; if (!v) { console.error(`Missing value for --class\n${USAGE}`); process.exit(2); } opts.classFilter = v; }
    else if (a === "--method") { const v = args[++i]; if (!v) { console.error(`Missing value for --method\n${USAGE}`); process.exit(2); } opts.method = v; }
    else if (a === "--map") { const v = args[++i]; if (!v) { console.error(`Missing value for --map\n${USAGE}`); process.exit(2); } try { opts.mapRows = loadMapRows(v); } catch (e) { console.error(`${v}: ${(e as Error).message}`); process.exit(1); } }
    else if (a.startsWith("--") || a.startsWith("-")) { console.error(`Unknown flag: ${a}\n${USAGE}`); process.exit(2); }
    else if (input) { console.error(`Unexpected extra argument: ${a}\n${USAGE}`); process.exit(2); }
    else input = a;
  }
  if (!input) { console.error(USAGE); process.exit(2); }
  let buf: Buffer;
  try { buf = readFileSync(input); } catch (e) { console.error(`${input}: ${(e as Error).message}`); process.exit(1); }
  opts.fileName = basename(input);
  try {
    let result: JarScoop | ClassBytesScoop | JavaScoop;
    if (input.endsWith(".java")) result = scoopJavaSource(buf.toString("utf8"), basename(input), opts);
    else if (input.endsWith(".jar") || (buf[0] === 0x50 && buf[1] === 0x4b)) result = scoopJarBytes(buf, opts);
    else result = scoopClassBytes(buf, opts);
    console.log(asJson ? JSON.stringify(result, null, 2) : formatScoop(result));
  } catch (e) {
    console.error(`${input}: ${(e as Error).message}`);
    process.exit(1);
  }
}
