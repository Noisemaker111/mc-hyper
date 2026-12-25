// Cuts stock's recorded sessions up by feature and replays one into MC Hyper with no client
// process, no sockets and no waiting for the clock.
//   bun replay.ts list                          the features that have been recorded
//   bun replay.ts query <packet|feature>        what stock sent, from the recording alone
//   bun replay.ts <feature> <mchyper-blood>     MC Hyper's answers to that feature, against stock's
// The recordings are the ones stock-client.ts makes the first time a round passes on stock: every
// packet the client sent and every command it gave, with the time, plus what stock answered. The
// index is rebuilt whenever a newer recording turns up. A replayed client cannot react, so a
// difference found here is real but a pass does not replace the live round before landing.
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join, resolve } from "node:path";

const cache = join(homedir(), ".cache/mchyper-stockclient");
const indexFile = join(cache, "replay-index.json");

type Feature = { suite: string; trace: string; folder: string; from: number; to: number; prelude: number };
type Index = { newest: number; features: Record<string, Feature> };

function traces(): { suite: string; trace: string; folder: string; at: number }[] {
  const found: { suite: string; trace: string; folder: string; at: number }[] = [];
  const dirs = (d: string) => (existsSync(d) ? readdirSync(d, { withFileTypes: true }).filter((e) => e.isDirectory()).map((e) => join(d, e.name)) : []);
  for (const client of dirs(cache)) {
    for (const recording of dirs(join(client, "stock"))) {
      for (const suite of dirs(recording)) {
        if (!existsSync(join(suite, "passed")) || !existsSync(join(suite, "folder"))) continue;
        for (const name of readdirSync(suite).filter((n) => n.endsWith(".trace"))) {
          const trace = join(suite, name);
          found.push({ suite: suite.slice(recording.length + 1), trace, folder: readFileSync(join(suite, "folder"), "utf8"), at: statSync(trace).mtimeMs });
        }
      }
    }
  }
  return found;
}

/** A feature is a `M <ms> <name>` section of a trace; what comes before the first one joins the
 * server and what comes before a later one in the same round sets its stage. */
function index(): Index {
  const all = traces();
  const newest = Math.max(0, ...all.map((t) => t.at));
  if (existsSync(indexFile)) {
    const kept: Index = JSON.parse(readFileSync(indexFile, "utf8"));
    if (kept.newest === newest) return kept;
  }
  const features: Record<string, Feature> = {};
  for (const t of all.sort((a, b) => a.at - b.at)) {
    const lines = readFileSync(t.trace, "utf8").split("\n");
    const marks = lines.flatMap((l, i) => (l.split(" ")[1] === "M" ? [{ i, name: l.split(" ")[2] }] : []));
    if (!marks.length) continue;
    const join = marks[0].i;
    // The round as a whole, then each section of it behind the round's own stage.
    features[marks[0].name] = { suite: t.suite, trace: t.trace, folder: t.folder, from: join, to: lines.length, prelude: join };
    for (let k = 1; k < marks.length; k++) {
      features[marks[k].name] = { suite: t.suite, trace: t.trace, folder: t.folder, from: marks[k].i, to: marks[k + 1]?.i ?? lines.length, prelude: marks[1].i };
    }
  }
  const built = { newest, features };
  mkdirSync(cache, { recursive: true });
  writeFileSync(indexFile, JSON.stringify(built));
  return built;
}

class Reader {
  at = 0;
  constructor(readonly data: Buffer) {}
  byte = () => this.data[this.at++];
  varint() {
    let value = 0;
    for (let shift = 0; shift < 35; shift += 7) {
      const b = this.byte();
      value |= (b & 127) << shift;
      if (!(b & 128)) break;
    }
    return value | 0;
  }
  float = () => this.data.readFloatBE((this.at += 4) - 4);
  int = () => this.data.readInt32BE((this.at += 4) - 4);
  long = () => this.data.readBigInt64BE((this.at += 8) - 8);
  double = () => this.data.readDoubleBE((this.at += 8) - 8);
  varlong() {
    let value = 0n;
    for (let shift = 0n; shift < 70n; shift += 7n) {
      const b = this.byte();
      value |= BigInt(b & 127) << shift;
      if (!(b & 128)) break;
    }
    return value;
  }
  position() {
    const v = this.long();
    return [Number(v >> 38n), Number(BigInt.asIntN(12, v)), Number(BigInt.asIntN(26, v >> 12n))];
  }
}

