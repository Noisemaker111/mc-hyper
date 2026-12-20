// Provider resolution for classes a mod constructor calls but does not carry.
//
// Mirrors the installed NeoForge JarJarSelector 0.4.1 detection path
// (net.neoforged.jarjar.selection.JarSelector): a jar's contained jars are
// exactly the entries listed in its META-INF/jarjar/metadata.json, at the
// metadata `path` (whatever prefix the pack used), followed recursively.
// A jar merely sitting under META-INF/jarjar/ without a metadata entry is
// NOT selected by stock NeoForge, and neither is one here.
//
// Selection is deliberately stricter than stock. The stock selector groups
// candidates by identifier and, when several distinct jars compete, picks
// the first whose version satisfies the restricted ranges -- an
// order-dependent pick. This index never picks: an identifier is selected
// only when every present candidate is the same bytes at the same
// artifactVersion (duplicate copies collapse) and every requesting range
// textually provably contains that version (see rangeProvablyContains).
// Ambiguous, absent, obfuscated, or range-unverified identifiers yield no
// provider, so a caller must fail explicitly instead of inventing a supplier.
// Ranges that Maven semantics could resolve but this file cannot prove are
// reported "unverified-range"; resolving those is the installed selector's
// job, not a reimplemented version comparator.
//
// Class lookup also reports a member inherited from a superclass or
// superinterface (the JVM resolves fields/methods there; a direct-owner
// lookup does not), which distinguishes a resolution gap in the caller from
// a missing nested jar. Nothing is extracted to disk: metadata paths are
// matched as exact zip entry names after a safety check, never as file paths.
import { createHash } from "node:crypto";
import { parseClass, zipEntries, type ClassFile, type Entry } from "./jar.ts";

export const JARJAR_METADATA_PATH = "META-INF/jarjar/metadata.json";

export type ContainedJarMetadata = {
  group: string;
  artifact: string;
  range: string;
  artifactVersion: string;
  path: string;
  isObfuscated: boolean;
};

/** Parse one META-INF/jarjar/metadata.json. Throws on any malformed shape. */
export function parseJarJarMetadata(text: string): ContainedJarMetadata[] {
  const doc = JSON.parse(text) as { jars?: unknown };
  if (!doc || !Array.isArray(doc.jars)) throw new Error("metadata.json has no jars array");
  return doc.jars.map((raw, i) => {
    const j = raw as { identifier?: { group?: unknown; artifact?: unknown }; version?: { range?: unknown; artifactVersion?: unknown }; path?: unknown; isObfuscated?: unknown };
    const str = (v: unknown, what: string, allowEmpty = false): string => {
      if (typeof v !== "string" || (!allowEmpty && !v)) throw new Error(`jars[${i}].${what} is not a ${allowEmpty ? "" : "non-empty "}string`);
      return v;
    };
    if (j.isObfuscated !== undefined && typeof j.isObfuscated !== "boolean")
      throw new Error(`jars[${i}].isObfuscated is not a boolean`);
    return {
      // An empty group is valid stock metadata (kotlinx entries in the wild).
      group: str(j.identifier?.group, "identifier.group", true),
      artifact: str(j.identifier?.artifact, "identifier.artifact"),
      range: str(j.version?.range, "version.range"),
      artifactVersion: str(j.version?.artifactVersion, "version.artifactVersion"),
      path: str(j.path, "path"),
      isObfuscated: j.isObfuscated ?? false,
    };
  });
}

/** A contained-jar path is only ever an exact zip entry name. Reject anything
 * that could escape the archive if a caller later treats it as a file path. */
export function isSafeContainedPath(path: string): boolean {
  if (!path || path.includes("\0") || path.includes("\\") || path.startsWith("/") || /^[a-zA-Z]:/.test(path)) return false;
  return path.split("/").every((seg) => seg !== "" && seg !== "." && seg !== "..");
}

/** True only when `range` textually provably contains `version` without any
 * version comparison: a bare version, an exact "[v]" pin, or a bracketed
 * restriction whose inclusive bound equals the version string. Everything
 * else (open bounds needing an ordering, exclusive bounds, multi-range
 * specs) is false -- unverified, not incompatible. */
