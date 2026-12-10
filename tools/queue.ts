// Runs a list of bench/oracle commands one after another (each waits for a calm box by itself), logging to one file,
// and keeps going past a failed step. Usage: bun tools/queue.ts <plan.txt>   (one argument list per line, # comments)
import { appendFileSync } from "node:fs";
const [planFile] = process.argv.slice(2);
const log = planFile.replace(/\.txt$/, ".log");
const lines = (await Bun.file(planFile).text()).split("\n").map((l) => l.trim()).filter((l) => l && !l.startsWith("#"));
for (const [i, line] of lines.entries()) {
  const argv = line.split(/\s+/);
  appendFileSync(log, `\n=== [${i + 1}/${lines.length}] ${new Date().toISOString()} bun ${line}\n`);
  const p = Bun.spawn(["bun", ...argv], { stdout: "pipe", stderr: "pipe" });
  const pump = async (s: ReadableStream<Uint8Array>) => { for await (const c of s) appendFileSync(log, c); };
  await Promise.all([pump(p.stdout), pump(p.stderr), p.exited]);
  appendFileSync(log, `=== exit ${p.exitCode}\n`);
}
appendFileSync(log, `\n=== QUEUE DONE ${new Date().toISOString()}\n`);
