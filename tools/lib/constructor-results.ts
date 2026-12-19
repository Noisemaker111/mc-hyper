import assert from "node:assert/strict";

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

// Roll up member misses by declaring owner as a second view. Keep the exact
// signature under each group and leave non-linkage errors alone. A family
// is a candidate for a shared fix, never proof that the causes are identical.
export function family(error: string) {
  const match = /^(field|method) not found: ([^.:\s]+)\./.exec(error);
  return match ? match[1] + " lookup on " + match[2] : error;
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

export function compare(before: Attempt[], after: Attempt[]) {
  assert.equal(before.length, after.length);
  const changed = [];
  for (const [i, a] of before.entries()) {
    const b = after[i];
    assert(a.jar === b.jar && a.owner === b.owner && a.id === b.id && a.descriptor === b.descriptor,
      "Cannot compare different constructors");
    const writesChanged = a.writes.join(",") !== b.writes.join(",");
    if (a.status === b.status && a.error === b.error && !writesChanged) continue;
    changed.push({jar: a.jar, owner: a.owner, before: a.error || a.status, after: b.error || b.status, writesChanged});
  }
  return {
    newlyReturned: changed.filter(c => c.before !== "returned" && c.after === "returned").length,
    returnToFailure: changed.filter(c => c.before === "returned" && c.after !== "returned").length,
    changedFailure: changed.filter(c => c.before !== "returned" && c.after !== "returned" && c.before !== c.after).length,
    changed,
  };
}