const PACKETS: Record<number, string> = {
  0x01: "add_entity", 0x09: "block_update", 0x0b: "change_difficulty", 0x13: "container_set_content", 0x15: "container_set_slot",
  0x1a: "damage_event", 0x28: "level_event", 0x33: "open_screen", 0x40: "player_position", 0x42: "remove_entities",
  0x43: "remove_mob_effect", 0x49: "section_blocks_update", 0x58: "set_entity_data", 0x5c: "set_experience", 0x5d: "set_health",
  0x6c: "system_chat", 0x76: "update_mob_effect",
};

/** What a session showed the player, one line per thing, with ids replaced by names so that two
 * servers' answers can be set side by side. A real world is full of things a feature has no part
 * in, so only the player, what the feature's commands summoned or threw, and blocks within 12 of
 * the player are told. `lines` are trace lines of one server. */
function observe(lines: string[], names: Map<string, string>, asked: Set<string>): { packet: string; text: string; at: number }[] {
  const out: { packet: string; text: string; at: number }[] = [];
  const entities = new Map<number, string>();
  const last = new Map<string, string>();
  let player = -1;
  let here = [0, 0, 0];
  const named = (kind: string, id: number) => names.get(`${kind} ${id}`) ?? `${kind}#${id}`;
  const who = (id: number) => (id === player ? "player" : (entities.get(id) ?? "entity"));
  const ours = (name: string) => name === "player" || asked.has(name);
  for (const line of lines) {
    const [time, kind, data] = line.split(" ", 3);
    if (kind === "P") player = Number(data);
    if (kind !== "S") continue;
    const r = new Reader(Buffer.from(data, "hex"));
    const id = r.byte();
    const say = (text: string) => out.push({ packet: PACKETS[id] ?? `0x${id.toString(16)}`, text, at: Number(time) });
    /** Says `text` only when what `key` last said was something else. */
    const change = (key: string, text: string, unsaid = "") => {
      if ((last.get(key) ?? unsaid) !== text) say(text);
      last.set(key, text);
    };
    const block = (x: number, y: number, z: number, state: number | bigint) => {
      if (Math.abs(x - here[0]) <= 12 && Math.abs(y - here[1]) <= 6 && Math.abs(z - here[2]) <= 12) {
        change(`block ${x} ${y} ${z}`, `block ${x} ${y} ${z} is state ${state}`);
      }
    };
    if (id === 0x01) {
      const eid = r.varint();
      r.at += 16;
      entities.set(eid, named("entity", r.varint()));
      if (ours(who(eid))) say(`spawned ${who(eid)}`);
    } else if (id === 0x40) {
      // The flags byte says which coordinates are relative.
      const at = [r.double(), r.double(), r.double()];
      r.at += 8;
      const flags = r.byte();
      here = at.map((v, i) => Math.floor(flags & (1 << i) ? here[i] + v : v));
    } else if (id === 0x5d) {
      change("health", `health ${r.float().toFixed(1)} food ${r.varint()}`);
    } else if (id === 0x1a) {
      const target = who(r.varint());
      const type = named("damage", r.varint());
      const cause = r.varint();
      if (ours(target)) say(`damage ${target} ${type}${cause ? ` by ${who(cause - 1)}` : ""}`);
    } else if (id === 0x58) {
      const eid = r.varint();
      const name = who(eid);
      if (name === "player" || !ours(name)) continue;
      while (r.at < r.data.length) {
        const slot = r.byte();
        if (slot === 0xff) break;
        const type = r.varint();
        if (type === 0) r.byte();
        else if (type === 1) r.varint();
        else if (type === 3) {
          const value = r.float();
          if (slot === 9) change(`health ${eid}`, `${name} has ${value.toFixed(1)} health`);
        } else if (type === 8) r.byte();
        else if (type === 18) {
          const count = r.varint();
          if (slot === 10) change(`swirls ${eid}`, `${name} shows ${count} effect swirls`, `${name} shows 0 effect swirls`);
          for (let i = 0; i < count; i++) if (r.varint() === 20) r.int();
        } else break; // a type this does not read: the rest of the packet is skipped
      }
    } else if (id === 0x15) {
      r.byte();
      r.varint();
      const slot = r.data.readInt16BE(r.at);
      r.at += 2;
      const count = r.varint();
      change(`slot ${slot}`, `slot ${slot} ${count ? `${named("item", r.varint())} x${count}` : "empty"}`, `slot ${slot} empty`);
    } else if (id === 0x09) {
      const [x, y, z] = r.position();
      block(x, y, z, r.varint());
    } else if (id === 0x49) {
      const section = r.long();
      const [sx, sz, sy] = [BigInt.asIntN(22, section >> 42n), BigInt.asIntN(22, section >> 20n), BigInt.asIntN(20, section)].map((v) => Number(v) * 16);
      const count = r.varint();
      for (let i = 0; i < count; i++) {
        const v = r.varlong();
        const local = Number(v & 4095n);
        block(sx + (local >> 8), sy + (local & 15), sz + ((local >> 4) & 15), v >> 12n);
      }
    } else if (id === 0x28) {
      const event = r.int();
      const [x, , z] = r.position();
      if (Math.abs(x - here[0]) <= 12 && Math.abs(z - here[2]) <= 12) say(`level event ${event}`);
    } else if (id === 0x76) {
      const target = who(r.varint());
      const effect = named("effect", r.varint());
      if (ours(target)) say(`effect on ${target}: ${effect} ${r.varint()}`);
    } else if (id === 0x43) {
      const target = who(r.varint());
      if (ours(target)) say(`effect off ${target}: ${named("effect", r.varint())}`);
    } else if (id === 0x42) {
      const count = r.varint();
      for (let i = 0; i < count; i++) {
        const name = who(r.varint());
        if (ours(name)) say(`gone ${name}`);
      }
    }
  }
  return out;
}

