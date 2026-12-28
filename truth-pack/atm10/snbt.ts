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
