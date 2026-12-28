import { readFileSync } from "node:fs"; import { gunzipSync } from "node:zlib";
const [round, step, a, b] = process.argv.slice(2);
const p = JSON.parse(gunzipSync(readFileSync(`src/truth-pack/server/pack/wide-${round}.json.gz`)).toString());
const m = p.sessions[0].steps.find((s: any) => s.name === step);
for (const l of p.sessions[0].input.split("\n")) { const [at, k, rest] = l.split(" "); if (+at < m.from + +a || +at > m.from + +b || k !== "C") continue;
  const h = Buffer.from(rest, "hex");
  if (h[0] === 0x1b) console.log(+at - m.from, "pos", h.readDoubleBE(1).toFixed(2), h.readDoubleBE(9).toFixed(2), h.readDoubleBE(17).toFixed(2));
  else if (h[0] === 0x38) { const v = h.readBigUInt64BE(2); const s = (x: bigint, bits: bigint) => Number(BigInt.asIntN(Number(bits), x)); console.log(+at - m.from, "use", s(v >> 38n, 26n), s(v, 12n), s(v >> 12n, 26n)); } }