/** What a trace's commands summon, and what a player throws or shoots. */
const askedFor = (lines: string[]) => new Set(["potion", "arrow", ...lines.flatMap((l) => {
  const m = l.match(/^\d+ R summon (?:minecraft:)?(\w+)/);
  return m ? [m[1]] : [];
})]);

const namesOf = (lines: string[]) => new Map(lines.flatMap((l) => {
  const w = l.split(" ");
  return w[1] === "N" ? [[`${w[2]} ${w[3]}`, w[4]] as [string, string]] : [];
}));

function query(word: string) {
  const started = performance.now();
  const { features } = index();
  const one = features[word];
  const counts = new Map<string, number>();
  for (const [name, f] of one ? [[word, one] as const] : Object.entries(features)) {
    // A whole round holds its sections; a packet is counted once, under the narrowest.
    if (!one && Object.values(features).some((g) => g !== f && g.trace === f.trace && g.from > f.from && g.to <= f.to)) continue;
    const lines = readFileSync(f.trace, "utf8").split("\n");
    const seen = observe(lines.slice(0, f.to), namesOf(lines), askedFor(lines)).filter((o) => o.at >= Number(lines[f.from].split(" ")[0]));
    if (one) for (const o of seen) console.log(`${(o.at / 1000).toFixed(2)}s ${o.packet}: ${o.text}`);
    else for (const o of seen) if (o.packet === word) counts.set(`${name}: ${o.text}`, (counts.get(`${name}: ${o.text}`) ?? 0) + 1);
  }
  for (const [text, n] of counts) console.log(n > 1 ? `${text}  (x${n})` : text);
  if (!one && !counts.size) console.log(`nothing recorded for ${word}; packets: ${Object.values(PACKETS).join(" ")}; features: ${Object.keys(features).join(" ")}`);
  console.log(`${(performance.now() - started).toFixed(0)} ms`);
}

/** MC Hyper's server folder for a replay: the recorded folder's world and jars by link, and the
 * settings stock-client.ts gives every copy. */
