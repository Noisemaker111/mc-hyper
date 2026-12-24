// Runs oracle/Decode.java over the dumps of `REFRACT_DUMP=<dir> node e2e/mchyper.cjs ...`, each with
// its own version's stock jar (26.x). Run: bun oracle/check.ts <dir> <version>...
import { existsSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

const cache = process.env.REFRACT_CACHE ?? join(homedir(), ".cache/mchyper-refract");
const [dir, ...versions] = process.argv.slice(2);
if (!dir || !versions.length) throw new Error("Usage: bun oracle/check.ts <dump dir> <version>...");
let failed = false;
for (const version of versions) {
  const root = join(cache, version);
  const jar = join(root, `versions/${version}/server-${version}.jar`);
  if (!existsSync(jar)) throw new Error(`no stock jar for ${version}: bun gen/stock.ts ${version}`);
  const libs = [...new Bun.Glob("libraries/**/*.jar").scanSync(root)].map((p) => join(root, p));
  const run = Bun.spawnSync(["java", "-cp", [jar, ...libs].join(":"), join(import.meta.dir, "Decode.java"), join(dir, `${version}.dump`), join(dir, `${version}.kinds`)],
    { cwd: dir, stdout: "pipe", stderr: "pipe" });
  const lines = run.stdout.toString().split("\n").filter((l) => / kinds failing$|^FAIL /.test(l));
  console.log(`${version}: ${lines.length ? lines.join("\n") : `${run.stderr}`.slice(-3000)}`);
  failed ||= run.exitCode !== 0;
}
process.exit(failed ? 1 : 0);
