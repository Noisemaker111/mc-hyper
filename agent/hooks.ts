// Which mods hook the game's methods a family is about to pin: `bun agent/hooks.ts MODS CLASS[,CLASS...] METHOD[,METHOD...]` (internal names, as net/minecraft/world/level/Level).
// A hooked method is no longer the code the family was written from, so in that pack the family stays off, and no bench on the bare game shows it.
// Prints `hook` for a mixin made for one of the classes that names one of the methods, `other` for one that names none of them.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { zipEntries } from "../tools/lib/jvm-gaps-class.ts";

const [mods, classList, methodList] = process.argv.slice(2);
if (!methodList) throw new Error("bun agent/hooks.ts MODS CLASS[,CLASS...] METHOD[,METHOD...]");
const classes = new Set(classList.split(",")), methods = methodList.split(",");
const MIXIN = "Lorg/spongepowered/asm/mixin/Mixin;";

/** The strings of a class's constant pool, by index. */
function strings(b: Buffer): Map<number, string> {
  const found = new Map<number, string>(), n = b.readUInt16BE(8);
  for (let i = 1, p = 10; i < n; i++) {
    const tag = b[p];
    if (tag === 1) { const l = b.readUInt16BE(p + 1); found.set(i, b.toString("utf8", p + 3, p + 3 + l)); p += 3 + l; }
    else if (tag === 5 || tag === 6) { p += 9; i++; }
    else p += tag === 15 ? 4 : [7, 8, 16, 19, 20].includes(tag) ? 3 : 5;
  }
  return found;
}

/** The classes a mixin says it is made for: `value` (classes) and `targets` (names) of its annotation. */
function targets(b: Buffer, pool: Map<number, string>): Set<string> {
  const got = new Set<string>(), type = [...pool].find(([, s]) => s === MIXIN)?.[0];
  if (type === undefined) return got;
  const mark = Buffer.from([type >> 8, type & 255]);
  for (let at = b.indexOf(mark); at >= 0; at = b.indexOf(mark, at + 1)) {
    let p = at + 2;
    const pairs = p + 2 <= b.length ? b.readUInt16BE(p) : 0;
    p += 2;
    if (pairs < 1 || pairs > 4) continue; // the same two bytes somewhere else
    for (let k = 0; k < pairs && p + 5 <= b.length; k++) {
      const name = pool.get(b.readUInt16BE(p)), list = b[p + 2] === 0x5b;
      p += 3;
      if (!list) { p += 2; continue; }
      const count = b.readUInt16BE(p);
      p += 2;
      for (let i = 0; i < count && p + 3 <= b.length; i++, p += 3) {
        const v = pool.get(b.readUInt16BE(p + 1)) ?? "";
        if (name === "value" || name === "targets") got.add(v.replace(/^L(.*);$/, "$1").replaceAll(".", "/"));
      }
    }
  }
  return got;
}

function look(bytes: Buffer, jar: string, deep: number) {
  for (const e of zipEntries(bytes)) {
    if (e.name.endsWith(".jar") && deep < 3) look(e.data(), `${jar} > ${e.name.split("/").pop()}`, deep + 1);
    if (!e.name.endsWith(".class")) continue;
    const b = e.data();
    if (!b.includes(MIXIN)) continue;
    const pool = strings(b), on = [...targets(b, pool)].filter((c) => classes.has(c));
    if (!on.length) continue;
    const hit = methods.filter((m) => [...pool.values()].some((s) => s === m || s === `${m}*` || s.startsWith(`${m}(`) || s.includes(`;${m}(`)));
    console.log(`${hit.length ? "hook " : "other"} ${jar}  ${e.name.slice(0, -6)}  ${on.map((c) => c.split("/").pop()).join(",")}  ${hit.join(",")}`);
  }
}

for (const f of readdirSync(mods).filter((f) => f.endsWith(".jar")).sort()) look(readFileSync(join(mods, f)), f, 0);
