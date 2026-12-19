// Read-only classification of jars with zero attempted @Mod constructors in a
// saved pack-blockers / constructor-probe run.
//
// Evidence is the exact installed jar bytecode pinned by inputs.tsv: the
// selected (or ambiguous, or jar-wide found) @Mod class annotations and its
// <init> descriptors, plus mods.toml loader metadata as a detail field.
// Nothing is inferred from jar, class or package names: a class under a
// "client" path with no @Mod(dist=...) element is not dist-excluded here.
//
// Labels are non-exclusive per jar. `dist-excluded` and
// `unsupported-injection` mean at least one relevant @Mod class carries that
// evidence. Relevant classes are the selected owners when the jar has any,
// else the ambiguous owners, else every @Mod class found in the root jar and
// one level of nested jars. Per-class evidence is preserved in the report.
import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { basename, join } from "node:path";
import { ACC_STATIC, parseClass, paramTypes, zipEntries, type ClassFile, type Entry } from "./jar";

export const LABELS = [
  "dist-excluded",
  "unsupported-injection",
  "duplicate-owner-excluded",
  "no-selected-entry",
  "nested-mod-only",
  "no-mod-annotation",
  "unknown",
] as const;
export type Label = (typeof LABELS)[number];

const MOD_TYPES = new Set([
  "Lnet/neoforged/fml/common/Mod;",
  "Lnet/minecraftforge/fml/common/Mod;",
]);
const ONLYIN_TYPES = new Set([
  "Lnet/neoforged/api/distmarker/OnlyIn;",
  "Lnet/minecraftforge/api/distmarker/OnlyIn;",
]);
export const SUPPORTED_PARAMS = [
  "Lnet/neoforged/bus/api/IEventBus;",
  "Lnet/neoforged/fml/ModContainer;",
  "Lnet/neoforged/fml/javafmlmod/FMLModContainer;",
  "Lnet/neoforged/api/distmarker/Dist;",
] as const;
const ATTEMPTED = new Set(["returned", "failed"]);
const KNOWN_STATUSES = new Set(["filtered", "unreadable", "unsupported_constructor", "failed", "returned"]);

export type AnnValue =
  | { kind: "string"; value: string }
  | { kind: "enum"; type: string; name: string }
  | { kind: "array"; values: AnnValue[] }
  | { kind: "annotation"; annotation: ParsedAnnotation }
  | { kind: "other"; tag: string; value: string };

export type ParsedAnnotation = {
  type: string;
  elements: Record<string, AnnValue>;
  visible: boolean;
};

class Cursor {
  p = 0;
  constructor(private readonly b: Buffer) {}
  u1() { return this.b[this.p++]; }
  u2() { const v = this.b.readUInt16BE(this.p); this.p += 2; return v; }
}

/** Parse RuntimeVisible/InvisibleAnnotations attributes of a parsed class. */
export function parseAnnotations(cf: ClassFile): ParsedAnnotation[] {
  const out: ParsedAnnotation[] = [];
  for (const attr of cf.attrs) {
    if (attr.name !== "RuntimeVisibleAnnotations" && attr.name !== "RuntimeInvisibleAnnotations") continue;
    const cur = new Cursor(attr.body);
    const visible = attr.name === "RuntimeVisibleAnnotations";
    for (let i = 0, n = cur.u2(); i < n; i++) out.push(readAnnotation(cur, cf, visible, 0));
  }
  return out;
}

function readAnnotation(cur: Cursor, cf: ClassFile, visible: boolean, depth: number): ParsedAnnotation {
  assert(depth <= 8, "annotation nesting too deep in " + cf.name);
  const type = cf.cp.utf8(cur.u2());
  const elements: Record<string, AnnValue> = {};
  for (let i = 0, n = cur.u2(); i < n; i++) {
    const name = cf.cp.utf8(cur.u2());
    elements[name] = readElementValue(cur, cf, depth + 1);
  }
  return { type, elements, visible };
}

