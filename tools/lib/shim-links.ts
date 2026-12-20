// Shim-to-original links: parses the `--runtime-inventory --shim-links` table
// (crates/mchyper-server/src/runtime_inventory.rs, `format_shim_links_tsv`),
// counts how many hand-written shims resolve to a real member of the pinned
// game / loader / JDK inputs (JVMS 21 §5.4.3.2-5.4.3.4 lookup), keeps the
// native-boundary oracle map (docs/shim-oracle.tsv) and the reference ratchet.

export type ShimLinkRow = {
  kind: "method" | "field";
  owner: string; name: string; descriptor: string;
  /** native-boundary | original-in-mc-libs | original-in-jmods | unmapped | static-field */
  audit: string;
  /** declared | inherited | signature-blind | owner-missing */
  resolution: string;
  ownerLayer: string; declaring: string; declaringLayer: string;
  /** Hex access flags of the resolved original member, or "-". */
  access: string;
  missingAncestor: string;
  /** `Declaring.name:descriptor` of a same-name original with another descriptor, or "-". */
  sameName: string;
};

/** `owner.name(desc)ret` for methods, `owner.name:desc` for fields. */
export const shimKey = (r: { owner: string; name: string; descriptor: string; kind?: string }) =>
  `${r.owner}.${r.name}${r.kind === "field" ? ":" : ""}${r.descriptor}`;

const LINK_COLUMNS = ["kind", "owner", "name", "descriptor", "audit", "resolution", "owner_layer", "declaring",
  "declaring_layer", "access", "missing_ancestor", "same_name"];

export function parseShimLinks(text: string): ShimLinkRow[] {
  const [header, ...lines] = text.split(/\r?\n/).filter(Boolean);
  if (header !== LINK_COLUMNS.join("\t")) throw Error(`unexpected shim link header: ${header} (rebuild mchyper-server)`);
  return lines.map((line) => {
    const c = line.split("\t");
    if (c.length !== LINK_COLUMNS.length) throw Error(`bad shim link row: ${line}`);
    return {
      kind: c[0] as ShimLinkRow["kind"], owner: c[1], name: c[2], descriptor: c[3], audit: c[4], resolution: c[5],
      ownerLayer: c[6], declaring: c[7], declaringLayer: c[8], access: c[9], missingAncestor: c[10], sameName: c[11],
    };
  });
}

export type LinkCounts = {
  total: number;
  /** Declared or inherited, owner from the pinned game, loader or JDK. */
  resolved: number;
  /** Declared or inherited, but the owner ships only in the pack's mods. */
  resolvedInPackMods: number;
  /** Owner exists, no original member has this name + descriptor. */
  signatureBlind: number;
  /** ...of which an original has the same name with another descriptor. */
  descriptorMismatch: number;
  ownerMissing: number;
};

export const unresolved = (c: LinkCounts) => c.signatureBlind + c.ownerMissing;

export function countLinks(rows: ShimLinkRow[], kind: ShimLinkRow["kind"]): LinkCounts {
  const c: LinkCounts = { total: 0, resolved: 0, resolvedInPackMods: 0, signatureBlind: 0, descriptorMismatch: 0, ownerMissing: 0 };
  for (const r of rows) {
    if (r.kind !== kind) continue;
    c.total++;
    if (r.resolution === "declared" || r.resolution === "inherited") {
      if (r.ownerLayer === "mods") c.resolvedInPackMods++;
      else c.resolved++;
    } else if (r.resolution === "signature-blind") {
      c.signatureBlind++;
      if (r.sameName !== "-") c.descriptorMismatch++;
    } else if (r.resolution === "owner-missing") c.ownerMissing++;
    else throw Error(`unknown resolution ${r.resolution} for ${shimKey(r)}`);
  }
  return c;
}

// ---- Native-boundary oracle map -------------------------------------------

export const ORACLE_HEADER = ["owner", "name", "descriptor", "original", "call", "oracle_check", "scenario", "status"];
export const ORACLE_SCENARIO = "bun tools/mmt-oracle.ts check";
const ACC_STATIC = 0x0008, ACC_NATIVE = 0x0100, ACC_ABSTRACT = 0x0400;

/** What the shim stands in for: a real `native` leaf, original bytecode, an abstract slot, or nothing resolvable. */
export function originalKind(r: ShimLinkRow): string {
  if (r.resolution === "signature-blind" || r.resolution === "owner-missing") return r.resolution;
  const access = Number.parseInt(r.access, 16);
  if (access & ACC_NATIVE) return "native";
  if (access & ACC_ABSTRACT) return "abstract";
  return "bytecode";
}

function callKind(r: ShimLinkRow): string {
  if (r.name === "<init>") return "constructor";
  if (r.access === "-") return "unknown";
  return Number.parseInt(r.access, 16) & ACC_STATIC ? "static" : "instance";
}

/** The real-Java observation a shim needs before its output can count as oracle-verified. */
export function oracleCheck(r: ShimLinkRow): string {
  const kind = originalKind(r);
  if (kind === "signature-blind" || kind === "owner-missing") {
    return "fix the shim key first: no JDK 21 member has this owner+name+descriptor";
  }
  const via = r.declaring !== "-" && r.declaring !== r.owner ? ` declared by ${r.declaring}` : "";
  return `same ${callKind(r) === "instance" ? "receiver+" : ""}args${via}: return, exception, writes`;
}

export type OracleRow = Record<(typeof ORACLE_HEADER)[number], string>;

