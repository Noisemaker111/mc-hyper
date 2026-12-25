// Cuts observed facts into steps and sets MC Hyper's beside what stock did every time.
import type { Fact, Facet } from "./facts.ts";

export type Mark = { name: string; from: number; to: number };
/** What a step came to: the last value of everything it changed, and what happened in it. */
export type Step = { changed: Map<string, string>; happened: Set<string>; touched: Set<string>; facets: Map<string, Facet> };
/** One step of the pack: what every take of stock agreed on, and all that any take did. */
export type Expected = { name: string; from: number; to: number; must: [Facet, string, string | null][]; may: string[] };

/** How far from its recorded moment a thing may happen, in milliseconds. */
export const GRACE = 500;

type Line = { at: number; value: string }[];
export class Timeline {
  readonly states = new Map<string, Line>();
  readonly events = new Map<string, number[]>();
  readonly facets = new Map<string, Facet>();
  constructor(facts: Fact[]) {
    for (const f of facts) {
      this.facets.set(f.key, f.facet);
      if (f.event) {
        const times = this.events.get(f.key);
        if (times) times.push(f.at); else this.events.set(f.key, [f.at]);
      }
      else {
        const line = this.states.get(f.key) ?? [];
        if (!line.length) this.states.set(f.key, line);
        line.push({ at: f.at, value: f.value });
      }
    }
  }
  value(key: string, at: number): string | undefined {
    let last: string | undefined;
    for (const e of this.states.get(key) ?? []) { if (e.at > at) break; last = e.value; }
    return last;
  }
  /** Every value a key held at some moment of a stretch. */
  held(key: string, from: number, to: number): (string | undefined)[] {
    return [this.value(key, from), ...(this.states.get(key) ?? []).filter((e) => e.at > from && e.at <= to).map((e) => e.value)];
  }
  step(from: number, to: number): Step {
    const changed = new Map<string, string>(), happened = new Set<string>(), touched = new Set<string>();
    for (const [key, line] of this.states) {
      if (!line.some((e) => e.at > from && e.at <= to)) continue;
      touched.add(key);
      // A thing first told of in this step changed only if it was told of twice, differently.
      const after = this.value(key, to)!, first = key.startsWith("block ") ? line[0].value : undefined;
      if ((this.value(key, from) ?? first ?? (/^(window )?slot |^cursor/.test(key) ? "empty" : undefined)) !== after) changed.set(key, after);
    }
    for (const [key, times] of this.events) if (times.some((t) => t > from && t <= to)) happened.add(key);
    return { changed, happened, touched, facets: this.facets };
  }
}

/** What all takes of a step agree on. Anything they do not is chance, and chance is not scored. */
export function agree(takes: { line: Timeline; marks: Mark[] }[]): Expected[] {
  return takes[0].marks.map((mark, i) => {
    const steps = takes.map((t) => {
      if (t.marks[i]?.name !== mark.name) throw new Error(`the takes differ at step ${i}: ${mark.name} / ${t.marks[i]?.name}`);
      return t.line.step(t.marks[i].from, t.marks[i].to);
    });
    const must: Expected["must"] = [];
    for (const [key, value] of steps[0].changed) if (steps.every((s) => s.changed.get(key) === value)) must.push([steps[0].facets.get(key)!, key, value]);
    for (const key of steps[0].happened) if (steps.every((s) => s.happened.has(key))) must.push([steps[0].facets.get(key)!, key, null]);
    const may = new Set(steps.flatMap((s) => [...s.touched, ...s.happened]));
    for (const [, key] of must) may.delete(key);
    return { ...mark, must, may: [...may].sort() };
  });
}

export type Result = { feature: string; matched: boolean; wrong: string[] };

/** One result per step and facet stock had something to say about, and one for all that nobody asked for. */
export function score(round: string, expected: Expected[], ours: Timeline, shown = 6): Result[] {
  const out: Result[] = [];
  const stray: string[] = [];
  // A mob is heard at every so many blocks walked, its pushes and strolls included: stock's own takes put the
  // same step into different steps of the round. So it has to be heard in the round, and only a mob stock never
  // heard walking is heard too much.
  const walks = (key: string) => /^sound entity\..+\.step( |$)/.test(key);
  const heard = new Set(expected.flatMap((s) => [...s.must.map((m) => m[1]), ...s.may]).filter(walks));
  expected.forEach((step, i) => {
    const by = new Map<Facet, string[]>();
    for (const [facet, key, value] of step.must) {
      const wrong = by.get(facet) ?? [];
      by.set(facet, wrong);
      if (value === null) {
        if (!(ours.events.get(key) ?? []).some((t) => walks(key) || (t > step.from - GRACE && t <= step.to + GRACE))) wrong.push(`missing: ${key}`);
      } else {
        const had = ours.held(key, step.to - GRACE, step.to + GRACE);
        if (!had.includes(value)) wrong.push(`${key}: stock ${value}, ours ${had.at(-1) ?? "nothing"}`);
      }
    }
    const known = new Set([expected[i - 1], step, expected[i + 1]].flatMap((s) => (s ? [...s.must.map((m) => m[1]), ...s.may] : [])));
    const got = ours.step(step.from, step.to);
    for (const key of [...got.changed.keys(), ...got.happened]) {
      if (known.has(key) || heard.has(key)) continue;
      const facet = got.facets.get(key)!, said = `not in stock: ${key}${got.changed.has(key) ? ` = ${got.changed.get(key)}` : ""}`;
      (by.get(facet) ?? stray).push(said);
    }
    for (const [facet, wrong] of by) {
      out.push({ feature: `${round}/${step.name}${facet === "world" ? "" : `#${facet}`}`, matched: !wrong.length, wrong: wrong.slice(0, shown) });
    }
  });
  out.push({ feature: `${round}/nothing-stock-does-not-do`, matched: !stray.length, wrong: stray.slice(0, shown) });
  return out;
}

/** Whole-view facts, one feature for each kind: every chunk's blocks, its light, a registry, a saved field. */
export function whole(round: string, expected: [string, string][], ours: (key: string) => string | undefined, shown = 6): Result[] {
  const by = new Map<string, string[]>();
  for (const [key, value] of expected) {
    const kind = key.startsWith("saved-player") ? key.replace(" ", "-") : /^(registry|tags|configuration) /.test(key) ? key.replaceAll(" ", "-") : key.split(" ")[0];
    const wrong = by.get(kind) ?? [];
    by.set(kind, wrong);
    const mine = ours(key);
    if (mine !== value) wrong.push(`${key}: stock ${value.slice(0, 160)}, ours ${mine?.slice(0, 160) ?? "nothing"}`);
  }
  return [...by].map(([kind, wrong]) => ({ feature: `${round}/${kind}`, matched: !wrong.length, wrong: [...(wrong.length > shown ? [`${wrong.length} differ`] : []), ...wrong.slice(0, shown)] }));
}
