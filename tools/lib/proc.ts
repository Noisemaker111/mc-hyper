// Short helper commands (javac, jar, tar, unzip, git) as argv arrays, never shell strings: a Bun shell template with
// `&&`, `>` or `cd` broke on a Bun update (docs/HISTORY.md Stage 0) and tools/lib/lint.test.ts now rejects shell operators in
// any tools/ template. A failure names the command, its exit code and the end of its stderr.
import { cpSync, linkSync, mkdirSync, readdirSync, statSync, symlinkSync, readlinkSync, lstatSync } from "node:fs";
import { join } from "node:path";

export interface ExecOpts { cwd?: string; env?: Record<string, string>; stdout?: string /* file path */; allowFail?: boolean }

export async function exec(argv: string[], o: ExecOpts = {}): Promise<string> {
  const p = Bun.spawn(argv, { cwd: o.cwd, env: { ...process.env, ...o.env }, stdout: o.stdout ? Bun.file(o.stdout) : "pipe", stderr: "pipe", stdin: "ignore" });
  const [out, err, code] = await Promise.all([o.stdout ? Promise.resolve("") : new Response(p.stdout as ReadableStream).text(), new Response(p.stderr as ReadableStream).text(), p.exited]);
  if (code !== 0 && !o.allowFail) throw new Error(`${argv.map((a) => (/\s/.test(a) ? JSON.stringify(a) : a)).join(" ").slice(0, 300)}: exit ${code}${err.trim() ? `: ${err.trim().slice(-600)}` : ""}`);
  return out;
}

export function execSync(argv: string[], o: ExecOpts = {}): string {
  const r = Bun.spawnSync(argv, { cwd: o.cwd, env: { ...process.env, ...o.env }, stdout: "pipe", stderr: "pipe" });
  if (r.exitCode !== 0 && !o.allowFail) throw new Error(`${argv.join(" ").slice(0, 300)}: exit ${r.exitCode}: ${r.stderr.toString().trim().slice(-600)}`);
  return r.stdout.toString();
}

/** Copies a tree as hard links (no extra disk; the files a server rewrites are replaced, not edited in place, or are
 * copied by the caller), falling back to a real copy across filesystems. Never symlinks: NeoForge 21.1 could not read a
 * mod's mixin config through a symlinked mods/ and ATM10 stopped at start (pack.ts, docs/HISTORY.md Stage 0 cause 4). */
export function linkTree(src: string, dst: string) {
  mkdirSync(dst, { recursive: true });
  for (const ent of readdirSync(src, { withFileTypes: true })) {
    const s = join(src, ent.name), d = join(dst, ent.name);
    if (ent.isDirectory()) linkTree(s, d);
    else if (ent.isSymbolicLink()) { try { lstatSync(d); } catch { symlinkSync(readlinkSync(s), d); } }
    else {
      try { linkSync(s, d); }
      catch (e: any) {
        if (e?.code === "EEXIST") continue;
        if (e?.code === "EXDEV" || e?.code === "EPERM") cpSync(s, d);
        else throw e;
      }
    }
  }
}

export const sizeOf = (p: string) => { try { return statSync(p).size; } catch { return -1; } };