function readElementValue(cur: Cursor, cf: ClassFile, depth: number): AnnValue {
  assert(depth <= 10, "annotation value nesting too deep in " + cf.name);
  const tag = String.fromCharCode(cur.u1());
  switch (tag) {
    case "B": case "C": case "I": case "S": case "Z":
      return { kind: "other", tag, value: cf.cp.constant(cur.u2()) };
    case "D": case "F": case "J":
      return { kind: "other", tag, value: cf.cp.constant(cur.u2()) };
    case "c":
      return { kind: "string", value: cf.cp.utf8(cur.u2()) };
    case "s":
      return { kind: "string", value: cf.cp.utf8(cur.u2()) };
    case "e": {
      const type = cf.cp.utf8(cur.u2());
      return { kind: "enum", type, name: cf.cp.utf8(cur.u2()) };
    }
    case "@":
      return { kind: "annotation", annotation: readAnnotation(cur, cf, true, depth + 1) };
    case "[": {
      const values: AnnValue[] = [];
      for (let i = 0, n = cur.u2(); i < n; i++) values.push(readElementValue(cur, cf, depth + 1));
      return { kind: "array", values };
    }
    default:
      throw new Error(`bad annotation element tag ${tag} in ${cf.name}`);
  }
}

function enumNames(v: AnnValue | undefined): string[] | undefined {
  if (!v) return undefined;
  if (v.kind === "enum") return [v.name];
  if (v.kind === "array") {
    const names = v.values.flatMap((x) => enumNames(x) ?? []);
    return names.length === v.values.length ? names : undefined;
  }
  return undefined;
}

/** Mirror of the Rust probe's pick_mod_constructor: longest <init>(...)V whose
 * parameters are all object types from the supported injection set. */
export function supportedConstructor(inits: string[]): string | undefined {
  let best: string | undefined;
  let bestParams = -1;
  for (const desc of inits) {
    if (!desc.startsWith("(") || !desc.endsWith(")V")) continue;
    const params = paramTypes(desc);
    if (new Set(params).size !== params.length) continue;
    if (!params.every((p) => (SUPPORTED_PARAMS as readonly string[]).includes(p))) continue;
    if (params.length > bestParams) { best = desc; bestParams = params.length; }
  }
  return best;
}

export type ModClassEvidence = {
  owner: string;
  source: string;
  modType: string;
  modId?: string;
  dist: string[] | null;
  distExcluded: boolean;
  onlyIn: string[] | null;
  inits: string[];
  supportedInit: string | null;
  annotationTypes: string[];
};

/** Evidence from one class file, or undefined when it carries no visible @Mod. */
export function modClassEvidence(cf: ClassFile, source = "root"): ModClassEvidence | undefined {
  const anns = parseAnnotations(cf).filter((a) => a.visible);
  const mod = anns.find((a) => MOD_TYPES.has(a.type));
  if (!mod) return undefined;
  const idValue = mod.elements["value"];
  const dist = enumNames(mod.elements["dist"]) ?? null;
  const onlyInAnn = anns.find((a) => ONLYIN_TYPES.has(a.type));
  const inits = cf.methods
    .filter((m) => m.name === "<init>" && !(m.access & ACC_STATIC))
    .map((m) => m.desc);
  return {
    owner: cf.name,
    source,
    modType: mod.type,
    modId: idValue?.kind === "string" && idValue.value ? idValue.value : undefined,
    dist,
    distExcluded: !!dist?.length && !dist.includes("DEDICATED_SERVER"),
    onlyIn: onlyInAnn ? enumNames(onlyInAnn.elements["value"]) ?? null : null,
    inits,
    supportedInit: supportedConstructor(inits) ?? null,
    annotationTypes: anns.map((a) => a.type),
  };
}

export type AttemptRow = { owner: string; modId: string; descriptor: string; status: string };

export type ClassifyInput = {
  selectedOwners: string[];
  ambiguousOwners: string[];
  attempts: AttemptRow[];
  relevant: ModClassEvidence[];
  foundRoot: number;
  foundNested: number;
  missingOwners: string[];
  scanErrors: number;
};

/** Non-exclusive evidence labels for one jar. Pure: callers supply the class
 * evidence gathered from the pinned jar bytes. */
export function classifyEvidence(input: ClassifyInput): Label[] {
  const labels = new Set<Label>();
  if (!input.selectedOwners.length) labels.add("no-selected-entry");
  if (input.ambiguousOwners.length) labels.add("duplicate-owner-excluded");
  if (!input.selectedOwners.length && !input.ambiguousOwners.length) {
    if (input.foundNested > 0 && input.foundRoot === 0) labels.add("nested-mod-only");
    if (input.foundRoot === 0 && input.foundNested === 0) labels.add("no-mod-annotation");
  }
  if (input.relevant.some((e) => e.distExcluded)) labels.add("dist-excluded");
  if (input.relevant.some((e) => e.inits.length > 0 && !e.supportedInit)) labels.add("unsupported-injection");

  let unknown = input.missingOwners.length > 0
    || (input.scanErrors > 0 && input.relevant.length === 0 && input.foundRoot === 0 && input.foundNested === 0);
  if (input.selectedOwners.length && !input.attempts.length) unknown = true;
  if (input.selectedOwners.length && input.attempts.length
    && input.attempts.every((a) => a.status === "filtered" || a.status === "unreadable")
    && !labels.has("dist-excluded")) unknown = true;
  if (input.selectedOwners.length && input.attempts.length
    && input.attempts.every((a) => a.status === "unsupported_constructor")
    && input.relevant.length > 0 && input.relevant.every((e) => e.supportedInit)) unknown = true;
  if (unknown) labels.add("unknown");
  return LABELS.filter((l) => labels.has(l));
}

