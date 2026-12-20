import assert from "node:assert/strict";
import {ACC_STATIC, parseClass, zipEntries, type ClassFile} from "./jar";

export async function verifyArchives(inputs: string[], onVerified: (checked: number) => void) {
  let next = 0, checked = 0;
  await Promise.all(Array.from({length: Math.min(4, inputs.length)}, async () => {
    while (next < inputs.length) {
      const [, expected, path] = inputs[next++].split("\t");
      const hash = new Bun.CryptoHasher("sha256");
      for await (const chunk of Bun.file(path).stream()) hash.update(chunk);
      assert.equal(hash.digest("hex"), expected, "Changed archive " + path);
      onVerified(++checked);
    }
  }));
}

export type Attempt = {
  jar: number;
  owner: string;
  id: string;
  descriptor: string;
  status: string;
  error: string;
  writes: string[];
};

export function attempts(text: string, selected: string[]): Attempt[] {
  const rows = text.split(/\r?\n/);
  if (rows.at(-1) === "") rows.pop();
  assert.equal(rows.length, selected.length, "Incomplete constructor run");
  return rows.map((line, i) => {
    const fields = line.split("\t");
    assert.equal(fields.length, 7);
    const [jar, owner, id, descriptor, status, error, writes] = fields;
    assert.equal(jar + "\t" + owner, selected[i], "Wrong entrypoint or order");
    assert(["filtered", "unreadable", "unsupported_constructor", "failed", "returned"].includes(status));
    assert.equal(status === "failed", !!error, "Missing or unexpected failure");
    if (status === "failed" || status === "returned") assert(id && descriptor);
    return {jar: Number(jar), owner, id, descriptor, status, error, writes: writes ? writes.split(",") : []};
  });
}

// The first argument is a per-run heap handle. The field slot and owner
// still distinguish failures. Preserve raw errors in attempts and changes.
function stableError(error: string) {
  return error.replace(/FieldOutOfBounds\(\d+, (\d+)\)/g, "FieldOutOfBounds(handle, $1)");
}

// Roll up member misses by declaring owner as a second view. Keep the exact
// signature under each group and leave non-linkage errors alone. A family
// is a candidate for a shared fix, never proof that the causes are identical.
export function family(error: string) {
  const match = /^(field|method) not found: ([^.:\s]+)\./.exec(error);
  return match ? match[1] + " lookup on " + match[2] : stableError(error);
}

// Never add jar counts across overlapping groups.
export function summarize(rows: Attempt[], jarCount: number) {
  const groups = new Map<string, Attempt[]>();
  const failed = new Set<number>(), tried = new Set<number>(), returned = new Set<number>();
  const counts: Record<string, number> = {};
  for (const r of rows) {
    assert(Number.isInteger(r.jar) && r.jar >= 1 && r.jar <= jarCount);
    counts[r.status] = (counts[r.status] ?? 0) + 1;
    if (r.status === "returned") returned.add(r.jar);
    if (r.status !== "returned" && r.status !== "failed") continue;
    tried.add(r.jar);
    if (!r.error) continue;
    failed.add(r.jar);
    if (!groups.has(r.error)) groups.set(r.error, []);
    groups.get(r.error)!.push(r);
  }
  const ranked = [...groups].map(([error, group]) => ({
    error, jars: [...new Set(group.map(g => g.jar))], callers: group.map(g => g.owner),
    partialWrites: group.filter(g => g.writes.length > 0).length,
  })).sort((a, b) => b.jars.length - a.jars.length || b.callers.length - a.callers.length ||
    a.error.localeCompare(b.error));
  const top = new Set(ranked.slice(0, 12).flatMap(g => g.jars));
  const byFamily = new Map<string, typeof ranked>();
  for (const group of ranked) {
    const key = family(group.error);
    if (!byFamily.has(key)) byFamily.set(key, []);
    byFamily.get(key)!.push(group);
  }
  const families = [...byFamily].map(([name, groups]) => ({
    name, jars: [...new Set(groups.flatMap(g => g.jars))],
    errors: groups.map(g => g.error),
  })).sort((a,b) => b.jars.length - a.jars.length || a.name.localeCompare(b.name));
  const topFamilies = new Set(families.slice(0, 12).flatMap(g => g.jars));
  return {
    jarCount, attemptedJars: tried.size, noAttempt: jarCount - tried.size, failedJars: failed.size,
    returnedAndFailed: [...returned].filter(j => failed.has(j)).length,
    top12Jars: top.size, top12FamilyJars: topFamilies.size, counts, signatures: ranked.length, ranked, families,
  };
}

