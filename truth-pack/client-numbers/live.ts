/**
 * Whether the client a player runs ever does what the scorer calls. An answer got from a function nothing in the game
 * calls, or a value that is kept and never looked at, is right about code no player meets: it proves nothing.
 * Read from the sources by name. A method called on a value is taken for every method of that name, so this says too
 * much is in use rather than too little.
 */
import fs from "node:fs";
import path from "node:path";

/** One top-level definition and what its text names: `f` a function or a type, `T.f` a method of `T`, `.f` one of any type. */
export interface Item { name: string; file: string; text: string; names: Set<string> }
const OPENS = /^(?:pub |priv |extern )*(?:fn|const|static|struct|enum|service|type|trait|impl)\s+([\w.]+)/;

function namesIn(body: string): Set<string> {
  return new Set([
    ...[...body.matchAll(/(?<![\w.])([A-Z]\w*)(?:\.([a-z_]\w*)(?=\s*[(<]))?/g)].flatMap(([, type, method]) => (method ? [type!, `${type}.${method}`] : [type!])),
    ...[...body.matchAll(/(?<=[\w)\]?}])\s*\.([a-z_]\w*)(?=\s*[(<])/g)].map(([, method]) => `.${method}`),
    ...[...body.matchAll(/(?<![\w.])([a-z_]\w*)(?=\s*[(<])/g)].map(([, f]) => f!),
    // A function handed over by its name: `par_map(rows, pack_row)`.
    ...[...body.matchAll(/[(,]\s*([a-z]\w*_\w+)\s*(?=[,)])/g)].map(([, f]) => f!),
  ]);
}

