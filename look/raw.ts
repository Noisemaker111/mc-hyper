import { readFileSync } from "node:fs"; import { gunzipSync } from "node:zlib";
import { lines, marks } from "./src/truth-pack/server/pack.ts"; import { version } from "./src/truth-pack/server/wire.ts";
const [round, step, a, b] = process.argv.slice(2); const v = version("1.21.1");
const all = lines(gunzipSync(readFileSync(`takes/${round}/_temp/raw/hyper-server-wide/${round}/0-0.trace.gz`)).toString());
const m = marks([all], 0)[0].find((x: any) => x.name === step)!;
for (const l of all) { if (l.at < m.from + +a || l.at > m.from + +b) continue; if (l.kind !== "S" && l.kind !== "C") { console.log(l.at - m.from, l.kind, l.rest.slice(0, 80)); continue; }
  const h = Buffer.from(l.rest, "hex"); const name = v.name("play", l.kind === "S" ? "toClient" : "toServer", h[0]);
  if (/keep_alive|time|light|chunk/.test(name)) continue;
  console.log(l.at - m.from, l.kind, name, l.rest.slice(2, 50)); }