export type JarReport = {
  jar: number;
  file: string;
  sha256: string;
  selectedOwners: string[];
  ambiguousOwners: string[];
  attempts: AttemptRow[];
  labels: Label[];
  evidence: ModClassEvidence[];
  missingOwners: string[];
  scanErrors: string[];
  metadataLoaders: string[];
};

export type CoverageReport = {
  runDir: string;
  inputsSha256: string;
  inputJars: number;
  zeroAttemptJars: number;
  cohorts: Record<"no-selected" | "selected-only-filtered" | "selected-only-unsupported" | "selected-mixed", number>;
  labels: Record<Label, number>;
  labelJars: Record<Label, number[]>;
  jars: JarReport[];
  controls: { jar: number; file: string; attempted: boolean; labels: Label[]; evidence: ModClassEvidence[] }[];
};

const lines = (s: string) => s.split(/\r?\n/).filter(Boolean);
const sha256 = (b: Uint8Array | string) => new Bun.CryptoHasher("sha256").update(b).digest("hex");

function parseInputs(text: string) {
  const rows = lines(text).map((line) => {
    const [id, hash, ...rest] = line.split("\t");
    const file = rest.join("\t");
    assert(/^\d+$/.test(id) && /^[0-9a-f]{64}$/.test(hash) && file, "Bad inputs.tsv row: " + line.slice(0, 120));
    return { jar: Number(id), sha256: hash, file };
  });
  rows.forEach((r, i) => assert(r.jar === i + 1, "inputs.tsv ids must be sequential"));
  assert.equal(new Set(rows.map((r) => r.sha256)).size, rows.length, "duplicate jar digest in inputs.tsv");
  return rows;
}

function ownersByJar(text: string): Map<number, string[]> {
  const out = new Map<number, string[]>();
  for (const line of lines(text)) {
    const [id, owner] = line.split("\t");
    assert(/^\d+$/.test(id) && owner, "Bad selected/ambiguous row: " + line.slice(0, 120));
    if (!out.has(Number(id))) out.set(Number(id), []);
    out.get(Number(id))!.push(owner);
  }
  return out;
}

function parseAttempts(text: string): Map<number, AttemptRow[]> {
  const out = new Map<number, AttemptRow[]>();
  for (const line of lines(text)) {
    const f = line.split("\t");
    assert.equal(f.length, 7, "Bad attempts.tsv row: " + line.slice(0, 120));
    const [jar, owner, modId, descriptor, status] = f;
    assert(/^\d+$/.test(jar) && owner && KNOWN_STATUSES.has(status), "Bad attempts.tsv row: " + line.slice(0, 120));
    if (!out.has(Number(jar))) out.set(Number(jar), []);
    out.get(Number(jar))!.push({ owner, modId, descriptor, status });
  }
  return out;
}

async function verifyJar(file: string, expected: string) {
  const hash = new Bun.CryptoHasher("sha256");
  for await (const chunk of Bun.file(file).stream()) hash.update(chunk);
  assert.equal(hash.digest("hex"), expected, "Changed archive " + file);
}

function metadataLoaders(entries: Entry[]): string[] {
  const loaders = new Set<string>();
  for (const e of entries) {
    if (e.name !== "META-INF/neoforge.mods.toml" && e.name !== "META-INF/mods.toml") continue;
    const text = e.read().toString("utf8");
    for (const m of text.matchAll(/modLoader\s*=\s*["']([^"']+)["']/g)) loaders.add(m[1]);
  }
  return [...loaders].sort();
}

function entryMap(entries: Entry[]) {
  const map = new Map<string, Entry>();
  for (const e of entries) if (!map.has(e.name)) map.set(e.name, e);
  return map;
}

