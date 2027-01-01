#!/usr/bin/env bun
/**
 * Plays one step of the survival evening with vanilla 1.21.1's own client and with ours, each against a fresh server,
 * the same inputs tick by tick, and lists what differs in what they send and what they then hold. Exits 0 only when
 * nothing does.
 *
 *   bun tools/playable/step.ts <ours|stock> <step>
 */
import { writeFileSync } from "node:fs";
import { build, names, play, record, recorded, type Run } from "./play";
import { STEPS, type Step } from "./steps";
import { varint } from "./wire";

/** Sent on a clock of its own or answering one, so never the same twice. */
const CLOCKED = new Set(["keep_alive", "pong", "ping_request"]);
/** Sent for each batch of chunks, and how many the server makes of them is its timing: held to being sent at all. */
const BATCHED = "chunk_batch_received";

/** Said again every tick by who sits on something, whatever they do: how many there are before the seat reaches the
 *  client is the server's timing, so one that only repeats the last of its kind is not counted again. */
const SEATED = new Set(["player_input", "move_player_rot", "paddle_boat"]);

export function sent(run: Run, table: Record<string, string>, name: string): string[] {
  const step = STEPS[name]!, out = said(run, table, step, step.from === "join");
  return run.then ? [...out, ...said(run.then, table, step, true).map((l) => `then ${l}`)] : out;
}

/** What a stack says of itself beyond its item, a number each but for its name. */
const NUMBERED = new Set([1, 2, 3, 16, 26]), NAMED = 5;

/** A click with what each stack says of itself in the order of its numbers: vanilla's own order is that of a hash table,
 *  another each time it starts. One that says more than is read here stays as it was sent. */
function clicked(b: Buffer): string {
  let at = 1;
  const number = () => { const [v, next] = varint(b, at)!; at = next; return v; };
  const part = (from: number) => b.subarray(from, at).toString("hex");
  const stack = (): string | null => {
    const from = at;
    if (number() === 0) return part(from);
    number();
    const item = part(from), own = number(), less = number(), said: [number, string][] = [];
    for (let i = 0; i < own; i++) {
      const start = at, which = number();
      if (NUMBERED.has(which)) number(); else if (which === NAMED && b[at] === 8) at += 3 + b.readUInt16BE(at + 1); else return null;
      said.push([which, part(start)]);
    }
    const gone: number[] = [];
    for (let i = 0; i < less; i++) gone.push(number());
    return `${item}[${said.sort(([x], [y]) => x - y).map(([, s]) => s).join(" ")}${gone.length ? ` less ${gone.sort((x, y) => x - y).join(" ")}` : ""}]`;
  };
  number();
  at += 3;
  number();
  const cells = number(), head = part(0), out: string[] = [];
  for (let i = 0; i <= cells; i++) {
    const from = at;
    if (i < cells) at += 2;
    const where = part(from), what = stack();
    if (what === null) return b.toString("hex");
    out.push(where + what);
  }
  return [head, ...out].join(" ");
}