export function itemsOf(file: string, text: string): Item[] {
  // A shader is text in Blood and has functions of its own.
  let quoted = false;
  const lines = text.split("\n");
  const inText = lines.map((l) => { const was = quoted; if ((l.match(/"""/g)?.length ?? 0) % 2) quoted = !quoted; return was; });
  const at = lines.flatMap((l, i) => { const m = inText[i] ? null : OPENS.exec(l); return m ? [{ i, name: m[1]! }] : []; });
  return at.map(({ i, name }, k) => {
    const body = lines.slice(i, at[k + 1]?.i ?? lines.length).map((l) => l.replace(/\/\/.*$/, "")).join("\n");
    return { name, file, text: body, names: namesIn(body) };
  });
}

const bloodIn = (dir: string, but: RegExp) => fs.readdirSync(dir).filter((f) => /.\.blood$/.test(f) && !but.test(f)).sort().flatMap((f) => itemsOf(f, fs.readFileSync(path.join(dir, f), "utf8")));
export const clientItems = (client: string) => bloodIn(client, /_tests\.blood$|^(package|workspace)\.blood$/);

/** Everything the definitions called `roots` depend on. */
function reached(items: Item[], roots: string[]): Set<Item> {
  const named = Map.groupBy(items.flatMap((i) => (i.name.includes(".") ? [{ n: i.name, i }, { n: `.${i.name.split(".").at(-1)}`, i }] : [{ n: i.name, i }])), (x) => x.n);
  const of = (n: string) => (named.get(n) ?? []).map((x) => x.i);
  const seen = new Set<Item>();
  const todo = roots.flatMap(of);
  for (let item = todo.pop(); item; item = todo.pop()) {
    if (seen.has(item)) continue;
    seen.add(item);
    for (const n of item.names) for (const next of of(n)) if (!seen.has(next)) todo.push(next);
  }
  return seen;
}

/** The text of a block that opens at or after `from`. */
function block(text: string, from: number): string {
  let depth = 0;
  for (let i = text.indexOf("{", from), at = i; i < text.length; i++) {
    if (text[i] === "{") depth++;
    else if (text[i] === "}" && --depth === 0) return text.slice(at, i + 1);
  }
  return text.slice(from);
}

/**
 * Functions the answers call that the running client does not, allowed because what they do is hand live functions their
 * state: what answers behind them is what a player sees. Every other one makes its family prove nothing.
 */
export const BRIDGES: Record<string, string> = {
  block_step_cues: "asks step_sounds, which every step calls", block_fall_cues: "asks fall_sound, which every landing calls",
  blow_tilt: "asks blow_matrix, which every frame calls", view_widths: "runs ViewClock and ViewPace, which every frame does", seen_through: "asks eyes_of, which every frame does",
  ui_mesh: "builds the HUD and screens with the live builders", discard: "throws a mesh away",
  turn_by: "turns the head by what the mouse moved, as the camera does before the tick that is asked",
  pack_loads: "lists the jar stacked_packs makes, which the client opens everything from; `packKinds` tells the kinds nothing opens",
  registry_holds: "lists world.registries, which live code reads by kind; `registries` tells those nothing reads",
  // These answer one act or one word of a whole ride or walk. What only they do is in list/not-proven.tsv.
  knock: "a blow in the middle of a ride", bind_for: "the server's place for a mount in the middle of a ride", rowing: "one word of a boat's line", water_vision: "one word of a walk's line",
};

/** The function that opens files of a kind by the names other files give, so that no path of theirs is written down. */
const FOLLOWS: Record<string, string> = { "font/include": "gather" };

export interface Use { functions: Map<string, string[]>; packets: Map<string, string>; registries: (kind: string) => boolean; packKinds: (kind: string) => boolean }

/**
 * `functions`: each family's functions of the client that the running client never calls. `packets`: of `sends` and
 * `handles`, where each packet has a branch of its own, why it proves nothing: `sends play/pick_item` -> the reason.
 * `registries`: whether anything live looks a synced registry up by its name.
 * `packKinds`: whether anything live opens a file of this kind out of the jar with the picked packs over it.
 */
export function used(client: string, answers: string): Use {
  const items = clientItems(client), live = reached(items, ["main"]), ours = new Map(Map.groupBy(items, (i) => i.name));
  const methods = Map.groupBy(items.filter((i) => i.name.includes(".")), (i) => `.${i.name.split(".").at(-1)}`);
  const isFunction = (i: Item) => /^(?:pub |priv |extern )*fn /.test(i.text);
  /** Of what a text names, the client's functions nothing live calls. */
  const idle = (names: Iterable<string>) => [...names].flatMap((n) => {
    const all = (n.startsWith(".") ? methods.get(n) : ours.get(n)) ?? [];
    return all.length && all.every((i) => isFunction(i) && !live.has(i)) ? [n.replace(/^\./, "")] : [];
  });
  const asking = bloodIn(answers, /$^/), byName = new Map(asking.map((i) => [i.name, i]));
  const functions = new Map<string, string[]>();
  for (const route of asking.filter((i) => i.name.startsWith("route_"))) {
    const names = new Set<string>();
    for (const i of reached(asking, [route.name])) for (const n of i.names) if (!byName.has(n)) names.add(n);
    const found = [...new Set(idle(names))].sort();
    if (found.length) functions.set(route.name.slice(6).replaceAll("_", "-"), found);
  }

  const packets = new Map<string, string>();
  /** Each branch `name == "x" || name == "y" { ... }` of a function, with the names it is for. */
  const branches = (fn: string) => {
    const text = byName.get(fn)?.text ?? "", out: [string, string][] = [];
    for (const m of text.matchAll(/\bif\b([^{}]*?\bname == "[^{}]*)\{/g)) {
      const body = block(text, m.index + m[0].length - 1);
      for (const [, name] of m[1]!.matchAll(/\bname == "([^"]+)"/g)) out.push([name!, body]);
    }
    return out;
  };
  for (const [name, body] of branches("say_one")) {
    const unused = idle(namesIn(body));
    if (unused.length) packets.set(`sends ${name}`, `nothing in the client calls ${unused.join(", ")}`);
  }
  // A value read back from the connection or the world counts when something live reads it as well. What only writes it down does not.
  const source = [...live].map((i) => i.text).join("\n");
  const reads = new Map<string, boolean>();
  const read = (field: string) => {
    let is = reads.get(field);
    if (is === undefined) reads.set(field, (is = [...source.matchAll(new RegExp(`\\.${field}\\b(?!\\s*\\()([^\\n]{0,24})`, "g"))].some(([, rest]) => !/^(\[[^\]]*\])?\s*(=(?!=)|\+=|-=|\.(push|insert|clear|remove|extend|retain)\b)/.test(rest!))));
    return is;
  };
  for (const [name, body] of [...branches("answer_handles"), ...branches("held_after")]) {
    const text = body + [...namesIn(body)].filter((n) => n.startsWith("held_") && n !== "held_after").map((n) => byName.get(n)?.text ?? "").join("\n");
    const fields = [...new Set([...text.matchAll(/\b(?:conn|world|c|proto|combat)((?:\.[a-z_]\w*\b(?!\s*\())+)/g)].map(([, chain]) => chain!.split(".").filter((w) => w && !["combat", "proto", "len"].includes(w))[0]).filter((w): w is string => !!w))];
    if (fields.length && !fields.some(read)) packets.set(`handles ${name.includes("/") ? name : `play/${name}`}`, `kept as ${fields.join(", ")}, which nothing in the client reads`);
  }
  const named = new Map<string, boolean>(), registries = (kind: string) => { let is = named.get(kind); if (is === undefined) named.set(kind, (is = source.includes(`"minecraft:${kind}"`))); return is; };
  // Its path as live code writes it, whole or after the folder of a name space: `assets/minecraft/lang/en_us.json`,
  // `"textures/map"`. Or the folder above it with the rest put in, and the rest: `minecraft/shaders/${path}` and `"core/`.
  const stacks = [...live].some((i) => i.name === "stacked_packs");
  const packKinds = (kind: string) => {
    const says = (before: string, words: string, after: string) => new RegExp(before + words.replaceAll(".", "\\.") + after).test(source);
    const at = kind.lastIndexOf("/"), above = kind.slice(0, at), last = kind.slice(at + 1);
    return stacks && (says('(?:minecraft/|")', kind, '["/.]') || (at > 0 && says('(?:minecraft/|")', above, '(?:/\\$\\{|", \\w)') && says('["}]', last, "/")) || [...live].some((i) => i.name === FOLLOWS[kind]));
  };
  return { functions, packets, registries, packKinds };
}

if (import.meta.main) {
  const root = path.join(import.meta.dir, "../..");
  const { functions, packets } = used(path.join(root, "blood-client/client"), path.join(import.meta.dir, "answer"));
  for (const [family, names] of functions) console.log(`${family}: ${names.join(", ")}`);
  for (const [name, why] of packets) console.log(`${name}: ${why}`);
}