function evidenceForOwners(map: Map<string, Entry>, owners: string[], missing: string[], errors: string[]) {
  const out: ModClassEvidence[] = [];
  for (const owner of owners) {
    const entry = map.get(owner + ".class");
    if (!entry) { missing.push(owner); continue; }
    try {
      const cf = parseClass(entry.read(), { code: false });
      if (cf.name !== owner) { missing.push(owner); errors.push(`${entry.name}: classFile owner is ${cf.name}`); continue; }
      const ev = modClassEvidence(cf);
      if (!ev) { missing.push(owner); errors.push(`${entry.name}: no visible @Mod annotation`); continue; }
      out.push(ev);
    } catch (err) {
      missing.push(owner);
      errors.push(`${entry.name}: ${err instanceof Error ? err.message : String(err)}`);
    }
  }
  return out;
}

function scanJar(buf: Buffer, errors: string[]) {
  const entries = zipEntries(buf);
  const foundRoot: ModClassEvidence[] = [];
  const foundNested: ModClassEvidence[] = [];
  const nestedLoaders = new Set<string>();
  for (const e of entries) {
    if (!e.name.endsWith(".class")) continue;
    try {
      const ev = modClassEvidence(parseClass(e.read(), { code: false }));
      if (ev) foundRoot.push(ev);
    } catch (err) {
      errors.push(`${e.name}: ${err instanceof Error ? err.message : String(err)}`);
    }
  }
  for (const e of entries) {
    if (!e.name.endsWith(".jar")) continue;
    let nested: Entry[];
    try { nested = zipEntries(e.read()); } catch (err) {
      errors.push(`${e.name}: ${err instanceof Error ? err.message : String(err)}`);
      continue;
    }
    for (const l of metadataLoaders(nested)) nestedLoaders.add(l);
    for (const ne of nested) {
      if (!ne.name.endsWith(".class")) continue;
      try {
        const ev = modClassEvidence(parseClass(ne.read(), { code: false }), e.name);
        if (ev) foundNested.push(ev);
      } catch (err) {
        errors.push(`${e.name}!${ne.name}: ${err instanceof Error ? err.message : String(err)}`);
      }
    }
  }
  return { entries, foundRoot, foundNested, nestedLoaders };
}

export type ClassifyOptions = {
  inputsSha256?: string;
  controls?: number[];
  expectedZeroAttempts?: number;
};

/** Classify every zero-attempt jar in a saved run. Read-only: the run
 * directory and jars are only read, digests verified, never written. */
