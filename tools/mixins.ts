#!/usr/bin/env bun
// Mixin census: which vanilla classes a modpack's mods patch, and which mods patch each.
// Reads every jar in a mods folder (and the jars nested under META-INF/jarjar), follows each
// *.mixins.json to its mixin classes, and reads the @Mixin targets from the class files.
// Client-only mixins ("client" lists) are skipped: a server never applies them.
//
//   bun tools/mixins.ts <mods-dir>                         summary + most-patched classes
//   bun tools/mixins.ts <mods-dir> --grep levelgen/        classes whose name contains the text
//   bun tools/mixins.ts <mods-dir> --json > census.json    every target with its mods
//
// It answers "would replacing this vanilla method collide with a mod?" before a run; the
// agent still checks the post-mixin bytecode of every method it takes over at class load.
import { readdirSync, readFileSync } from "node:fs";
import { join, basename } from "node:path";
import { inflateRawSync } from "node:zlib";

type Entry = { name: string; read: () => Buffer };

/** Central-directory zip reader: stored and deflated entries, which is what jars use. */
function zipEntries(buf: Buffer): Entry[] {
  let eocd = -1;
  for (let i = buf.length - 22; i >= Math.max(0, buf.length - 65557); i--) {
    if (buf.readUInt32LE(i) === 0x06054b50) { eocd = i; break; }
  }
  if (eocd < 0) throw new Error("no end-of-central-directory record");
  const count = buf.readUInt16LE(eocd + 10);
  let p = buf.readUInt32LE(eocd + 16);
  const out: Entry[] = [];
  for (let n = 0; n < count; n++) {
    if (buf.readUInt32LE(p) !== 0x02014b50) throw new Error("bad central directory entry");
    const method = buf.readUInt16LE(p + 10);
    const size = buf.readUInt32LE(p + 20);
    const nameLen = buf.readUInt16LE(p + 28);
    const extraLen = buf.readUInt16LE(p + 30);
    const commentLen = buf.readUInt16LE(p + 32);
    const local = buf.readUInt32LE(p + 42);
    const name = buf.toString("utf8", p + 46, p + 46 + nameLen);
    out.push({
      name,
      read: () => {
        const start = local + 30 + buf.readUInt16LE(local + 26) + buf.readUInt16LE(local + 28);
        const data = buf.subarray(start, start + size);
        if (method === 0) return Buffer.from(data);
        if (method === 8) return inflateRawSync(data);
        throw new Error(`zip method ${method} in ${name}`);
      },
    });
    p += 46 + nameLen + extraLen + commentLen;
  }
  return out;
}

/** Vanilla classes named in a class file's annotations (the @Mixin value and targets). */
function mixinTargets(b: Buffer): string[] {
  const cp: (string | null)[] = [null];
  let i = 10;
  const n = b.readUInt16BE(8);
  for (let k = 1; k < n; k++) {
    const t = b[i];
    if (t === 1) { const l = b.readUInt16BE(i + 1); cp.push(b.toString("utf8", i + 3, i + 3 + l)); i += 3 + l; }
    else if (t === 5 || t === 6) { cp.push(null, null); i += 9; k++; }
    else if (t === 7 || t === 8 || t === 16 || t === 19 || t === 20) { cp.push(null); i += 3; }
    else if (t === 3 || t === 4 || t === 9 || t === 10 || t === 11 || t === 12 || t === 17 || t === 18) { cp.push(null); i += 5; }
    else if (t === 15) { cp.push(null); i += 4; }
    else return [];
  }
  i += 6;
  i += 2 + 2 * b.readUInt16BE(i); // interfaces
  for (let s = 0; s < 2; s++) { // fields, then methods
    const c = b.readUInt16BE(i); i += 2;
    for (let m = 0; m < c; m++) {
      i += 6;
      const a = b.readUInt16BE(i); i += 2;
      for (let x = 0; x < a; x++) i += 6 + b.readUInt32BE(i + 2);
    }
  }
  const out = new Set<string>();
  const attrs = b.readUInt16BE(i); i += 2;
  for (let x = 0; x < attrs; x++) {
    const name = cp[b.readUInt16BE(i)];
    const len = b.readUInt32BE(i + 2);
    const body = b.subarray(i + 6, i + 6 + len);
    i += 6 + len;
    if (name !== "RuntimeInvisibleAnnotations" && name !== "RuntimeVisibleAnnotations") continue;
    // Class literals (tag 'c') and string targets (tag 's') anywhere in the annotations.
    for (let j = 0; j + 2 < body.length; j++) {
      if (body[j] !== 0x63 && body[j] !== 0x73) continue;
      const s = cp[body.readUInt16BE(j + 1)];
      if (typeof s !== "string") continue;
      if (s.startsWith("Lnet/minecraft/") && s.endsWith(";")) out.add(s.slice(1, -1));
      else if (s.startsWith("net.minecraft.") || s.startsWith("net/minecraft/")) out.add(s.replaceAll(".", "/"));
    }
  }
  return [...out];
}

