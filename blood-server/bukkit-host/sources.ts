// Names the sources the embedded host classes are built from, so a check can tell when they are behind.
import { readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";

export function sourceHash(): string {
  const here = import.meta.dir;
  const hash = new Bun.CryptoHasher("sha256");
  const java = readdirSync(join(here, "java"), { recursive: true, encoding: "utf8" })
    .filter((f) => f.endsWith(".java")).map((f) => join(here, "java", f));
  for (const f of [join(here, "generate.ts"), join(here, "Stubs.java"), join(here, "blocks.ts"), ...java].sort()) {
    hash.update(relative(here, f).replaceAll("\\", "/")).update(readFileSync(f));
  }
  return hash.digest("hex").slice(0, 16);
}