export async function classifyRun(runDir: string, opts: ClassifyOptions = {}): Promise<CoverageReport> {
  const read = (name: string) => Bun.file(join(runDir, name)).text();
  const inputsText = await read("inputs.tsv");
  const inputsSha = sha256(inputsText);
  if (opts.inputsSha256) assert.equal(inputsSha, opts.inputsSha256, "Changed inputs.tsv in " + runDir);
  const inputs = parseInputs(inputsText);
  const selected = ownersByJar(await read("selected.tsv"));
  const attempts = parseAttempts(await read("attempts.tsv"));
  const ambiguous = existsSync(join(runDir, "ambiguous.tsv")) ? ownersByJar(await read("ambiguous.tsv")) : new Map<number, string[]>();

  const isZeroAttempt = (jar: number) => !(attempts.get(jar) ?? []).some((a) => ATTEMPTED.has(a.status));
  const zeroJars = inputs.filter((r) => isZeroAttempt(r.jar)).map((r) => r.jar);
  if (opts.expectedZeroAttempts !== undefined)
    assert.equal(zeroJars.length, opts.expectedZeroAttempts, "Zero-attempt jar count differs from expectation");

  const byJar = new Map(inputs.map((r) => [r.jar, r]));
  const controls = opts.controls ?? [];
  for (const c of controls) assert(byJar.has(c), "Unknown control jar " + c);
  const scoped = [...new Set([...zeroJars, ...controls])].sort((a, b) => a - b);
  for (const jar of scoped) {
    const row = byJar.get(jar)!;
    await verifyJar(row.file, row.sha256);
  }

  async function classifyJar(jar: number): Promise<JarReport> {
    const row = byJar.get(jar)!;
    const selectedOwners = selected.get(jar) ?? [];
    const ambiguousOwners = ambiguous.get(jar) ?? [];
    const jarAttempts = attempts.get(jar) ?? [];
    const buf = Buffer.from(await Bun.file(row.file).bytes());
    const entries = zipEntries(buf);
    const map = entryMap(entries);
    const missingOwners: string[] = [];
    const scanErrors: string[] = [];
    let relevant: ModClassEvidence[] = [];
    let foundRoot = 0, foundNested = 0;
    let loaders = metadataLoaders(entries);
    if (selectedOwners.length) {
      relevant = evidenceForOwners(map, selectedOwners, missingOwners, scanErrors);
    } else if (ambiguousOwners.length) {
      relevant = evidenceForOwners(map, ambiguousOwners, missingOwners, scanErrors);
    } else {
      const scanned = scanJar(buf, scanErrors);
      foundRoot = scanned.foundRoot.length;
      foundNested = scanned.foundNested.length;
      relevant = [...scanned.foundRoot, ...scanned.foundNested];
      loaders = [...new Set([...loaders, ...scanned.nestedLoaders])].sort();
    }
    const labels = classifyEvidence({
      selectedOwners, ambiguousOwners, attempts: jarAttempts, relevant,
      foundRoot, foundNested, missingOwners, scanErrors: scanErrors.length,
    });
    return {
      jar, file: basename(row.file), sha256: row.sha256,
      selectedOwners, ambiguousOwners, attempts: jarAttempts, labels,
      evidence: relevant, missingOwners,
      scanErrors: scanErrors.slice(0, 20), metadataLoaders: loaders,
    };
  }

  const jars: JarReport[] = [];
  for (const jar of zeroJars) jars.push(await classifyJar(jar));

  const labelJars = Object.fromEntries(LABELS.map((l) => [l, [] as number[]])) as Record<Label, number[]>;
  for (const j of jars) for (const l of j.labels) labelJars[l].push(j.jar);
  const labelCounts = Object.fromEntries(LABELS.map((l) => [l, labelJars[l].length])) as Record<Label, number>;

  const cohorts = { "no-selected": 0, "selected-only-filtered": 0, "selected-only-unsupported": 0, "selected-mixed": 0 };
  for (const j of jars) {
    if (!j.selectedOwners.length) cohorts["no-selected"]++;
    else if (j.attempts.length && j.attempts.every((a) => a.status === "filtered" || a.status === "unreadable")) cohorts["selected-only-filtered"]++;
    else if (j.attempts.length && j.attempts.every((a) => a.status === "unsupported_constructor")) cohorts["selected-only-unsupported"]++;
    else cohorts["selected-mixed"]++;
  }

  const controlReports: CoverageReport["controls"] = [];
  for (const jar of controls) {
    const report = await classifyJar(jar);
    controlReports.push({
      jar, file: report.file,
      attempted: report.attempts.some((a) => ATTEMPTED.has(a.status)),
      labels: report.labels.filter((l) => l === "dist-excluded" || l === "unsupported-injection" || l === "unknown"),
      evidence: report.evidence,
    });
  }

  return {
    runDir, inputsSha256: inputsSha, inputJars: inputs.length,
    zeroAttemptJars: jars.length, cohorts, labels: labelCounts, labelJars, jars,
    controls: controlReports,
  };
}

export function formatCoverage(report: CoverageReport): string {
  const out: string[] = [
    `constructor-coverage ${report.runDir}`,
    `inputs.tsv sha256 ${report.inputsSha256}`,
    `zero-attempt jars ${report.zeroAttemptJars}/${report.inputJars}`,
    `cohorts (exclusive): no-selected ${report.cohorts["no-selected"]}, selected-only-filtered ${report.cohorts["selected-only-filtered"]}, selected-only-unsupported ${report.cohorts["selected-only-unsupported"]}, selected-mixed ${report.cohorts["selected-mixed"]}`,
    "labels (non-exclusive, unique jars):",
    ...LABELS.map((l) => `  ${l} ${report.labels[l]}${report.labelJars[l].length ? " [" + report.labelJars[l].join(",") + "]" : ""}`),
  ];
  for (const c of report.controls)
    out.push(`control jar ${c.jar} ${c.file}: ${c.attempted ? "attempted" : "NOT attempted"} labels=[${c.labels.join(",")}]`);
  if (!report.controls.length) out.push("control: none requested (pass --control JAR)");
  out.push("jars:");
  for (const j of report.jars) {
    const statuses = j.attempts.map((a) => a.status).join(",") || "no-attempt-rows";
    const ev = j.evidence.map((e) => `${e.owner} dist=${e.dist ? "[" + e.dist.join("|") + "]" : "-"} inits=[${e.inits.join(";")}]`).join(" ");
    out.push(`  ${j.jar} ${j.file} [${j.labels.join(",")}] ${statuses}${ev ? " " + ev : ""}`);
  }
  return out.join("\n");
}
