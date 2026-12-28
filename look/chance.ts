// For each failing feature: how often a stock take fails it when judged by the other eight,
// and what the old five takes said of the keys we are now failed on.
import { readFileSync } from "node:fs";
import { gunzipSync } from "node:zlib";
import { agree, nameOf, score, Timeline } from "./src/truth-pack/server/compare.ts";
import { frames, lines, marks, onClockOf } from "./src/truth-pack/server/pack.ts";
import { observeAny } from "./src/truth-pack/server/seen.ts";
import { version } from "./src/truth-pack/server/wire.ts";

const load = (p: string) => JSON.parse(gunzipSync(readFileSync(p)).toString());
const failing = readFileSync("s.log", "utf8").split("\n");
const wrong = new Map<string, string[]>();
let cur: string[] | null = null;
for (const l of failing) {
  if (l.startsWith("DIFFER ")) wrong.set(l.slice(7).trim(), (cur = []));
  else if (cur && l.startsWith("         ")) cur.push(l.trim());
  else cur = null;
}
const v = version("1.21.1");
for (const round of ["fabric", "neoforge"]) {
  const now = load(`src/truth-pack/server/pack/wide-${round}.json.gz`), old = load(`old/truth-pack/server/pack/wide-${round}.json.gz`);
  const dir = `takes/${round}/_temp/raw/hyper-server-wide/${round}`;
  const counts = new Map<string, { n: number; why: Set<string> }>();
  for (const s of [0, 1]) {
    const all = Array.from({ length: 9 }, (_, t) => lines(gunzipSync(readFileSync(`${dir}/${t}-${s}.trace.gz`)).toString()));
    const cut = marks(all, 0), alive = v.id("play", "toServer", "keep_alive").toString(16).padStart(2, "0");
    const facts = all.map((l) => observeAny(frames(l, 0), v, { plain: false, learned: now.learned }));
    const on = (t: number, o: number) => onClockOf({ all: all[t], marks: cut[t] }, { all: all[o], marks: cut[o] }, 0, alive);
    const held = (t: number, o: number) => {
      const clock = on(t, o);
      return new Timeline(facts[t].map((f) => { const i = cut[t].findIndex((m) => f.at > m.from && f.at <= m.to), at = clock(f.at); return { ...f, at: i >= 0 && cut.some((c) => c[i].waits) ? Math.min(at, cut[o][i].to) : at }; }));
    };
    for (let t = 0; t < 9; t++) {
      const others = [...Array(9).keys()].filter((o) => o !== t);
      const exp = agree(others.map((o) => ({ line: new Timeline(facts[o]), marks: cut[o], on: on(o, others[0]) })));
      // Judged only on what the pack demands, so that what is already let off does not count.
      const pack = now.sessions[s].steps;
      const only = exp.map((e, i) => {
        const keys = new Set(pack[i].must.map((m: any) => m[1]));
        return { ...e, must: e.must.filter((m) => keys.has(m[1])), may: [...new Set([...e.may, ...pack[i].may])] };
      });
      for (const r of score(round, only, held(t, others[0]), 6)) if (!r.matched) {
        const c = counts.get(r.feature) ?? { n: 0, why: new Set<string>() };
        counts.set(r.feature, c);
        c.n++;
        r.wrong.forEach((w) => c.why.add(w.slice(0, 140)));
      }
    }
  }
  for (const [feature, why] of wrong) {
    if (!feature.startsWith(round + "/")) continue;
    const c = counts.get(feature);
    console.log(`\n## ${feature}: ${c?.n ?? 0} of 9 takes fail it judged by the other 8`);
    for (const w of c?.why ?? []) console.log("   stock: " + w);
    // What old and new say of each key we fail on, at that step.
    for (const s of [0, 1]) now.sessions[s].steps.forEach((step: any, i: number) => {
      if (nameOf(round, step, "world") !== feature.split("#")[0]) return;
      const before = old.sessions[s].steps.find((o: any) => o.name === step.name);
      for (const line of why) {
        const key = [...new Set([...step.must.map((m: any) => m[1]), ...step.may, ...(before?.may ?? [])])].filter((k: any) => line.includes(k)).sort((a: any, b: any) => b.length - a.length)[0] as string | undefined;
        if (!key) { console.log(`   ours: ${line.slice(0, 160)}  [key not in this step]`); continue; }
        const show = (p: any) => !p ? "no step" : (p.must.filter((m: any) => m[1] === key).map((m: any) => `${String(m[2]).slice(0, 30)} @${m[3]}..${m[4]}${m[5] != null ? ` x${m[5]}-${m[6]}` : ""}`).join("; ") || "-") + (p.may.includes(key) ? " (may)" : "");
        console.log(`   ours: ${line.slice(0, 160)}\n       now ${show(step)}\n       old ${show(before)}`);
      }
    });
  }
}