function stage(folder: string, work: string): string {
  const dir = join(work, "server");
  mkdirSync(dir);
  for (const name of ["world", "libraries", "versions"]) symlinkSync(join(folder, name), join(dir, name));
  const set: Record<string, string> = {
    "view-distance": "3", "simulation-distance": "3", difficulty: "peaceful", gamemode: "survival",
    "spawn-protection": "0", "online-mode": "false", "enforce-secure-profile": "false",
  };
  const lines = readFileSync(join(folder, "server.properties"), "utf8").split("\n")
    .filter((l) => !(l.split("=")[0] in set) && !/^(server-port|rcon\.port)=/.test(l));
  writeFileSync(join(dir, "eula.txt"), "eula=true\n");
  writeFileSync(join(dir, "server.properties"), [...lines, ...Object.entries(set).map(([k, v]) => `${k}=${v}`), ""].join("\n"));
  return dir;
}

function replay(name: string, binary: string) {
  const started = performance.now();
  const f = index().features[name];
  if (!f) throw new Error(`no recorded feature ${name}; recorded: ${Object.keys(index().features).join(" ")}`);
  const lines = readFileSync(f.trace, "utf8").split("\n").filter(Boolean);
  const stamp = (l: string) => Number(l.slice(0, l.indexOf(" ")));
  // The stage, then the section straight after it: the time between them is dropped.
  const head = lines.slice(0, f.prelude);
  const body = lines.slice(f.from, f.to);
  const shift = f.from === f.prelude ? 0 : stamp(body[0]) - stamp(head[head.length - 1]) - 50;
  const moved = body.map((l) => `${stamp(l) - shift}${l.slice(l.indexOf(" "))}`);
  const work = mkdtempSync(join(tmpdir(), "replay-"));
  try {
    const slice = join(work, "slice.trace");
    const answers = join(work, "ours.trace");
    writeFileSync(slice, [...head, ...moved, ""].join("\n"));
    const dir = stage(f.folder, work);
    const run = Bun.spawnSync([resolve(binary), "--pack", dir, "--host", "127.0.0.1", "--port", "0", "--replay", slice, "--replay-out", answers], { cwd: dir, timeout: 60_000 });
    const said = run.stderr.toString();
    if (run.exitCode !== 0 || !existsSync(answers)) throw new Error(`the replay failed (${run.exitCode}):\n${said.slice(-2000)}`);
    const names = namesOf(lines);
    const from = stamp(moved[0]);
    const player = lines.find((l) => l.split(" ")[1] === "P");
    const ours = readFileSync(answers, "utf8").split("\n").filter(Boolean)
      // Ours are stamped in ticks, and our player is entity 1.
      .map((l) => l.split(" ")).map(([kind, tick, ...rest]) => `${Number(tick) * 50} ${kind} ${rest.join(" ")}`);
    const asked = askedFor(lines.slice(0, f.to));
    const theirs = observe(lines.slice(0, f.to), names, asked).filter((o) => o.at >= stamp(body[0]));
    const mine = observe([`0 P 1`, ...ours], names, asked).filter((o) => o.at >= from);
    if (!player) console.log("note: the recording does not say which entity is the player");
    const tally = (list: { text: string }[]) => {
      const m = new Map<string, number>();
      for (const o of list) m.set(o.text, (m.get(o.text) ?? 0) + 1);
      return m;
    };
    const a = tally(theirs), b = tally(mine);
    const missing = [...a.keys()].filter((k) => !b.has(k));
    const extra = [...b.keys()].filter((k) => !a.has(k));
    for (const k of missing) console.log(`only stock: ${k}${a.get(k)! > 1 ? ` (x${a.get(k)})` : ""}`);
    for (const k of extra) console.log(`only MC Hyper: ${k}${b.get(k)! > 1 ? ` (x${b.get(k)})` : ""}`);
    console.log(`${name}: ${a.size - missing.length} of ${a.size} things stock showed also seen from MC Hyper, ${extra.length} only from MC Hyper`);
    console.log(said.split("\n").find((l) => l.includes("replayed"))?.replace("mchyper-blood: ", "") ?? "");
    console.log(`${(performance.now() - started).toFixed(0)} ms in all`);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

const [first, second] = process.argv.slice(2);
if (first === "list") {
  for (const [name, f] of Object.entries(index().features)) console.log(`${name}  (round ${f.suite}, ${f.to - f.from} lines)`);
} else if (first === "query" && second) query(second);
else if (first && second) replay(first, second);
else throw new Error("usage: bun replay.ts list | query <packet|feature> | <feature> <mchyper-blood>");