function said(run: Run, table: Record<string, string>, step: Step, joining: boolean): string[] {
  const out: string[] = [], last: Record<string, string> = {};
  // Over the whole run: a batch may end on either side of where the step begins.
  const batched = run.packets.some((p) => p.to === "server" && table[`${p.state}:${p.id}`] === BATCHED);
  const within = (tick: number) => joining ? [] : (step.loose ?? []).map((w, i) => [w, i] as const).filter(([[a, b]]) => tick >= run.from + a && tick < run.from + b);
  const taken: number[] = [];
  let stood = "", spoke = run.from, silence = 0;
  const told: string[] = [];
  for (const p of run.packets) {
    if (p.to !== "server") { if (p.state === "play" && p.id === 0x40) told.push(p.body.subarray(33).toString("hex")); continue; }
    const answers = p.state === "play" && table[`play:${p.id}`] === "accept_teleportation" ? told.shift() : undefined;
    const early = !joining && p.tick < run.from;
    const called = table[`${p.state}:${p.id}`] ?? `0x${p.id.toString(16)}`;
    if (CLOCKED.has(called)) continue;
    let body = p.body.toString("hex");
    if (p.state === "handshake") { const [, a] = varint(p.body, 0)!, [n, b] = varint(p.body, a)!; body = `${p.body.subarray(0, a).toString("hex")} to ${p.body.subarray(b, b + n)} then ${p.body.subarray(b + n + 2).toString("hex")}`; }
    // Behind the words said stand the time and a number made up for it: held to being the time then, and a number at all.
    if (called === "chat" || called === "chat_command_signed") {
      const [n, a] = varint(p.body, 0)!, end = a + n, since = Number(p.body.readBigInt64BE(end)) - run.began;
      body = `${p.body.subarray(a, end)}, at ${since > -1000 && since < 600_000 ? "its time" : "no time of this run"}, ${p.body.readBigInt64BE(end + 8) === 0n ? "unsalted" : "salted"}, then ${p.body.subarray(end + 16).toString("hex")}`;
    }
    if (called === "container_click") body = clicked(p.body);
    if (called === BATCHED) continue;
    // Standing still, the place is said again every second, counted from whenever it was last said: held to never going longer than that without it.
    if (called.startsWith("move_player_pos")) {
      const place = p.body.subarray(0, 24).toString("hex");
      const again = called === "move_player_pos" && place === stood;
      stood = place;
      if (!early) { silence = Math.max(silence, p.tick - spoke); spoke = p.tick; }
      if (again) continue;
    }
    if (early) continue;
    if (/^move_(player|vehicle)/.test(called)) {
      const [w, i] = within(p.tick).sort(([x], [y]) => Number(typeof x[2] === "string") - Number(typeof y[2] === "string")).at(-1) ?? [];
      if (w && !(called === "move_vehicle" && typeof w[2] === "number" && (taken[i!] = (taken[i!] ?? 0) + 1) <= w[2])) continue;
    }
    // Which number a teleport has depends on how often the server put them back before, so it is held to being the one told.
    if (called === "accept_teleportation") body = p.body.toString("hex") === answers ? "as told" : `${p.body.toString("hex")}, not ${answers}`;
    if (SEATED.has(called)) { if (last[called] === body) continue; last[called] = body; }
    out.push(`sent ${p.state} ${called} ${body}`);
    // Put back to the same place again: as often as the server likes.
    if (/^(move_player_pos_rot|accept_teleportation)$/.test(called) && out.at(-1) === out.at(-2)) out.pop();
    if (out.length > 3 && called.startsWith("move_player_pos_rot") && out.at(-1) === out.at(-3) && out.at(-2) === out.at(-4) && out.at(-2)!.includes("accept_teleportation")) out.length -= 2;
    if (joining && called.startsWith("move_player")) break;
  }
  if (batched) out.push(`sent play ${BATCHED}`);
  if (!joining) out.push(`sent play move_player_pos at least every second: ${Math.max(silence, run.from + run.held.length - spoke) < 24}`);
  return out;
}

const rounded = (value: unknown) => JSON.stringify(value, (_, v) => (typeof v === "number" ? Math.round(v * 1e4) / 1e4 : v));

/** What the client holds, each time it changes. */
export function held(run: Run, name: string): string[] {
  const step = STEPS[name]!, out: string[] = [];
  const at = run.held.map((line) => JSON.parse(line));
  const taken: number[] = [], loose = step.loose ?? [];
  at.forEach((now, tick) => {
    for (const [key, value] of Object.entries(now)) {
      if (step.settles?.includes(key) && tick < at.length - 1) continue;
      if (step.fleeting?.includes(key) && at.slice(Math.max(0, tick - 2), tick + 3).filter((t) => rounded(t[key]) === rounded(value)).length < 3) continue;
      // Up until the ground is there, which may be before anybody looks.
      if (key === "screen" && value === "ReceivingLevelScreen") continue;
      const line = `holds ${key} ${rounded(value)}`;
      if (out.findLast((l) => l.startsWith(`holds ${key} `)) === line) continue;
      if (key === "pos") {
        const i = loose.findLastIndex(([a, b]) => tick >= a && tick < b);
        if (i >= 0 && !(now.ride && typeof loose[i]![2] === "number" && (taken[i] = (taken[i] ?? 0) + 1) <= (loose[i]![2] as number))) continue;
      }
      out.push(line);
    }
  });
  // Each thing's own changes in order: which of two things a tick shows first is the server's timing.
  out.sort((a, b) => a.split(" ")[1]!.localeCompare(b.split(" ")[1]!));
  for (const [from, to, what] of loose) {
    if (typeof what === "number") continue;
    const fastest = (a: number, b: number) => Math.max(...at.slice(a, b).map((now, i) => Math.hypot(...[0, 1, 2].map((n) => now.pos[n] - at[a + i - 1].pos[n]))));
    out.push(what === "top speed" ? `top speed ${fastest(from, to).toFixed(2)}` : `sped up ${fastest(from, to - 2) > fastest(from - 6, from) * 1.02}`);
  }
  if (run.kept) out.push(...run.kept);
  return run.then ? [...out, ...[...new Set(run.then.held.slice(-1).flatMap((line) => Object.entries(JSON.parse(line)).map(([key, value]) => `then holds ${key} ${rounded(value)}`)))]] : out;
}

