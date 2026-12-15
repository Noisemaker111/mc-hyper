// Which block ids a server's mod jars define: every `assets/<ns>/blockstates/<path>.json` entry in every jar in mods/
// (a block without a blockstate file cannot render, so every mod block has one). Read from each jar's zip central
// directory, no unzip binary. Vanilla ids (minecraft:) are not checked here: the live build reports those itself.
import { existsSync, openSync, readSync, fstatSync, closeSync, readdirSync } from "node:fs";
import { join } from "node:path";

/** Entry names of a zip file, from its central directory. */
export function zipNames(file: string): string[] {
  const fd = openSync(file, "r");
  try {
    const size = fstatSync(fd).size;
    const tailLen = Math.min(size, 65_557);
    const tail = Buffer.alloc(tailLen);
    readSync(fd, tail, 0, tailLen, size - tailLen);
    let eocd = -1;
    for (let i = tailLen - 22; i >= 0; i--) if (tail.readUInt32LE(i) === 0x06054b50) { eocd = i; break; }
    if (eocd < 0) throw new Error(`${file}: not a zip (no end of central directory)`);
    const count = tail.readUInt16LE(eocd + 10), cdSize = tail.readUInt32LE(eocd + 12), cdOff = tail.readUInt32LE(eocd + 16);
    const cd = Buffer.alloc(cdSize);
    readSync(fd, cd, 0, cdSize, cdOff);
    const names: string[] = [];
    for (let p = 0, n = 0; n < count && p + 46 <= cd.length; n++) {
      if (cd.readUInt32LE(p) !== 0x02014b50) break;
      const nl = cd.readUInt16LE(p + 28), xl = cd.readUInt16LE(p + 30), cl = cd.readUInt16LE(p + 32);
      names.push(cd.toString("utf8", p + 46, p + 46 + nl));
      p += 46 + nl + xl + cl;
    }
    return names;
  } finally { closeSync(fd); }
}

/** Every block and item id the jars in `modsDir` define, as `block:<ns>:<path>` (a blockstate file) and
 * `item:<ns>:<path>` (an item model, 1.21.1, or an item definition, 1.21.4+). */
export function idsIn(modsDir: string): Set<string> {
  const ids = new Set<string>();
  if (!existsSync(modsDir)) return ids;
  for (const f of readdirSync(modsDir)) {
    if (!f.endsWith(".jar")) continue;
    let names: string[];
    try { names = zipNames(join(modsDir, f)); } catch { continue; }
    for (const n of names) {
      const m = n.match(/^assets\/([a-z0-9_.-]+)\/(blockstates|models\/item|items)\/([a-z0-9_./-]+)\.json$/);
      if (m) ids.add(`${m[2] === "blockstates" ? "block" : "item"}:${m[1]}:${m[3]}`);
    }
  }
  return ids;
}

/** The ids in `need` (`block:<id>` / `item:<id>`) that no jar defines; vanilla minecraft: ids are skipped (the live
 * build reports those). */
export function missingIds(need: Iterable<string>, have: Set<string>): string[] {
  return [...new Set(need)].filter((id) => !/^(block|item):minecraft:/.test(id) && !have.has(id)).sort();
}
