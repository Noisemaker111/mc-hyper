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

export function mark(list: Thing[], features: Feature[], weak = notProven()): Marked[] {
  for (const w of weak) if (!w.why || !list.some((t) => t.kind === w.kind && w.name.test(t.name))) throw new Error(`not-proven.tsv names nothing on the list, or gives no reason: ${w.kind} ${w.name.source}`);
  const byFamily = Map.groupBy(features, (f) => f.id.slice(0, f.id.indexOf("."))), cache = new Map<string, Feature[]>();
  const asked = (proof: string) => {
    let got = cache.get(proof);
    if (!got) {
      // Almost every pattern begins with one family's name: only its checks are looked through.
      const family = /^\^([a-z_-]+)\\\.(?!.*\|\^)/.exec(proof)?.[1], re = new RegExp(proof);
      cache.set(proof, (got = (family ? byFamily.get(family) ?? [] : features).filter((f) => re.test(f.id))));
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