export function rangeProvablyContains(range: string, version: string): boolean {
  const r = range.trim();
  if (!version || /\s/.test(version)) return false;
  if (!r.startsWith("[") && !r.startsWith("(")) return r === version;
  const close = r.endsWith("]") ? "]" : r.endsWith(")") ? ")" : null;
  if (!close) return false;
  const inner = r.slice(1, -1);
  if (inner.includes("(") || inner.includes(")") || inner.includes("[") || inner.includes("]")) return false;
  const parts = inner.split(",").map((p) => p.trim());
  if (parts.length === 1) return r.startsWith("[") && close === "]" && parts[0] === version;
  if (parts.length !== 2) return false;
  const [lower, upper] = parts;
  if (r.startsWith("[") && lower === version) return true;
  if (close === "]" && upper === version) return true;
  return false;
}

export type JarSource =
  | { label: string; bytes: Buffer }
  | { label: string; read: () => Buffer };

export type ProviderProblem = {
  kind: "bad-zip" | "bad-metadata" | "unsafe-path" | "missing-path" | "depth-exceeded" | "class-name-mismatch";
  label: string;
  detail: string;
};

export type SelectionStatus = "selected" | "ambiguous" | "absent" | "blocked-obfuscated" | "unverified-range";

export type ProviderSelection = {
  group: string;
  artifact: string;
  status: SelectionStatus;
  artifactVersion?: string;
  sha256?: string;
  ranges: string[];
  occurrences: { parentLabel: string; path: string; chainLabel: string }[];
  missingOccurrences: number;
};

export type ClassLocation = {
  label: string;
  sha256: string;
  kind: "root" | "nested-selected" | "nested-not-selected";
  depth: number;
  group?: string;
  artifact?: string;
  selectionStatus?: SelectionStatus;
};

export type MemberRef = { kind: "field" | "method"; name: string; desc?: string };

export type MemberLookup =
  | { status: "found"; owner: string; member: Required<MemberRef>; declaringOwner: string; via: string[]; location: ClassLocation }
  | { status: "nested-not-selected"; owner: string; member: MemberRef; locations: ClassLocation[] }
  | { status: "absent"; owner: string; member: MemberRef; locations: ClassLocation[] }
  | { status: "member-not-found"; owner: string; member: MemberRef; locations: ClassLocation[]; searched: string[] };

type Node = {
  label: string;
  sha256: string;
  depth: number;
  read: () => Buffer;
  group?: string;
  artifact?: string;
};

type Candidate = {
  meta: ContainedJarMetadata;
  parentLabel: string;
  chainLabel: string;
  sha256?: string;
  node?: Node;
};

const sha256 = (b: Buffer) => createHash("sha256").update(b).digest("hex");
const idKey = (group: string, artifact: string) => `${group}\0${artifact}`;

export type ProviderIndex = {
  roots: { label: string; sha256: string }[];
  selections: ProviderSelection[];
  problems: ProviderProblem[];
  stats: { sources: number; detectedOccurrences: number; distinctNestedJars: number; selected: number; ambiguous: number; unverifiedRange: number; absent: number; blockedObfuscated: number };
  findClass(owner: string): ClassLocation[];
  lookupMember(owner: string, member: MemberRef): MemberLookup;
};

/** Detect contained jars recursively (JarSelector.detect semantics), select
 * conservatively (see header), and index class providers. Root buffers are
 * read through the source thunks and not retained beyond detection. */
