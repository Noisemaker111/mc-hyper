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
    for (let t = 0; t < 9; t++) for (const r of score(round, now.sessions[s].steps, held(t, 0), 4)) if (!r.matched) {
      const c = counts.get(r.feature) ?? { n: 0, why: new Set<string>() };
      counts.set(r.feature, c); c.n++; r.wrong.forEach((w) => c.why.add(w.slice(0, 120)));
    }
  }
  for (const [feature] of wrong) if (feature.startsWith(round + "/")) console.log(feature, counts.get(feature)?.n ?? 0, [...(counts.get(feature)?.why ?? [])].slice(0, 2).join(" | "));
  console.log("stock fails, ours passes:", [...counts.keys()].filter((f) => !wrong.has(f)));
}
