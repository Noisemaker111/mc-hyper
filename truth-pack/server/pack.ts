// The pack on disk and the traces in it. Trace lines are `<ms> <kind> <rest>`: C a packet the first
// client sent, D one the second did, S and Z what their server sent them, R a command, A its reply,
// K the end of a step, M where joining ended, W where the client began to wait for a mob's blow
// B where it saw its potion had burst, Q where a client left (X the second one), and F from when a blow counted, G the food bar it saw fall and acted on.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { cpSync, existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { deflateSync, gunzipSync, gzipSync, inflateSync } from "node:zlib";
import type { Expected, Light, Mark } from "./compare.ts";
import type { Frame } from "./facts.ts";
import type { Round } from "./rounds.ts";
import type { Learned } from "./seen.ts";

export const HERE = import.meta.dir;
export const PACK = join(HERE, "pack");
/** What the real game was seen to do, whole: every packet of every take. Not a cache, for nothing can make it again. */
export const RAW = process.env.TRUTH_RAW ?? join(homedir(), "truth-recordings/hyper-server");
export const CACHE = process.env.TRUTH_CACHE ?? join(homedir(), ".cache/mc-hyper/truth");

export type Session = { input: string; asked: string[]; steps: Expected[][]; roaming: [string, number, number][][]; light: Light[]; join: [string, string][]; chunks: [string, string][] };
/** `raw` is the hash of each kept trace the round was read from. */
export type Recorded = { takes: number; raw: [string, string][]; sessions: Session[]; saved: [string, string][] };

/** A round of wide.ts: only what the player was shown, no registries or saved files. */
export type WideRecorded = { takes: number; raw: [string, string][]; sessions: { input: string; steps: Expected[] }[]; learned?: Learned };

export const save = (name: string, value: unknown) => writeFileSync(join(PACK, `${name}.json.gz`), gzipSync(JSON.stringify(value), { level: 9 }));
export const load = <T>(name: string): T => JSON.parse(gunzipSync(readFileSync(join(PACK, `${name}.json.gz`))).toString());
export const recordedWide = () => readdirSync(PACK).filter((n) => n.startsWith("wide-")).map((n) => n.slice(5, -8)).sort();
export const recorded = () => readdirSync(PACK).filter((n) => n.startsWith("round-")).map((n) => n.slice(6, -8)).sort();

export type Line = { at: number; kind: string; rest: string };
export function lines(text: string): Line[] {
  return text.split("\n").filter(Boolean).map((l) => {
    const a = l.indexOf(" "), b = l.indexOf(" ", a + 1);
    return { at: Number(l.slice(0, a)), kind: b < 0 ? l.slice(a + 1) : l.slice(a + 1, b), rest: b < 0 ? "" : l.slice(b + 1) };
  });
}

/** One client's packets, both ways. */
export function frames(all: Line[], lane: number): Frame[] {
  const [sent, got] = lane ? ["D", "Z"] : ["C", "S"];
  return all.filter((l) => l.kind === sent || l.kind === got).map((l) => ({ at: l.at, from: l.kind === sent ? "client" : "server", data: Buffer.from(l.rest, "hex") }));
}

/** Puts moments of one take on the clock of another: the client never presses a key at quite the same moment, so time is
 * counted from the last thing it did, or, where it did not do as many things in a step, from the last command or the step's start. */
export function onClockOf(take: { all: Line[]; marks: Mark[] }, other: { all: Line[]; marks: Mark[] }, lane: number, alive = "18"): (at: number) => number {
  const acts = (t: typeof take, i: number, kinds: string) => t.all.filter((l) => kinds.includes(l.kind) && l.at > t.marks[i].from && l.at <= t.marks[i].to
    // A keep-alive answers the server's own clock.
    && !(l.kind !== "R" && l.rest.startsWith(alive))).map((l) => l.at);
  const from: [number, number][] = [];
  take.marks.forEach((m, i) => {
    from.push([m.from, other.marks[i].from]);
    for (const kinds of [lane ? "DR" : "CR", "R"]) {
      const a = acts(take, i, kinds), b = acts(other, i, kinds);
      if (a.length !== b.length) continue;
      a.forEach((at, k) => from.push([at, b[k]]));
      break;
    }
  });
  return (at) => { const a = from.findLast(([mine]) => mine <= at) ?? from[0]; return at - a[0] + a[1]; };
}

/** The steps of one client's trace in every take: each ends at its check, the last with the session.
 * Checks made at one moment are one step, and all takes are cut at the same checks. */