type Census = {
  jars: number; withMixins: number; mixinClasses: number;
  accessTransformers: number; coremods: number; unreadable: string[];
  targets: Map<string, Set<string>>;
};

function scanJar(entries: Entry[], mod: string, c: Census): number {
  const byName = new Map(entries.map((e) => [e.name, e]));
  let found = 0;
  for (const e of entries) {
    if (e.name.startsWith("META-INF/jarjar/") && e.name.endsWith(".jar")) {
      try { found += scanJar(zipEntries(e.read()), mod, c); } catch { /* not a zip we can read */ }
      continue;
    }
    if (e.name.includes("/") || !/mixins?[^/]*\.json$/.test(e.name)) continue;
    let cfg: any;
    try { cfg = JSON.parse(e.read().toString("utf8")); } catch { continue; }
    if (!cfg || typeof cfg.package !== "string") continue;
    const pkg = cfg.package.replaceAll(".", "/");
    for (const list of [cfg.mixins, cfg.server]) {
      for (const m of Array.isArray(list) ? list : []) {
        const cls = byName.get(`${pkg}/${String(m).replaceAll(".", "/")}.class`);
        if (!cls) continue;
        found++;
        let ts: string[] = [];
        try { ts = mixinTargets(cls.read()); } catch { /* malformed class: counted, no targets */ }
        for (const t of ts) {
          let mods = c.targets.get(t);
          if (!mods) c.targets.set(t, (mods = new Set()));
          mods.add(mod);
        }
      }
    }
  }
  return found;
}

export function census(modsDir: string): Census {
  const c: Census = { jars: 0, withMixins: 0, mixinClasses: 0, accessTransformers: 0, coremods: 0, unreadable: [], targets: new Map() };
  for (const f of readdirSync(modsDir).filter((f) => f.endsWith(".jar")).sort()) {
    c.jars++;
    let entries: Entry[];
    try { entries = zipEntries(readFileSync(join(modsDir, f))); } catch { c.unreadable.push(f); continue; }
    if (entries.some((e) => e.name.endsWith("accesstransformer.cfg"))) c.accessTransformers++;
    if (entries.some((e) => e.name.endsWith("coremods.json"))) c.coremods++;
    const n = scanJar(entries, basename(f, ".jar"), c);
    if (n) { c.withMixins++; c.mixinClasses += n; }
  }
  return c;
}

if (import.meta.main) {
  const args = process.argv.slice(2);
  const dir = args.find((a) => !a.startsWith("--") && args[args.indexOf(a) - 1] !== "--grep");
  if (!dir) {
    console.error("usage: bun tools/mixins.ts <mods-dir> [--grep <text>] [--json]");
    process.exit(2);
  }
  const grepAt = args.indexOf("--grep");
  const grep = grepAt >= 0 ? args[grepAt + 1] : undefined;
  const c = census(dir);
  const rows = [...c.targets].map(([t, mods]) => ({ target: t.replace(/^net\/minecraft\//, ""), mods: [...mods].sort() }))
    .filter((r) => !grep || r.target.includes(grep))
    .sort((a, b) => b.mods.length - a.mods.length || a.target.localeCompare(b.target));
  if (args.includes("--json")) {
    const { targets, ...summary } = c;
    console.log(JSON.stringify({ ...summary, patchedClasses: c.targets.size, targets: rows }, null, 1));
  } else {
    console.log(`${c.jars} jars, ${c.withMixins} with server mixins: ${c.mixinClasses} mixin classes patching ${c.targets.size} vanilla classes; ${c.accessTransformers} access transformers, ${c.coremods} coremods${c.unreadable.length ? `; unreadable: ${c.unreadable.join(", ")}` : ""}`);
    for (const r of rows.slice(0, grep ? rows.length : 25)) console.log(`${String(r.mods.length).padStart(4)}  ${r.target}  (${r.mods.join(", ")})`);
  }
}