/** The lines only one side has, in order. */
export function differ(a: string[], b: string[]) {
  const n = a.length, m = b.length, keep = Array.from({ length: n + 1 }, () => new Int32Array(m + 1));
  for (let i = n - 1; i >= 0; i--) for (let j = m - 1; j >= 0; j--) keep[i]![j] = a[i] === b[j] ? keep[i + 1]![j + 1]! + 1 : Math.max(keep[i + 1]![j]!, keep[i]![j + 1]!);
  const out: string[] = [];
  for (let i = 0, j = 0; i < n || j < m; ) {
    if (i < n && j < m && a[i] === b[j]) { i++; j++; }
    else if (j >= m || (i < n && keep[i + 1]![j]! >= keep[i]![j + 1]!)) out.push(`vanilla only: ${a[i++]}`);
    else out.push(`ours only:    ${b[j++]}`);
  }
  return out;
}

if (import.meta.main) {
  const [server, name] = process.argv.slice(2);
  if (server === "build") { build(); process.exit(0); }
  if (!(server === "ours" || server === "stock") || !name || !STEPS[name]) { console.error("usage: step.ts <ours|stock> <step>"); process.exit(2); }
  const table = names();
  const ours = await play("ours", server, name);
  const joining = STEPS[name].from === "join", lines = (run: Run) => [...sent(run, table, name), ...(joining ? [] : held(run, name))];
  const wired = (who: string, run: Run) => process.env.STEP_WIRE && writeFileSync(`${process.env.STEP_WIRE}.${who}`, run.packets.map((p) => `${p.tick} ${p.to} ${p.state} ${p.id.toString(16)} ${p.body.length} ${p.body.subarray(0, 40).toString("hex")}`).join("\n"));
  wired("ours", ours);
  // The server counts its ticks beside the client's, so a value it holds for one tick is seen in one run and not in the
  // next: vanilla's client differs from itself by that much. Every line is held to one whole run of vanilla's.
  const before = recorded(server, name);
  let least: string[] | undefined;
  for (let again = 0; again < (ours.stopped ? 1 : 3); again++) {
    const theirs = before[again] ?? await play("vanilla", server, name);
    wired("vanilla", theirs);
    // What vanilla's own client could not do on this server says nothing about ours.
    if (theirs.stopped) { console.error(`vanilla's client ${theirs.stopped.slice(0, 600)}`); process.exit(3); }
    const theirsSaid = lines(theirs), missed = (STEPS[name].reach ?? []).filter((part) => !theirsSaid.some((l) => new RegExp(part).test(l)));
    // A step in which the thing it is about never happened compares nothing.
    if (missed.length && process.env.STEP_SHOW) writeFileSync(process.env.STEP_SHOW, ["vanilla", ...theirsSaid, "ours", ...lines(ours), "differs"].join("\n") + "\n");
    if (missed.length) { console.error(`the step did not happen: vanilla's own run never shows ${missed.join(" nor ")}`); process.exit(4); }
    if (!before[again]) record(server, name, theirs);
    const all = [...(ours.stopped ? [`our client ${ours.stopped}`] : []), ...differ(sent(theirs, table, name), sent(ours, table, name)), ...(joining ? [] : differ(held(theirs, name), held(ours, name)))];
    if (process.env.STEP_SHOW) writeFileSync(process.env.STEP_SHOW, ["vanilla", ...theirsSaid, "ours", ...lines(ours), "differs", ...all].join("\n") + "\n");
    if (all.length === 0) { console.log(`${name} on ${server}: ${sent(theirs, table, name).length} packets and ${held(theirs, name).length} changes, all as vanilla's`); process.exit(0); }
    if (!least || all.length < least.length) least = all;
  }
  console.log(least!.slice(0, 40).map((l) => l.slice(0, 160)).join("\n"));
  console.error(`${least!.length} lines differ, first: ${least![0]!.slice(0, 120)}`);
  process.exit(1);
}