export function buildProviderIndex(sources: readonly JarSource[], opts: { maxDepth?: number } = {}): ProviderIndex {
  const maxDepth = opts.maxDepth ?? 16;
  const problems: ProviderProblem[] = [];
  const rootNodes: Node[] = [];
  const nodesBySha = new Map<string, Node>();
  const candidates: Candidate[] = [];
  const missingById = new Map<string, number>();
  const queue: Node[] = [];

  const enqueue = (node: Node) => {
    if (!nodesBySha.has(node.sha256)) nodesBySha.set(node.sha256, node);
    queue.push(node);
  };
  for (const s of sources) {
    const read = "bytes" in s ? () => s.bytes : s.read;
    const bytes = read();
    const node: Node = { label: s.label, sha256: sha256(bytes), depth: 0, read };
    rootNodes.push(node);
    enqueue(node);
  }

  const processedLabels = new Set<string>();
  while (queue.length) {
    const node = queue.shift()!;
    if (processedLabels.has(node.label)) continue;
    processedLabels.add(node.label);
    let entries: Entry[];
    try { entries = zipEntries(node.read()); }
    catch (err) { problems.push({ kind: "bad-zip", label: node.label, detail: err instanceof Error ? err.message : String(err) }); continue; }
    const metaEntry = entries.find((e) => e.name === JARJAR_METADATA_PATH);
    if (!metaEntry) continue;
    let contained: ContainedJarMetadata[];
    try { contained = parseJarJarMetadata(metaEntry.read().toString("utf8")); }
    catch (err) { problems.push({ kind: "bad-metadata", label: node.label, detail: err instanceof Error ? err.message : String(err) }); continue; }
    for (const meta of contained) {
      const key = idKey(meta.group, meta.artifact);
      if (!isSafeContainedPath(meta.path)) {
        problems.push({ kind: "unsafe-path", label: node.label, detail: meta.path });
        missingById.set(key, (missingById.get(key) ?? 0) + 1);
        continue;
      }
      const entry = entries.find((e) => e.name === meta.path);
      if (!entry) {
        problems.push({ kind: "missing-path", label: node.label, detail: meta.path });
        missingById.set(key, (missingById.get(key) ?? 0) + 1);
        continue;
      }
      const bytes = entry.read();
      const childSha = sha256(bytes);
      const chainLabel = `${node.label}!${meta.path}`;
      let child = nodesBySha.get(childSha);
      if (!child) {
        child = { label: chainLabel, sha256: childSha, depth: node.depth + 1, read: () => bytes, group: meta.group, artifact: meta.artifact };
        nodesBySha.set(childSha, child);
      }
      candidates.push({ meta, parentLabel: node.label, chainLabel, sha256: childSha, node: child });
      if (child.depth > maxDepth) {
        problems.push({ kind: "depth-exceeded", label: chainLabel, detail: `depth ${child.depth} > ${maxDepth}` });
      } else if (!processedLabels.has(child.label) && !queue.some((q) => q.sha256 === childSha)) {
        enqueue(child);
      }
    }
  }

  // Conservative selection per identifier (see header).
  const byId = new Map<string, Candidate[]>();
  for (const c of candidates) {
    const key = idKey(c.meta.group, c.meta.artifact);
    if (!byId.has(key)) byId.set(key, []);
    byId.get(key)!.push(c);
  }
  const selections: ProviderSelection[] = [];
  const selectedNodes = new Map<string, Node>(); // sha -> node, selected identifiers only
  const selectionOf = new Map<string, ProviderSelection>();
  for (const key of new Set([...byId.keys(), ...missingById.keys()])) {
    const group = key.split("\0")[0], artifact = key.split("\0")[1];
    const groupCands = byId.get(key) ?? [];
    const ranges = [...new Set(groupCands.map((c) => c.meta.range))].sort();
    const sel: ProviderSelection = {
      group, artifact, status: "absent", ranges,
      occurrences: groupCands.map((c) => ({ parentLabel: c.parentLabel, path: c.meta.path, chainLabel: c.chainLabel })),
      missingOccurrences: missingById.get(key) ?? 0,
    };
    const distinct = new Map(groupCands.map((c) => [`${c.meta.artifactVersion}\0${c.sha256}\0${c.meta.isObfuscated ? 1 : 0}`, c]));
    if (sel.missingOccurrences > 0) {
      // A missing copy can carry a conflicting range or different bytes.
      sel.status = "absent";
    } else if (distinct.size > 1) {
      sel.status = "ambiguous";
    } else if (distinct.size === 1) {
      const [only] = distinct.values();
      sel.artifactVersion = only.meta.artifactVersion;
      sel.sha256 = only.sha256;
      if (only.meta.isObfuscated) sel.status = "blocked-obfuscated";
      else if (!groupCands.every((c) => rangeProvablyContains(c.meta.range, c.meta.artifactVersion))) sel.status = "unverified-range";
      else { sel.status = "selected"; selectedNodes.set(only.sha256!, only.node!); }
    }
    selections.push(sel);
    selectionOf.set(key, sel);
  }
  selections.sort((a, b) => `${a.group}:${a.artifact}`.localeCompare(`${b.group}:${b.artifact}`));

  const classCache = new Map<string, ClassFile | undefined>();
  const parseOwner = (node: Node, owner: string): ClassFile | undefined => {
    const cacheKey = `${node.sha256}\0${owner}`;
    if (classCache.has(cacheKey)) return classCache.get(cacheKey);
    let out: ClassFile | undefined;
    try {
      const entry = zipEntries(node.read()).find((e) => e.name === owner + ".class");
      if (entry) {
        const cf = parseClass(entry.read(), { code: false });
        if (cf.name === owner) out = cf;
        else problems.push({ kind: "class-name-mismatch", label: `${node.label}!${entry.name}`, detail: `classFile owner is ${cf.name}` });
      }
    } catch (err) {
      problems.push({ kind: "bad-zip", label: node.label, detail: `${owner}: ${err instanceof Error ? err.message : String(err)}` });
    }
    classCache.set(cacheKey, out);
    return out;
  };

  const locationsOf = (node: Node, kind: ClassLocation["kind"]): ClassLocation => {
    const sel = node.group && node.artifact ? selectionOf.get(idKey(node.group, node.artifact)) : undefined;
    return {
      label: node.label, sha256: node.sha256, kind, depth: node.depth,
      ...(node.group ? { group: node.group, artifact: node.artifact } : {}),
      ...(sel ? { selectionStatus: sel.status } : {}),
    };
  };

  function findClass(owner: string): ClassLocation[] {
    const out: ClassLocation[] = [];
    const seen = new Set<string>();
    for (const node of rootNodes) {
      if (parseOwner(node, owner) && !seen.has(node.sha256)) { seen.add(node.sha256); out.push(locationsOf(node, "root")); }
    }
    for (const node of selectedNodes.values()) {
      if (parseOwner(node, owner) && !seen.has(node.sha256)) { seen.add(node.sha256); out.push(locationsOf(node, "nested-selected")); }
    }
    for (const node of nodesBySha.values()) {
      if (node.depth === 0 || selectedNodes.has(node.sha256) || seen.has(node.sha256)) continue;
      if (parseOwner(node, owner)) { seen.add(node.sha256); out.push(locationsOf(node, "nested-not-selected")); }
    }
    return out;
  }

  function lookupMember(owner: string, member: MemberRef): MemberLookup {
    const locations = findClass(owner);
    const searchable = locations.filter((l) => l.kind !== "nested-not-selected");
    if (!searchable.length)
      return locations.length ? { status: "nested-not-selected", owner, member, locations } : { status: "absent", owner, member, locations };
    // Resolve the requested descriptor: an exact name+desc is required when
    // the caller gives one; without a desc the first declared match wins and
    // its descriptor is reported back.
    const resolve = (cf: ClassFile): string | undefined => {
      const list = member.kind === "field" ? cf.fields : cf.methods;
      const hit = member.desc !== undefined
        ? list.find((m) => m.name === member.name && m.desc === member.desc)
        : list.find((m) => m.name === member.name);
      return hit?.desc;
    };
    const nodeByLabel = new Map([...rootNodes, ...nodesBySha.values()].map((n) => [n.label, n]));
    const nodeOf = (loc: ClassLocation): Node | undefined => nodeByLabel.get(loc.label) ?? [...nodesBySha.values()].find((n) => n.sha256 === loc.sha256);
    const searched: string[] = [];
    for (const loc of searchable) {
      const root = nodeOf(loc);
      if (!root) continue;
      const visited = new Set<string>();
      const queue2: { owner: string; via: string[] }[] = [{ owner, via: [owner] }];
      while (queue2.length) {
        const { owner: cur, via } = queue2.shift()!;
        if (visited.has(cur)) continue;
        visited.add(cur);
        searched.push(cur);
        const curLocs = cur === owner ? [loc] : findClass(cur).filter((l) => l.kind !== "nested-not-selected");
        for (const cl of curLocs) {
          const n = nodeOf(cl);
          if (!n) continue;
          const cf = parseOwner(n, cur);
          if (!cf) continue;
          const desc = resolve(cf);
          if (desc !== undefined)
            return { status: "found", owner, member: { kind: member.kind, name: member.name, desc }, declaringOwner: cur, via, location: cl };
          if (member.kind === "field") {
            // JVMS 5.4.3.2. Exhaust each direct interface before the superclass.
            const parents = [...cf.interfaces, ...(cf.superName ? [cf.superName] : [])];
            queue2.unshift(...parents.map(owner => ({ owner, via: [...via, owner] })));
          } else {
            if (cf.superName) queue2.push({ owner: cf.superName, via: [...via, cf.superName] });
            for (const iface of cf.interfaces) queue2.push({ owner: iface, via: [...via, iface] });
          }
        }
      }
    }
    return { status: "member-not-found", owner, member, locations, searched: [...new Set(searched)] };
  }

  const count = (s: SelectionStatus) => selections.filter((x) => x.status === s).length;
  return {
    roots: rootNodes.map((n) => ({ label: n.label, sha256: n.sha256 })),
    selections, problems,
    stats: {
      sources: sources.length,
      detectedOccurrences: candidates.length,
      distinctNestedJars: [...nodesBySha.values()].filter((n) => n.depth > 0).length,
      selected: count("selected"), ambiguous: count("ambiguous"),
      unverifiedRange: count("unverified-range"), absent: count("absent"), blockedObfuscated: count("blocked-obfuscated"),
    },
    findClass, lookupMember,
  };
}
