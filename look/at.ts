// Stock's first take beside ours in one step: the player's input, and every fact whose key matches.
import { readFileSync } from "node:fs";
import { gunzipSync, gzipSync } from "node:zlib";
import { frames, lines, marks } from "./src/truth-pack/server/pack.ts";
import { observeAny } from "./src/truth-pack/server/seen.ts";
import { version } from "./src/truth-pack/server/wire.ts";

const [round, step, filter, from = "0", to = "99999"] = process.argv.slice(2);
const pack = JSON.parse(gunzipSync(readFileSync(`src/truth-pack/server/pack/wide-${round}.json.gz`)).toString());
const v = version("1.21.1"), want = new RegExp(filter);
const stock = readFileSync(`takes/${round}/_temp/raw/hyper-server-wide/${round}/0-0.trace.gz`);
for (const [who, text] of [["stock", gunzipSync(stock).toString()], ["ours", readFileSync(`ans/sent-mods/${round}/0.answers`, "utf8")]]) {
  // The answers file leads with the kind, the trace with the moment.
  // As the scorer does: the player's commands from stock's trace, with what we answered.
  const all = who === "ours" ? [...lines(pack.sessions[0].input).filter((l: any) => l.kind === "C" || l.kind === "D"), ...lines(text.split("\n").filter(Boolean).map((l) => l.replace(/^(\S+) (\S+)/, "$2 $1")).join("\n"))].sort((a: any, b: any) => a.at - b.at) : lines(text);
  const mark = (who === "ours" ? pack.sessions[0].steps : marks([all], 0)[0]).find((m: any) => m.name === step);
  if (!mark) { console.log(who, "no such step"); continue; }
  console.log(`== ${who} ${step} ${mark.from}..${mark.to}`);
  const facts = observeAny(frames(all, 0), v, { plain: false, learned: pack.learned });
  for (const f of facts) if (f.at > mark.from + +from && f.at <= Math.min(mark.to, mark.from + +to) && want.test(f.key)) console.log(f.at - mark.from, f.facet, f.key, "=", String(f.value).slice(0, 90));
  if (who === "stock") for (const l of all) if (l.kind === "C" && l.at > mark.from + +from && l.at <= mark.from + +to) console.log("   cmd", l.at - mark.from, l.rest.slice(0, 100));
}