export function parseOracleMap(text: string): Map<string, OracleRow> {
  const out = new Map<string, OracleRow>();
  const lines = text.split(/\r?\n/).filter((l) => l && !l.startsWith("#"));
  if (!lines.length) return out;
  if (lines[0] !== ORACLE_HEADER.join("\t")) throw Error(`unexpected oracle map header: ${lines[0]}`);
  for (const line of lines.slice(1)) {
    const c = line.split("\t");
    const row = Object.fromEntries(ORACLE_HEADER.map((h, i) => [h, c[i] ?? ""])) as OracleRow;
    out.set(shimKey(row), row);
  }
  return out;
}

/**
 * Regenerates the oracle map for the current native-boundary method shims.
 * Keeps each existing row's `status` (`pending` or `verified <receipt>`), so a
 * recorded oracle result survives regeneration; drops rows of deleted shims.
 */
export function renderOracleMap(rows: ShimLinkRow[], previous: Map<string, OracleRow>): string {
  const boundary = rows.filter((r) => r.kind === "method" && r.audit === "native-boundary")
    .sort((a, b) => shimKey(a).localeCompare(shimKey(b)));
  const header = [
    "# Native-boundary shims: the real-Java oracle check each one needs before it counts as oracle-verified.",
    "# Generated by `bun tools/reference-coverage.ts --write-oracle-map`; edit only the status column",
    "# (`pending` or `verified <receipt>`). oracle_check: call the original member on JDK 21 and the shim with the",
    "# same receiver and arguments and compare the return value, thrown exception and writes to arguments/receiver.",
    "# original: what the shim stands in for (native leaf, original bytecode, abstract slot, or an unresolved key).",
  ];
  const body = boundary.map((r) => [r.owner, r.name, r.descriptor, originalKind(r), callKind(r), oracleCheck(r), ORACLE_SCENARIO,
    previous.get(shimKey(r))?.status || "pending"].join("\t"));
  return [...header, ORACLE_HEADER.join("\t"), ...body].join("\n") + "\n";
}

export type OracleCoverage = { boundary: number; mapped: number; verified: number; missing: string[]; stale: string[] };

export function oracleCoverage(rows: ShimLinkRow[], map: Map<string, OracleRow>): OracleCoverage {
  const boundary = rows.filter((r) => r.kind === "method" && r.audit === "native-boundary").map(shimKey);
  const live = new Set(boundary);
  const missing = boundary.filter((k) => !map.has(k));
  const stale = [...map.keys()].filter((k) => !live.has(k));
  const verified = boundary.filter((k) => map.get(k)?.status.startsWith("verified")).length;
  return { boundary: boundary.length, mapped: boundary.length - missing.length, verified, missing, stale };
}

// ---- Source locations -----------------------------------------------------

export type SourceFile = { path: string; lines: string[] };

/**
 * Best-effort `file:line` of a shim registration: a line holding the quoted
 * member name with the quoted descriptor within three lines (registrations
 * are `reg(loader, state, count, OWNER, "name", "desc", ...)` or table rows),
 * preferring files that mention the owner. Keys assembled at runtime from
 * other strings return undefined.
 */
export function locateShim(sources: SourceFile[], r: { owner: string; name: string; descriptor: string }): string | undefined {
  const name = JSON.stringify(r.name), desc = JSON.stringify(r.descriptor), owner = JSON.stringify(r.owner);
  let fallback: string | undefined;
  for (const file of sources) {
    const mentionsOwner = file.lines.some((l) => l.includes(owner));
    for (let i = 0; i < file.lines.length; i++) {
      if (!file.lines[i].includes(name)) continue;
      const window = file.lines.slice(Math.max(0, i - 3), i + 4).join("\n");
      if (!window.includes(desc)) continue;
      const hit = `${file.path}:${i + 1}`;
      if (mentionsOwner || window.includes(owner)) return hit;
      fallback ??= hit;
    }
  }
  return fallback;
}

// ---- Ratchet -------------------------------------------------------------

export type RatchetValues = {
  original: number; shims: number; staticShims: number; inventedOpen: number;
  /** Method shims whose key resolves to no original member (signature-blind + owner-missing). */
  unresolvedShims: number;
  /** Static field shims whose key resolves to no original field. */
  unresolvedStaticShims: number;
};

/** Problems that fail `--check`; a baseline value that is absent never fails (schema growth). */
export function ratchetProblems(now: RatchetValues, base: Partial<RatchetValues>, oracle?: OracleCoverage): string[] {
  const problems: string[] = [];
  const rose = (key: keyof RatchetValues, label: string) => {
    if (base[key] !== undefined && now[key] > (base[key] as number)) problems.push(`${label} rose ${base[key]} -> ${now[key]}`);
  };
  rose("shims", "hand-written shims");
  rose("staticShims", "hand-written static field values");
  rose("inventedOpen", "open invented semantics");
  rose("unresolvedShims", "shims with no original member (signature-blind or owner missing)");
  rose("unresolvedStaticShims", "static field shims with no original field (signature-blind or owner missing)");
  if (base.original !== undefined && now.original < base.original) problems.push(`original-bytecode refs fell ${base.original} -> ${now.original}`);
  if (oracle?.missing.length) {
    problems.push(`native-boundary shims without an oracle check row in docs/shim-oracle.tsv: ${oracle.missing.length} ` +
      `(${oracle.missing.slice(0, 3).join(", ")}${oracle.missing.length > 3 ? ", ..." : ""}); run --write-oracle-map`);
  }
  return problems;
}
