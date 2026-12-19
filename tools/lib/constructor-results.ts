import assert from "node:assert/strict";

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
export function platformErrors(text: string, rows: Attempt[], match?: string) {
  const byCaller = new Map(rows.map(row => [row.jar + "\t" + row.owner, row]));
  const affected = new Set<Attempt>();
  const matching = new Set<Attempt>();
  const causes = new Map<string, Set<number>>();
  const first = new Map<string, Set<number>>();
  const windows = new Set<number>(), jdk = new Set<number>(), libraries = new Set<number>();
  for (const line of text.split(/\r?\n/).filter(Boolean)) {
    const fields = line.split("\t");
    const [jar, caller, owner, error] = fields;
    const row = byCaller.get(jar + "\t" + caller);
    assert(fields.length === 4 && row && owner && error, "Invalid platform error or unknown caller");
    const key = owner + ": " + error;
    if (match && key.includes(match)) matching.add(row);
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
    returned: [...affected].filter(r => r.status === "returned").length,
    returnedWithoutInitError: rows.filter(r => r.status === "returned" && !affected.has(r)).length,
    byOwner: {windows: windows.size, otherJdk: jdk.size, libraries: libraries.size},
    first: [...first].map(([error, jars]) => ({error, jars:[...jars]}))
      .sort((a,b) => b.jars.length - a.jars.length || a.error.localeCompare(b.error)),
    jars: new Set([...affected].map(r => r.jar)).size,
    ranked: [...causes].map(([error, jars]) => ({error, jars:[...jars]}))
      .sort((a,b) => b.jars.length - a.jars.length || a.error.localeCompare(b.error)),
  };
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

export function compare(before: Attempt[], after: Attempt[]) {
  assert.equal(before.length, after.length);
  const changed = [];
  for (const [i, a] of before.entries()) {
    const b = after[i];
    assert(a.jar === b.jar && a.owner === b.owner && a.id === b.id && a.descriptor === b.descriptor,
      "Cannot compare different constructors");
    const writesChanged = a.writes.join(",") !== b.writes.join(",");
    if (a.status === b.status && stableError(a.error) === stableError(b.error) && !writesChanged) continue;
    changed.push({jar: a.jar, owner: a.owner, before: a.error || a.status, after: b.error || b.status, writesChanged});
  }
  return {
    newlyReturned: changed.filter(c => c.before !== "returned" && c.after === "returned").length,
    returnToFailure: changed.filter(c => c.before === "returned" && c.after !== "returned").length,
    changedFailure: changed.filter(c => c.before !== "returned" && c.after !== "returned" && stableError(c.before) !== stableError(c.after)).length,
    changed,
  };
}