// A tolerated platform failure may be unrelated to the terminal error.
// Report it separately, including when the constructor returned normally.
export function initializerEvents(text: string, rows: Attempt[]) {
  const byCaller = new Map(rows.map(row => [row.jar + "\t" + row.owner, row]));
  assert.equal(byCaller.size, rows.length, "Duplicate constructor");
  return text.split(/\r?\n/).filter(Boolean).map(line => {
    const fields = line.split("\t");
    const [jar, caller, owner, error] = fields;
    const row = byCaller.get(jar + "\t" + caller);
    assert(fields.length === 4 && row && owner && error, "Invalid platform error or unknown caller");
    assert(row.status === "failed" || row.status === "returned", "Initializer on unattempted entry");
    return {row, owner, error};
  });
}

export function platformErrors(text: string, rows: Attempt[], match?: string, legacyHandles = false) {
  const affected = new Set<Attempt>();
  const matching = new Set<Attempt>();
  const causes = new Map<string, Set<number>>();
  const first = new Map<string, Set<number>>();
  // Keep the first observed failure per returning entrypoint. Later events
  // can overlap or repeat, even within a single caller.
  const returns = new Map<string, {
    callers: {jar:number, owner:string}[];
    later: Map<string, Set<Attempt>>;
  }>();
  const firstReturn = new Map<Attempt,string>();
  const windows = new Set<number>(), jdk = new Set<number>(), libraries = new Set<number>();
  for (const {row, owner, error} of initializerEvents(text, rows)) {
    const raw = owner + ": " + error;
    const key = legacyHandles ? raw : stableError(raw);
    if (match && (key.includes(match) || raw.includes(match))) matching.add(row);
    if (row.status === "returned") {
      const previous = firstReturn.get(row);
      if (previous === undefined) {
        firstReturn.set(row, key);
        if (!returns.has(key)) returns.set(key, {callers:[], later:new Map()});
        returns.get(key)!.callers.push({jar:row.jar, owner:row.owner});
      } else {
        const later = returns.get(previous)!.later;
        if (!later.has(key)) later.set(key, new Set());
        later.get(key)!.add(row);
      }
    }
    // Completion order is observable. The earliest failure is a lead,
    // not proof that it caused the terminal error.
    if (!affected.has(row)) {
      if (!first.has(key)) first.set(key, new Set());
      first.get(key)!.add(row.jar);
    }
    affected.add(row);
    if (/^(java\/io\/WinNTFileSystem|sun\/nio\/fs\/Windows|sun\/awt\/windows\/)/.test(owner)) windows.add(row.jar);
    else if (/^(java|javax|jdk|sun|com\/sun)\//.test(owner)) jdk.add(row.jar);
    else libraries.add(row.jar);
    if (!causes.has(key)) causes.set(key, new Set());
    causes.get(key)!.add(row.jar);
  }
  const dirty = new Set(rows.filter(row => row.status === "failed" || affected.has(row)).map(row => row.jar));
  return {
    allReturnsClean: new Set(rows.filter(row => row.status === "returned" && !dirty.has(row.jar)).map(row => row.jar)).size,
    matching: match ? rows.filter(row => matching.has(row)) : undefined,
    callers: affected.size,
    returned: firstReturn.size,
    returnedFailures: [...returns].map(([error, {callers,later}]) => ({
      error, callers, jars:[...new Set(callers.map(c=>c.jar))],
      firstAcrossAllJars:first.get(error)!.size,
      later:[...later].map(([error,seen]) => ({error, callers:seen.size})),
    })).sort((a,b) => b.callers.length - a.callers.length || a.error.localeCompare(b.error)),
    returnedWithoutInitError: rows.filter(r => r.status === "returned" && !affected.has(r)).length,
    byOwner: {windows: windows.size, otherJdk: jdk.size, libraries: libraries.size},
    first: [...first].map(([error, jars]) => ({error, jars:[...jars]}))
      .sort((a,b) => b.jars.length - a.jars.length || a.error.localeCompare(b.error)),
    jars: new Set([...affected].map(r => r.jar)).size,
    ranked: [...causes].map(([error, jars]) => ({error, jars:[...jars]}))
      .sort((a,b) => b.jars.length - a.jars.length || a.error.localeCompare(b.error)),
  };
}

export function startupSummary(p:ReturnType<typeof progress>, errors:ReturnType<typeof platformErrors>, run?:string) {
  const failed = p.failedConstructors.value;
  const attempted = p.attemptedConstructors.value;
  const clean = attempted > 0 && failed === 0 && errors.returned === 0;
  const lines = [
    (clean ? "No errors recorded" : attempted ? "STARTUP ERRORS" : "NO STARTUP OBSERVATIONS") +
    " among " + attempted + " attempts. " + failed + " failed, " + errors.returned + "/" +
    p.returned.value + " returns had initializer errors.",
  ];
  for (const group of errors.returnedFailures.slice(0,5)) {
    lines.push(group.callers.length + "/" + errors.returned + " affected returns in " +
      group.jars.length + " jars first recorded " + group.error,
      "  First seen in " + group.firstAcrossAllJars + "/" + p.attemptedJars.value +
      " attempted jars including failures. Example callers " +
      group.callers.slice(0,2).map(c=>c.jar + " " + c.owner).join(", "));
    for (const next of group.later.slice(0,3))
      lines.push("  Later in " + next.callers + "/" + group.callers.length + " (overlap possible) " + next.error);
  }
  const first = errors.returnedFailures[0]?.error;
  if (first && run) {
    const quote = (s:string) => "'" + s.replaceAll("'", "''") + "'";
    lines.push("Inspect all matching callers in PowerShell (includes failed attempts)",
      "bun tools/pack-blockers.ts " + quote(run) + " --compare " + quote(run) + " --plan --match " + quote(first));
  }
  return {clean, text:lines.join("\n")};
}

// Keep the population attached to each measurement. A jar can have several
// constructors and can have both a successful and a failing entry point.
export function progress(report: ReturnType<typeof summarize>, errors: ReturnType<typeof platformErrors>) {
  const {counts, jarCount, attemptedJars, failedJars} = report;
  const returned = counts.returned ?? 0;
  const attempted = returned + (counts.failed ?? 0);
  const selected = Object.values(counts).reduce((a,b) => a+b, 0);
  const ratio = (value: number, total: number) => {
    assert(value >= 0 && value <= total, "Impossible progress count");
    return {value, total};
  };
  return {
    attemptedConstructors: ratio(attempted, selected),
    returned: ratio(returned, attempted),
    returnedWithoutInitError: ratio(errors.returnedWithoutInitError, attempted),
    returnedWithInitError: ratio(errors.returned, returned),
    failedConstructors: ratio(counts.failed ?? 0, attempted),
    attemptedJars: ratio(attemptedJars, jarCount),
    jarsWithoutAttempt: ratio(jarCount - attemptedJars, jarCount),
    jarsWithFailure: ratio(failedJars, attemptedJars),
    jarsWithAllAttemptsReturned: ratio(attemptedJars - failedJars, attemptedJars),
    jarsWithInitError: ratio(errors.jars, attemptedJars),
    jarsWithAllAttemptsClean: ratio(errors.allReturnsClean, attemptedJars),
  };
}

export function formatProgress(p: ReturnType<typeof progress>) {
  const fraction = ({value, total}: {value:number, total:number}) =>
    total ? value + "/" + total + " (" + (100 * value / total).toFixed(1) + "%)" : "0/0 (no observations)";
  return [
    "Constructors attempted out of selected entries " + fraction(p.attemptedConstructors),
    "Returned " + fraction(p.returned) + ", failed " + fraction(p.failedConstructors),
    "Returned without recorded initializer errors " + fraction(p.returnedWithoutInitError),
    "Recorded initializer errors among returns " + fraction(p.returnedWithInitError),
    "Jars attempted " + fraction(p.attemptedJars) + ", unattempted " + fraction(p.jarsWithoutAttempt),
    "Jars with at least one failure " + fraction(p.jarsWithFailure),
    "Jars where all attempted constructors returned " + fraction(p.jarsWithAllAttemptsReturned),
    "Jars with a recorded initializer error " + fraction(p.jarsWithInitError),
    "Jars where every attempt returned without recorded initializer errors " + fraction(p.jarsWithAllAttemptsClean),
  ].join("\n");
}

function initHistory(rows: Attempt[], text: string) {
  const history = new Map<Attempt, string[]>();
  for (const {row, owner, error} of initializerEvents(text, rows)) {
    if (!history.has(row)) history.set(row, []);
    history.get(row)!.push(owner + ": " + stableError(error));
  }
  return history;
}

// A repeated registration is an observable event even when its ID is unchanged.
function unmatched(events:string[], controls:string[]) {
  const left = new Map<string,number>();
  for (const key of controls) left.set(key,(left.get(key) ?? 0)+1);
  return events.filter(key=>{
    const count = left.get(key);
    if (!count) return true;
    left.set(key,count-1);
    return false;
  });
}

export function compare(before: Attempt[], after: Attempt[], errors?: {before:string, after:string}) {
  assert.equal(before.length, after.length);
  const prior = errors && initHistory(before, errors.before);
  const current = errors && initHistory(after, errors.after);
  const changed = [];
  for (const [i, a] of before.entries()) {
    const b = after[i];
    const firstAttempt = a.status === "unsupported_constructor" && !a.descriptor && !!b.descriptor &&
      (b.status === "failed" || b.status === "returned");
    assert(a.jar === b.jar && a.owner === b.owner && a.id === b.id && (a.descriptor === b.descriptor || firstAttempt),
      "Cannot compare different constructors");
    const writesChanged = a.writes.join(",") !== b.writes.join(",");
    const oldInit = prior?.get(a) ?? [], newInit = current?.get(b) ?? [];
    const initChanged = oldInit.length !== newInit.length || oldInit.some((v, j) => v !== newInit[j]);
    if (a.status === b.status && stableError(a.error) === stableError(b.error) && !writesChanged && !initChanged) continue;
    const priorWrites = new Set(a.writes), currentWrites = new Set(b.writes);
    changed.push({jar: a.jar, owner: a.owner, before: a.error || a.status, after: b.error || b.status, writesChanged,
      ...(firstAttempt && {firstAttempt:b.descriptor}),
      ...(writesChanged && {
        removedWrites:unmatched(a.writes,b.writes),
        addedWrites:unmatched(b.writes,a.writes),
      }),
      ...(errors && {cleanBefore:a.status === "returned" && !oldInit.length, cleanAfter:b.status === "returned" && !newInit.length}),
      ...(initChanged && {oldInit, newInit})});
  }
  return {
    firstAttempts: changed.filter(c => c.firstAttempt).length,
    ...(errors && {
      cleanGains: changed.filter(c => !c.cleanBefore && c.cleanAfter).length,
      cleanLosses: changed.filter(c => c.cleanBefore && !c.cleanAfter).length,
      initializerChanges: changed.filter(c => c.oldInit).length,
    }),
    registrationChanges: changed.filter(c => c.writesChanged).length,
    callersWithRemovedWrites: changed.filter(c => c.removedWrites?.length).length,
    newlyReturned: changed.filter(c => c.before !== "returned" && c.after === "returned").length,
    returnToFailure: changed.filter(c => c.before === "returned" && c.after !== "returned").length,
    changedFailure: changed.filter(c => c.before !== "returned" && c.after !== "returned" && stableError(c.before) !== stableError(c.after)).length,
    changed,
  };
}

// One diagnostic expansion at a time. A missing member is not evidence that
// the entire owner should replace an existing runtime implementation.
export function missingClasses(rows: Attempt[], lookup: (owner:string) => {name:string} | undefined, registry = "") {
  // Defining an owner changes initialization for every previously bound
  // static field. Require an explicit --support-class for such replacements.
  const bound = new Set(registry.split(/\r?\n/).filter(s => s && !s.includes("(")).map(s => s.split(".")[0]));
  const owners = new Set<string>();
  for (const row of rows) {
    if (row.status !== "failed") continue;
    const name = /^class not found: ([\w$]+(?:\/[\w$]+)+)$/.exec(row.error)?.[1];
    if (name && !bound.has(name) && lookup(name)?.name === name) owners.add(name);
  }
  return [...owners].sort();
}

// Only classify the compiler-generated enum surface after checking both the
// owner and the exact member against the pinned, non-executable declarations.
type Declaration = Pick<ClassFile, "name" | "access" | "superName" | "fields" | "methods">;
export function enumMember(error: string, lookup: (owner: string) => Declaration | undefined) {
  const miss = /^(method|field) not found: ([^.\s]+)\.([^:(]+)(.*)$/.exec(error);
  if (!miss) return false;
  const [, kind, owner, name, suffix] = miss;
  const type = "L" + owner + ";";
  const field = kind === "field";
  if (field ? suffix !== ":" + type : name !== "values" || suffix !== "()[" + type) return false;
  const decl = lookup(owner);
  const ACC_ENUM = 0x4000;
  if (!decl || decl.name !== owner || !(decl.access & ACC_ENUM) || decl.superName !== "java/lang/Enum") return false;
  const flags = field ? ACC_STATIC | ACC_ENUM : ACC_STATIC;
  return (field ? decl.fields : decl.methods).some(member =>
    member.name === name && member.desc === (field ? type : suffix) && (member.access & flags) === flags);
}

export function declarationLookup(bytes: Uint8Array, expected: string, code=false) {
  assert.equal(new Bun.CryptoHasher("sha256").update(bytes).digest("hex"), expected, "Changed declaration archive");
  const index = new Map(zipEntries(Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength))
    .map(entry => [entry.name, entry] as const));
  const cache = new Map<string, ClassFile>();
  return (owner: string) => {
    const entry = index.get(owner + ".class");
    if (!entry) return;
    if (!cache.has(owner)) cache.set(owner, parseClass(entry.read(), {code}));
    return cache.get(owner);
  };
}

// Select one ordered union. A caller can fail repeatedly while initializing,
// then return normally or fail in a different API. Each remains one attempt.
export function selectGroup(rows: Attempt[], initializers: string, patterns: string[],
                            lookup?: (owner: string) => Declaration | undefined) {
  assert(patterns.length || lookup, "Specify at least one group");
  assert(patterns.every(p => p.trim()), "Empty group pattern");
  const selectors = patterns.map(pattern => ({
    name: pattern, matches: (owner: string, error: string) =>
      (owner ? owner + ": " + error : error).includes(pattern) ||
      stableError(owner ? owner + ": " + error : error).includes(pattern),
  }));
  if (lookup) selectors.push({name:"enum members", matches: (_, error) => enumMember(error, lookup)});
  const events = initializerEvents(initializers, rows);
  const union = new Set<Attempt>(), direct = new Set<Attempt>();
  const jars = (items: Attempt[]) => new Set(items.map(row => row.jar)).size;
  const groups = selectors.map(({name, matches}) => {
    const terminal = rows.filter(row => row.status === "failed" && matches("", row.error));
    for (const row of terminal) direct.add(row);
    const hidden = events.filter(e => matches(e.owner, e.error)).map(e => e.row);
    const members = [...new Set([...terminal, ...hidden])];
    assert(members.length, "No previous failures matched " + name);
    for (const row of members) union.add(row);
    return {name, terminalJars:jars(terminal), initializerJars:jars(hidden), jars:jars(members),
      attempts:members.length, returned:members.filter(row => row.status === "returned").length};
  });
  const selected = rows.filter(row => union.has(row));
  return {groups, selected, jars:jars(selected), terminalJars:jars([...direct]),
    failedJars:jars(selected.filter(r => r.status === "failed")),
    attempts:selected.length, withWrites:selected.filter(r => r.writes.length).length};
}
