// Stage a disposable NeoForge server folder holding only the named mods and
// their required dependencies (transitively, from each jar's neoforge.mods.toml),
// copied from a stock server. The player ladder runs on this copy, never on the
// original pack.
//
//   bun tools/ladder-stage.ts OUT_DIR mod1,mod2,... [--from STOCK_SERVER]
//
// Libraries are hard-linked when possible (read-only inputs); config and mods are
// copied, so the run can write freely.
import { copyFileSync, cpSync, existsSync, linkSync, mkdirSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { parseArgs } from "node:util";
import { readFileSync } from "node:fs";
import { zipEntries } from "./lib/jar.ts";

export type ModMeta = { jar: string; ids: string[]; required: string[] };

const BUILTIN = new Set(["minecraft", "neoforge", "forge", "java"]);

export function readMeta(jar: string, bytes: Buffer): ModMeta | undefined {
  const entry = zipEntries(bytes).find((e) => e.name === "META-INF/neoforge.mods.toml");
  return entry ? metaFromToml(jar, entry.read().toString("utf8")) : undefined;
}

export function metaFromToml(jar: string, text: string): ModMeta {
  type Dep = { modId: string; type?: string; mandatory?: boolean };
  const toml = Bun.TOML.parse(text) as { mods?: { modId: string }[]; dependencies?: Record<string, Dep[] | Dep> };
  const ids = (toml.mods ?? []).map((m) => m.modId);
  const required = new Set<string>();
  for (const deps of Object.values(toml.dependencies ?? {})) {
    for (const d of Array.isArray(deps) ? deps : [deps]) {
      if (!d?.modId) continue;
      // NeoForge 20.5+ uses type = "required"; older metadata used mandatory = true.
      const needed = d.type ? d.type.toLowerCase() === "required" : d.mandatory === true;
      if (needed && !BUILTIN.has(d.modId)) required.add(d.modId);
    }
  }
  return { jar, ids, required: [...required] };
}

/** The named mods plus required dependencies, resolved to jars. Throws on a missing provider. */
export function closure(wanted: string[], metas: ModMeta[]): string[] {
  const byId = new Map<string, ModMeta>();
  for (const m of metas) for (const id of m.ids) if (!byId.has(id)) byId.set(id, m);
  const jars = new Set<string>();
  const queue = [...wanted];
  const missing: string[] = [];
  for (let id; (id = queue.shift()) !== undefined; ) {
    const m = byId.get(id);
    if (!m) { missing.push(id); continue; }
    if (jars.has(m.jar)) continue;
    jars.add(m.jar);
    queue.push(...m.required);
  }
  if (missing.length) throw Error(`no jar provides: ${missing.join(", ")}`);
  return [...jars].sort();
}

function linkTree(src: string, dst: string) {
  mkdirSync(dst, { recursive: true });
  for (const name of readdirSync(src)) {
    const s = join(src, name), d = join(dst, name);
    if (statSync(s).isDirectory()) linkTree(s, d);
    else try { linkSync(s, d); } catch { copyFileSync(s, d); }
  }
}

async function main() {
  const { values, positionals } = parseArgs({ allowPositionals: true, options: { from: { type: "string" } } });
  const [out, modList] = positionals;
  if (!out || !modList) throw Error("usage: bun tools/ladder-stage.ts OUT_DIR mod1,mod2,... [--from STOCK_SERVER]");
  const from = values.from ?? join(homedir(), "Projects/mc-hyper/.runs/atm10-frameless-census/stock-atm10-server");
  const metas: ModMeta[] = [];
  for (const jar of readdirSync(join(from, "mods")).filter((n) => n.endsWith(".jar"))) {
    const meta = readMeta(jar, readFileSync(join(from, "mods", jar)));
    if (meta) metas.push(meta);
  }
  const jars = closure(modList.split(","), metas);
  if (existsSync(out)) rmSync(out, { recursive: true, force: true });
  mkdirSync(join(out, "mods"), { recursive: true });
  linkTree(join(from, "libraries"), join(out, "libraries"));
  for (const dir of ["config", "defaultconfigs"]) if (existsSync(join(from, dir))) cpSync(join(from, dir), join(out, dir), { recursive: true });
  for (const f of ["eula.txt", "server.properties", "user_jvm_args.txt"]) if (existsSync(join(from, f))) copyFileSync(join(from, f), join(out, f));
  for (const jar of jars) copyFileSync(join(from, "mods", jar), join(out, "mods", jar));
  writeFileSync(join(out, "ladder-mods.txt"), jars.join("\n") + "\n");
  console.log(`staged ${jars.length} jars for ${modList} in ${out}`);
  for (const jar of jars) console.log(`  ${jar}`);
}

if (import.meta.main) await main();
