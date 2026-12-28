// Which jars of a mods folder a few of them need beside them, by what each says it requires (META-INF/neoforge.mods.toml),
// the mods carried inside a jar (META-INF/jarjar) counting as that jar's.
import { spawnSync } from "node:child_process";
import { mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

type Jar = { has: string[]; needs: string[]; speaks: string[] };

const entry = (jar: string, name: string) => spawnSync("unzip", ["-p", jar, name], { maxBuffer: 1 << 28 }).stdout;

function read(jar: string, scratch: string, into: Jar) {
  const toml = entry(jar, "META-INF/neoforge.mods.toml").toString();
  if (toml) {
    const said = Bun.TOML.parse(toml) as { modLoader?: string; mods?: { modId: string }[]; dependencies?: Record<string, { modId: string; type?: string; side?: string }[]> };
    into.has.push(...(said.mods ?? []).map((m) => m.modId));
    // A language of its own is a library jar with no mod list, known by its name.
    if (said.modLoader && said.modLoader !== "javafml" && said.modLoader !== "lowcodefml") into.speaks.push(said.modLoader);
    for (const d of Object.values(said.dependencies ?? {}).flat()) if ((d.type ?? "required").toLowerCase() === "required" && d.side !== "CLIENT") into.needs.push(d.modId);
  }
  const list = spawnSync("unzip", ["-Z1", jar, "META-INF/jarjar/*.jar"], { encoding: "utf8" }).stdout.split("\n").filter((n) => n.endsWith(".jar"));
  list.forEach((name, i) => {
    const inner = join(scratch, `${into.has.length}-${i}-${name.split("/").at(-1)}`);
    writeFileSync(inner, entry(jar, name));
    read(inner, scratch, into);
  });
}

/** The jars of `dir` whose names start with one of `starts`, and every jar they require, by name. */
export function withRequired(dir: string, starts: string[]): string[] {
  const scratch = mkdtempSync(join(tmpdir(), "mods-"));
  try {
    const jars = new Map<string, Jar>();
    for (const name of readdirSync(dir).filter((n) => n.endsWith(".jar"))) {
      const jar: Jar = { has: [], needs: [], speaks: [] };
      read(join(dir, name), scratch, jar);
      jars.set(name, jar);
    }
    const taken = new Set<string>();
    const take = (name: string) => {
      if (taken.has(name)) return;
      taken.add(name);
      for (const id of jars.get(name)!.needs) {
        const giver = [...jars].find(([, j]) => j.has.includes(id));
        if (giver) take(giver[0]);
      }
      const plain = (s: string) => s.toLowerCase().replace(/[^a-z]/g, "");
      for (const language of jars.get(name)!.speaks) for (const other of jars.keys()) if (plain(other).startsWith(plain(language))) take(other);
    };
    for (const start of starts) {
      const found = [...jars.keys()].filter((n) => n.toLowerCase().startsWith(start.toLowerCase()));
      if (!found.length) throw new Error(`no jar's name starts with ${start}`);
      found.forEach(take);
    }
    return [...taken].sort();
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
}