export function marks(takes: Line[][], lane: number): Mark[][] {
  const cuts = takes.map((all) => {
    const from = all.find((l) => l.kind === (lane ? "O" : "M"))?.at ?? 0;
    return { from, ends: [...all.filter((l) => l.kind === (lane ? "L" : "K") && l.at >= from), { at: all.at(-1)!.at, kind: "K", rest: "to-the-end" }] };
  });
  const out: Mark[][] = takes.map(() => []);
  const from = cuts.map((c) => c.from);
  if (cuts.some((c) => c.ends.length !== cuts[0].ends.length)) throw new Error("the takes made different checks");
  cuts[0].ends.forEach((_, i) => {
    if (cuts.some((c, t) => c.ends[i].at - from[t] < 60)) return;
    // A name can carry what chance dealt (which goods a villager sells): the words all takes share name the step.
    const said = cuts.map((c) => c.ends[i].rest.split("-"));
    const name = said[0].slice(0, said[0].findIndex((w, k) => said.some((o) => o[k] !== w)) >>> 0).join("-") || `step-${i + 1}`;
    cuts.forEach((c, t) => {
      const waits = takes[t].some((l) => l.kind === "W" && l.at >= from[t] && l.at < c.ends[i].at);
      out[t].push({ name, from: from[t], to: c.ends[i].at, ...(waits && { waits }) });
      from[t] = c.ends[i].at;
    });
  });
  return out;
}

/** Stock 1.21.1 as its own launcher unpacks it; Mojang's jar is fetched once and checked, never kept in Git. */
export async function stockFolder(): Promise<string> {
  const dir = join(CACHE, "stock-1.21.1"), jar = join(dir, "server.jar"), inner = join(dir, "versions/1.21.1/server-1.21.1.jar");
  const whole = () => existsSync(inner) && createHash("sha256").update(readFileSync(inner)).digest("hex") === "c301de10f575027d13eac18c7f34409d60648cf56a35d566aa1f530ff617840a";
  if (whole()) return dir;
  spawnSync("mkdir", ["-p", dir]);
  const sha = "59353fb40c36d304f2035d51e7d6e6baa98dc05c";
  const bytes = Buffer.from(await (await fetch(`https://piston-data.mojang.com/v1/objects/${sha}/server.jar`)).arrayBuffer());
  if (createHash("sha1").update(bytes).digest("hex") !== sha) throw new Error("Mojang's server jar did not arrive whole");
  writeFileSync(jar, bytes);
  // The launcher jar carries the server and its libraries under META-INF.
  const un = spawnSync("sh", ["-c", `cd "$0" && unzip -qo server.jar 'META-INF/versions/*' 'META-INF/libraries/*' && rm -rf versions libraries && mv META-INF/versions META-INF/libraries . && rm -r META-INF`, dir]);
  if (un.status !== 0 || !whole()) throw new Error(`unpacking the server jar: ${un.stderr}`);
  return dir;
}

/** Clears `isLightOn` in every stored chunk, so whoever loads it has to light it. */
function unlight(regions: string) {
  if (!existsSync(regions)) return;
  const tag = Buffer.from("\x01\x00\x09isLightOn", "latin1");
  for (const name of readdirSync(regions).filter((n) => n.endsWith(".mca"))) {
    const file = readFileSync(join(regions, name));
    if (file.length < 8192) continue;
    const header = Buffer.from(file.subarray(0, 8192));
    const chunks: Buffer[] = [];
    let sector = 2;
    for (let i = 0; i < 1024; i++) {
      const at = header.readUIntBE(i * 4, 3) * 4096;
      header.writeUInt32BE(0, i * 4);
      if (!at) continue;
      const body = file.subarray(at + 5, at + 4 + file.readUInt32BE(at));
      if (file[at + 4] !== 2) throw new Error(`${name}: chunk ${i} is not zlib`);
      const nbt = inflateSync(body);
      const lit = nbt.indexOf(tag);
      if (lit >= 0) nbt[lit + tag.length] = 0;
      const packed = deflateSync(nbt);
      const out = Buffer.alloc(Math.ceil((packed.length + 5) / 4096) * 4096);
      out.writeUInt32BE(packed.length + 1, 0);
      out[4] = 2;
      packed.copy(out, 5);
      header.writeUInt32BE(((sector << 8) | (out.length / 4096)) >>> 0, i * 4);
      sector += out.length / 4096;
      chunks.push(out);
    }
    writeFileSync(join(regions, name), Buffer.concat([header, ...chunks]));
  }
}

/** A round's own copy of the world it starts from. */
export function placeWorld(worlds: string, kind: Round["world"], to: string) {
  cpSync(join(worlds, kind === "unlit" ? "base" : kind), to, { recursive: true });
  if (kind === "unlit") unlight(join(to, "region"));
}
