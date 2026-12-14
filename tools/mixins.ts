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
import { zipEntries, parseClass, type Entry } from "./lib/jar.ts";

/** Vanilla classes named in a class file's annotations (the @Mixin value and targets). */
function mixinTargets(b: Buffer): string[] {
  const cf = parseClass(b, { code: false });
  const out = new Set<string>();
  for (const { name, body } of cf.attrs) {
    if (name !== "RuntimeInvisibleAnnotations" && name !== "RuntimeVisibleAnnotations") continue;
    // Class literals (tag 'c') and string targets (tag 's') anywhere in the annotations.
    for (let j = 0; j + 2 < body.length; j++) {
      if (body[j] !== 0x63 && body[j] !== 0x73) continue;
      const k = body.readUInt16BE(j + 1);
      if (k <= 0 || k >= cf.cp.tags.length || cf.cp.tags[k] !== 1) continue;
      const s = cf.cp.utf8(k);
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
