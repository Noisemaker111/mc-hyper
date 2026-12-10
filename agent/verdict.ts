// Parity verdict of patched runs from their agent manifests (out=DIR/manifest.json): shadow calls/verified/mismatches per patch,
// tracking pairs/skipped/shadow-checked, pass-2 state and store stop reason. Exit 1 if any mismatch or stopped store.
//   bun agent/verdict.ts .runs/t4/v7ab1 .runs/t4/f7ab1 ...   (a directory or a manifest.json)
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

let bad = 0;
const num = (n: number) => n.toLocaleString("en-US");
for (const arg of process.argv.slice(2)) {
  const file = existsSync(join(arg, "manifest.json")) ? join(arg, "manifest.json") : arg;
  const m = JSON.parse(readFileSync(file, "utf8"));
  console.log(`${arg}  (${m.agent?.phase}, up ${m.agent?.uptimeSeconds}s)`);
  for (const s of m.shadow ?? []) {
    if (s.mismatches) bad++;
    console.log(`  shadow ${s.id.padEnd(16)} ${s.state.padEnd(10)} calls ${num(s.calls)}, verified ${num(s.verified)}, mismatches ${s.mismatches}`);
  }
  for (const w of m.entityTracking?.sweeps ?? []) {
    const st = w.store ?? {};
    if (w.store) {
      if (st.stopped) bad++;
      console.log(`  store on=${st.on} stopped=${st.stopped} slots=${st.slots} stockSlots=${st.stockSlots} binds=${num(st.binds)} barrierWrites=${num(st.barrierWrites)} noOpAddsByBit=${num(st.noOpAddsByBit ?? 0)} offThread=${st.offThreadWrites}`);
    }
    if (!w.pairs) continue;
    console.log(`  tracking ${w.sweep}: ${num(w.pairs)} pairs, ${((100 * w.skippedPairs) / w.pairs).toFixed(1)}% skipped, ${num(w.shadowCheckedPairs)} shadow-checked; ${w.pass2 ?? "pass 1"}`);
  }
}
process.exitCode = bad ? 1 : 0;
