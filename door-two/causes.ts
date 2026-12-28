// Why each thing the locked scorer holds against a pack is there, from what the server sent in a door-two run:
//   gh run download <run> -n sent-mods -D <folder>    then give <folder>/neoforge
//   bun door-two/causes.ts neoforge <folder> [step]       with a step: what was done and answered in it
// It reads the scorer's own comparison and changes nothing. Three causes lie in the replay driver:
//   deaf    our server waits for an answer to a teleport that the recording does not hold (what it refused first is named)
//   window  a window was opened on one side only before this, and later closes name the wrong one
//   refused stock did not hear this click: its player had been sent back and had not answered yet
// What is left, `ours`, is the server's or the mods' own.
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { score, Timeline } from "../truth-pack/server/compare.ts";
import { frames, lines, load, type WideRecorded } from "../truth-pack/server/pack.ts";
import { observeAny } from "../truth-pack/server/seen.ts";
import { WIDE } from "../truth-pack/server/wide.ts";
import { version } from "../truth-pack/server/wire.ts";

const [round, folder, only] = process.argv.slice(2);
const TELEPORT = 0x40, CONFIRM = 0x00, USE_ON = 0x38, OPENS = 0x33, CLOSES = 0x12, POS = 0x1a, POS_ROT = 0x1b;
const text = (b: Buffer) => [0, 8, 16].map((i) => b.readDoubleBE(i).toFixed(2)).join(" ");
const block = (b: Buffer) => { const v = b.readBigUInt64BE(2), n = (x: bigint, w: number) => BigInt.asIntN(w, x); return `${n(v >> 38n, 26)} ${n(v & 0xfffn, 12)} ${n((v >> 12n) & 0x3ffffffn, 26)}`; };

const pack = load<WideRecorded>(`wide-${round}`), v = version(WIDE[round].client), total = new Map<string, Set<string>>();
for (const [s, session] of pack.sessions.entries()) {
  if (!existsSync(join(folder, `${s}.answers`))) { console.log(`session ${s}: the run did not keep what the server sent`); continue; }
  // The replay writes `S <ms> <hex>`, a trace `<ms> S <hex>`.
  const answers = lines(readFileSync(join(folder, `${s}.answers`), "utf8").replace(/^([A-Z]) (\d+)/gm, "$2 $1"));
  const ours = answers.filter((l) => l.kind === "S").map((l) => ({ at: l.at, b: Buffer.from(l.rest, "hex") }));
  const sent = lines(session.input).filter((l) => l.kind === "C"), did = session.input.split("\n").flatMap((l) => { const [at, kind, hex] = l.split(" "); return kind === "C" && hex ? [{ at: +at, b: Buffer.from(hex, "hex") }] : []; });
  // Our teleports, and until when each was unanswered.
  const deaf: { from: number; to: number; to_: string; after: string }[] = [];
  for (const o of ours) if (o.b[0] === TELEPORT) {
    const at = o.b.subarray(1), there = text(at), next = did.find((d) => d.at >= o.at && (d.b[0] === CONFIRM && d.b.length > 1 || (d.b[0] === POS || d.b[0] === POS_ROT) && text(d.b.subarray(1)) === there));
    const move = did.findLast((d) => d.at <= o.at && (d.b[0] === POS || d.b[0] === POS_ROT));
    deaf.push({ from: o.at, to: next?.at ?? Infinity, to_: there, after: move ? `${move.at} ${text(move.b.subarray(1))}` : "" });
  }
  // A click stock's player made and only then answered a teleport.
  const refused = did.filter((d, i) => d.b[0] === USE_ON && did.slice(i + 1, i + 6).some((n) => n.b[0] === CONFIRM && n.b.length > 1 && n.at - d.at <= 5));
  const all = [...sent, ...answers].sort((a, b) => a.at - b.at);
  const line = new Timeline(observeAny(frames(all, 0), v, { plain: false, learned: pack.learned } as never));
  const name = (i: number) => `${s ? `${round}-reopened` : round}/${session.steps[i]?.name}`;
  const misses: { step: number; at: number; key: string; lacks: boolean }[] = [];
  score(round, session.steps, line, 6, (step, key, demand) => {
    const mark = session.steps[step];
    if (!mark) return;
    if (demand) misses.push({ step, at: mark.from + (demand[3] as number), key: `${key}${demand[2] === null ? "" : ` = ${String(demand[2]).slice(0, 60)}`}`, lacks: true });
    else for (const h of (line.happened.get(key) ?? []).filter((h) => h.at > mark.from && h.at <= mark.to)) misses.push({ step, at: h.at, key: `${key}${h.value === null ? "" : ` = ${String(h.value).slice(0, 60)}`}`, lacks: false });
  });
  // The first window one side alone opened.
  const drift = Math.min(...misses.filter((m) => m.key.startsWith("window opens")).map((m) => m.at), Infinity);
  for (const m of misses) {
    const waits = deaf.find((d) => m.at >= d.from - 60 && m.at <= d.to + 60 && d.to - d.from > 60), near = refused.findLast((d) => m.at >= d.at - 2 && m.at - d.at < 400);
    const window = m.at > drift && /window|chest|barrel|slot|block event/.test(m.key);
    const cause = m.lacks && waits ? "deaf" : window ? "window" : !m.lacks && near ? "refused" : waits ? "deaf" : "ours";
    const of = name(m.step);
    if (only ? of.endsWith(only) : true) console.log(`${cause.padEnd(8)}${of} +${Math.round(m.at - session.steps[m.step].from)} ${m.lacks ? "missing" : "extra"} ${m.key}${cause === "refused" ? ` [click ${block(near!.b)}]` : ""}`);
    (total.get(cause) ?? total.set(cause, new Set()).get(cause)!).add(of);
  }
  console.log(`\nsession ${s}: teleports of ours that went unanswered for over 60 ms`);
  for (const d of deaf) if (d.to - d.from > 60) console.log(`  ${d.from} to ${d.to}, back to ${d.to_}; last move ${d.after}; in ${session.steps.find((e) => d.from > e.from && d.from <= e.to)?.name}`);
  if (only) for (const step of session.steps.filter((e) => e.name === only)) for (const e of [...did.map((d) => ({ ...d, who: "player" })), ...ours.map((d) => ({ ...d, who: "ours" }))].filter((e) => e.at > step.from && e.at <= step.to).sort((a, b) => a.at - b.at)) {
    const id = e.b[0], what = e.who === "player" ? (id === USE_ON ? `clicks ${block(e.b)}` : id === POS || id === POS_ROT ? `at ${text(e.b.subarray(1))}` : id === CONFIRM && e.b.length > 1 ? "answers a teleport" : id === 0x0f ? "closes" : "") : id === TELEPORT ? `teleport ${text(e.b.subarray(1))}` : id === OPENS ? "window opens" : id === CLOSES ? "window closed" : "";
    if (what) console.log(`  ${e.at - step.from} ${e.who.padEnd(6)} ${what}`);
  }
}
console.log(`\nsteps by cause: ${[...total].map(([c, of]) => `${c} ${of.size}`).join(", ")}`);
