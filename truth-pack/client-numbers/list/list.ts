/**
 * The list: everything the 1.21.1 client does, as `AskList.java` read it from the client's own jar, each marked by the
 * scorer's checks of it. No status is kept by hand; `not-proven.tsv` can only take one away.
 */
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { gunzipSync } from "node:zlib";

export interface Thing { kind: string; name: string; where: string; proof: string }
/** `told`: vanilla did something in at least one case. `unused`: why it says nothing of the client a player runs. */
export interface Feature { id: string; pass: boolean; told: boolean; unused?: string }
/**
 * proven   vanilla was asked, it did something, every answer of ours equals it, and the client uses what answered
 * differs  some answer of ours is another
 * silent   every answer is right, but in every case asked vanilla does nothing: a client without it passes too
 * unused   every answer is right, but it comes from code the client never runs, or is kept and never looked at
 * unasked  vanilla was not asked, or not in a way that could tell (`not-proven.tsv`)
 */
export type State = "proven" | "differs" | "silent" | "unused" | "unasked";
export type Marked = Thing & { state: State; why: string };

const rows = (text: string) => text.trimEnd().split("\n").filter((l) => l && !l.startsWith("#")).map((l) => l.split("\t"));
export const things = (): Thing[] => rows(gunzipSync(readFileSync(join(import.meta.dir, "list.tsv.gz"))).toString()).map(([kind, name, where, proof]) => ({ kind: kind!, name: name!, where: where!, proof: proof ?? "" }));

/** Entries whose checks cannot tell, and why: kind, a pattern of the whole name, reason. */
export const notProven = () => rows(readFileSync(join(import.meta.dir, "not-proven.tsv"), "utf8")).map(([kind, name, why]) => ({ kind: kind!, name: new RegExp(`^(?:${name})$`), why: why! }));

/** What every match of a pattern begins with, one text for each way it can begin; [""] when that cannot be told. */
export function beginnings(pattern: string): string[] {
  const ways: string[] = [];
  let deep = 0, from = 0;
  for (let i = 0; i < pattern.length; i++) {
    const c = pattern[i]!;
    if (c === "\\") i++; else if (c === "[") { while (pattern[++i] !== "]") if (pattern[i] === "\\") i++; }
    else if (c === "(") deep++; else if (c === ")") deep--; else if (c === "|" && !deep) { ways.push(pattern.slice(from, i)); from = i + 1; }
  }
  ways.push(pattern.slice(from));
  const starts = ways.flatMap((way) => {
    const [, either, rest] = /^\^(?:\(([\w|-]+)\)(?![*+?{]))?(.*)$/s.exec(way) ?? [];
    if (rest === undefined) return [""];
    let text = "";
    for (let i = 0; i < rest.length; i++) {
      const c = rest[i]!, plain = c === "\\" ? (/\W/.test(rest[i + 1] ?? "a") ? rest[++i]! : undefined) : /[\^$.*+?()[\]{}|]/.test(c) ? undefined : c;
      if (plain === undefined || /[*?{]/.test(rest[i + 1] ?? "")) break;
      text += plain;
    }
    return (either?.split("|") ?? [""]).map((e) => e + text);
  });
  // One that begins as another does is found with it.
  return [...new Set(starts)].filter((s, _, all) => !all.some((o) => o !== s && s.startsWith(o)));
}

export function mark(list: Thing[], features: Feature[], weak = notProven()): Marked[] {
  for (const w of weak) if (!w.why || !list.some((t) => t.kind === w.kind && w.name.test(t.name))) throw new Error(`not-proven.tsv names nothing on the list, or gives no reason: ${w.kind} ${w.name.source}`);
  // Each pattern is tried only on the checks that begin as it does, found in a sorted list: trying all of them took most of a run.
  const sorted = features.map((f, nth) => ({ f, nth })).sort((a, b) => (a.f.id < b.f.id ? -1 : a.f.id > b.f.id ? 1 : a.nth - b.nth)), cache = new Map<string, Feature[]>();
  const asked = (proof: string) => {
    let got = cache.get(proof);
    if (!got) {
      const re = new RegExp(proof), found: typeof sorted = [];
      for (const start of beginnings(proof)) {
        let low = 0;
        for (let high = sorted.length; low < high; ) { const mid = (low + high) >> 1; if (sorted[mid]!.f.id < start) low = mid + 1; else high = mid; }
        for (; low < sorted.length && sorted[low]!.f.id.startsWith(start); low++) if (re.test(sorted[low]!.f.id)) found.push(sorted[low]!);
      }
      cache.set(proof, (got = found.sort((a, b) => a.nth - b.nth).map((x) => x.f)));
    }
    return got;
  };
  return list.map((t) => {
    const checks = t.proof ? asked(t.proof) : [], wrong = checks.filter((c) => !c.pass), is = (state: State, why = ""): Marked => ({ ...t, state, why });
    if (!checks.length) return is("unasked", "vanilla is not asked");
    if (wrong.length) return is("differs", `${wrong.length} of ${checks.length} checks: ${wrong[0]!.id}`);
    const why = weak.find((w) => w.kind === t.kind && w.name.test(t.name))?.why;
    if (why) return is("unasked", why);
    const live = checks.filter((c) => !c.unused);
    if (!live.length) return is("unused", checks[0]!.unused);
    return live.some((c) => c.told) ? is("proven") : is("silent", "vanilla does nothing in any case asked");
  });
}

export function totals(marked: Marked[]) {
  const count = (of: Marked[]) => { const n = (s: State) => of.filter((t) => t.state === s).length; return { matched: n("proven"), differs: n("differs"), silent: n("silent"), unused: n("unused"), unasked: n("unasked"), total: of.length }; };
  const parts = [...Map.groupBy(marked, (t) => t.kind)].map(([name, of]) => ({ name, ...count(of) })).sort((a, b) => b.total - b.matched - (a.total - a.matched));
  return { product: "Hyper MC client, whole list", ...count(marked), parts };
}
