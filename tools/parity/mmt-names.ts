import { readdirSync } from "node:fs";
import { delimiter, join, resolve } from "node:path";

// Compile both directions of Fabric name translation from the same MMT checkout.
export function mmtNames(root: string, out: string, ...probes: string[]) {
  const mmt = resolve(root, "../modding-accelerator");
  const port = join(mmt, "tools/port");
  const source = [port, ...readdirSync(port, {recursive:true, withFileTypes:true})
    .filter(e => e.isDirectory()).map(e => join(e.parentPath, e.name)),
    ...["cli", "", "common"].map(p => join(mmt, "tools", p))];
  const asm = join(mmt, "tools/perf/lib/*");
  return {
    classpath: out + delimiter + asm,
    compile: ["javac", "-proc:none", "-cp", asm, "-sourcepath", source.join(delimiter), "-d", out,
      ...probes.map(name => join(import.meta.dir, name + ".java")),
      join(port, "names/VersionMap.java"), join(port, "names/ModNames.java")],
  };
}
