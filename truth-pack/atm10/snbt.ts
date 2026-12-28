// The game's printed data (`{a: 1b, b: [..]}`) in one order, without what is chance or the clock's.

/** Names whose values no two runs share, or that only count time. */
const CHANCE = new Set(["UUID", "uuid", "Owner", "Pos", "Motion", "Rotation", "Age", "Air", "Fire", "TicksFrozen", "PortalCooldown", "InLove", "ForcedAge", "OnGround", "FallDistance", "HurtTime", "HurtByTimestamp", "DeathTime", "x", "y", "z", "last_update", "lastUpdate", "gameTime", "Brain"]);

type Node = string | Node[] | { [key: string]: Node };

/** The value at the start of `s`, and where it ends. */
function parse(s: string): [Node, number] {
  let at = 0;
  const space = () => { while (s[at] === " ") at++; };
  const quoted = () => {
    const q = s[at], from = at++;
    while (at < s.length && s[at] !== q) at += s[at] === "\\" ? 2 : 1;
    return s.slice(from, ++at);
  };
  const bare = () => { const from = at; while (at < s.length && !",:{}[]".includes(s[at]!)) at++; return s.slice(from, at).trim(); };
  const value = (): Node => {
    space();
    if (s[at] === "{") {
      at++;
      const out: { [key: string]: Node } = {};
      for (space(); s[at] !== "}"; space()) {
        const key = s[at] === '"' || s[at] === "'" ? quoted() : bare();
        space();
        if (s[at++] !== ":") throw new Error("not the game's data");
        out[key] = value();
        space();
        if (s[at] === ",") at++;
        else if (s[at] !== "}") throw new Error("not the game's data");
      }
      at++;
      return out;
    }
    if (s[at] === "[") {
      at++;
      const out: Node[] = [];
      if (/^[BIL];/.test(s.slice(at, at + 2))) (out.push(s.slice(at, at + 2)), (at += 2));
      for (space(); s[at] !== "]"; space()) {
        out.push(value());
        space();
        if (s[at] === ",") at++;
        else if (s[at] !== "]") throw new Error("not the game's data");
      }
      at++;
      return out;
    }
    if (s[at] === '"' || s[at] === "'") return quoted();
    const word = bare();
    if (!word) throw new Error("not the game's data");
    return word;
  };
  return [value(), at];
}

const print = (n: Node): string =>
  typeof n === "string" ? n
  : Array.isArray(n) ? `[${n.map(print).join(",")}]`
  : `{${Object.keys(n).filter((k) => !CHANCE.has(k.replace(/^"|"$/g, ""))).sort().map((k) => `${k}:${field(k, n[k]!)}`).join(",")}}`;

/** The game keeps a creature's attributes and their changes in no order, and prints them as they come. */
const UNORDERED = new Set(["attributes", "modifiers"]);
const field = (key: string, value: Node): string => (Array.isArray(value) && UNORDERED.has(key) ? `[${value.map(print).sort().join(",")}]` : print(value));

/**
 * An answer to `data get`, without where it was asked and in one order; any other answer unchanged. A command run by
 * several entities answers once for each, in one line: those are put in one order too.
 */
export function steady(answer: string): string {
  const parts = answer.split(/ has the following (?:block|entity) data: /);
  if (parts.length === 1) return answer;
  return parts.slice(1).map((p) => {
    try { return print(parse(p)[0]); } catch { return p; }
  }).sort().join(" ");
}

/** Data already printed once, in one order. */
export function ordered(answer: string): string {
  if (!answer.startsWith("{")) return answer;
  try { const [node, end] = parse(answer); return end === answer.length ? print(node) : answer; } catch { return answer; }
}

/** What stands where two answers of stock's disagree. */
const CHANCED = "?";
const whole = (answer: string): Node | undefined => {
  if (!answer.startsWith("{")) return undefined;
  try { const [node, end] = parse(answer); return end === answer.length ? node : undefined; } catch { return undefined; }
};
const object = (n: Node): n is { [key: string]: Node } => typeof n !== "string" && !Array.isArray(n);

/**
 * Data stock gave two ways, as far as the two agree: a field that differs is chance and reads `?`. A creature is born with
 * a few random fields, and the rest of what it saves is not chance for them. None when the answers are not both data.
 */
export function agreed(first: string, second: string): string | null {
  const a = whole(first), b = whole(second);
  if (a === undefined || b === undefined) return null;
  const both = (x: Node | undefined, y: Node | undefined): Node => {
    if (x === undefined || y === undefined) return CHANCED;
    if (object(x) && object(y)) return Object.fromEntries([...new Set([...Object.keys(x), ...Object.keys(y)])].map((k) => [k, both(x[k], y[k])]));
    if (Array.isArray(x) && Array.isArray(y) && x.length === y.length) return x.map((v, i) => both(v, y[i]));
    return print(x) === print(y) ? x : CHANCED;
  };
  return print(both(a, b));
}

/** Whether `answer` is what `expected` says wherever that says anything. */
export function fits(expected: string, answer: string): boolean {
  if (expected === answer) return true;
  const e = whole(expected), a = whole(answer);
  if (e === undefined || a === undefined) return false;
  const like = (x: Node, y: Node | undefined): boolean => {
    if (x === CHANCED) return true;
    if (y === undefined) return false;
    if (object(x)) return object(y) && Object.keys(y).every((k) => k in x || CHANCE.has(k.replace(/^"|"$/g, ""))) && Object.entries(x).every(([k, v]) => like(v, y[k]));
    if (Array.isArray(x)) return Array.isArray(y) && x.length === y.length && x.every((v, i) => like(v, y[i]));
    return print(x) === print(y);
  };
  return like(e, a);
}
