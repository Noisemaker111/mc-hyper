// What `blood-mixin` cannot weave, across mods: weaves each NeoForge 1.21.1 mod jar alone onto the
// server jar and ranks every queued or failed injector by how many mods have it.
// The server it weaves onto is the one NeoForge runs: the SRG jar with NeoForge's patched classes over it.
// It then weaves all of them together and has Java's bytecode verifier judge every woven class.
// Usage: bun tools/mixin-scan.ts <blood-mixin binary> [JDK 21 home]
import { existsSync, mkdirSync, readdirSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { availableParallelism, homedir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import { resolvePack } from "./lib/pack";

const root = resolve(import.meta.dir, "..");
const bin = resolve(process.argv[2] ?? "");
const jdk = resolve(process.argv[3] ?? "/srv/t3/.mmt/jdks/temurin-21-linux-x64");

function findJar(dir: string, name: RegExp): string | undefined {
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const p = join(dir, e.name);
    if (e.isDirectory()) { const hit = findJar(p, name); if (hit) return hit; }
    else if (name.test(e.name)) return p;
  }
}

const merge = `
import sys, zipfile
base, over = map(zipfile.ZipFile, sys.argv[1:3])
top = set(over.namelist())
with zipfile.ZipFile(sys.argv[3], "w") as out:
    for name in sorted(set(base.namelist()) | top):
        if not name.endswith("/"):
            out.writestr(name, (over if name in top else base).read(name))
`;

function patchedServer(pack: string): string {
  const srg = findJar(join(pack, "libraries", "net", "minecraft", "server"), /^server-.*-srg\.jar$/);
  const patches = findJar(join(pack, "libraries", "net", "neoforged", "neoforge"), /^neoforge-.*-server\.jar$/);
  if (!srg || !patches) throw new Error("mixin-scan: the pack has no SRG server jar and NeoForge server jar");
  const out = join(homedir(), ".cache/mc-hyper", `patched-${basename(patches)}`);
  if (!existsSync(out)) {
    mkdirSync(dirname(out), { recursive: true });
    const made = Bun.spawnSync(["python3", "-I", "-c", merge, srg, patches, `${out}.part`], { stderr: "inherit" });
    if (made.exitCode !== 0) throw new Error("mixin-scan: could not build the patched server jar");
    renameSync(`${out}.part`, out);
  }
  return out;
}

/** All mods at once, as a pack runs them: weave, then have Java verify every woven class. */
async function verifyTogether(pack: string, target: string, jars: Map<string, string>) {
  const woven = join(homedir(), ".cache/mc-hyper/mixin-verify");
  rmSync(woven, { recursive: true, force: true });
  mkdirSync(woven, { recursive: true });
  const together = Bun.spawn([bin, "weave", target, ...jars.values(), "--out-dir", join(woven, "out")], { stdout: "pipe", timeout: 60_000 });
  if (!(await new Response(together.stdout).text()).includes("WEAVE_SUMMARY")) throw new Error("mixin-scan: weaving every mod together did not finish");
  const libraries = [...new Bun.Glob("**/*.jar").scanSync(join(pack, "libraries"))].map((p) => join(pack, "libraries", p)).sort();
  writeFileSync(join(woven, "classpath.txt"), [target, ...libraries, ...jars.values()].join("\n"));
  const java = join(jdk, "bin/java");
  const checked = Bun.spawn([java, join(root, "tools/probe/WovenVerify.java"), join(woven, "out"), join(woven, "classpath.txt"), join(woven, "rejected.txt")], { cwd: woven, stdout: "pipe", stderr: "inherit", timeout: 60_000 });
  const verdict = (await new Response(checked.stdout).text()).match(/verified=(\d+) rejected=(\d+) unloadable=(\d+)/);
  if (!verdict) throw new Error("mixin-scan: the verifier did not finish");
  const [, passed, rejected, unloadable] = verdict;
  const judged = `Woven together, Java's verifier accepts ${passed} classes and rejects ${rejected} (${join("~/.cache/mc-hyper/mixin-verify", "rejected.txt")}); ${unloadable} are client classes a server cannot load.`;
  return { passed, rejected, unloadable, judged };
}

async function main() {
  const started = performance.now();
  const pack = await resolvePack("atm10-8.7"); // pinned in tools/manifest.toml
  const target = patchedServer(pack);
  if (!existsSync(bin)) throw new Error("usage: bun tools/mixin-scan.ts <blood-mixin binary>");
  const popular = "/srv/t3/.mmt/exposure/jars/neoforge-1.21.1";
  const jars = new Map<string, string>(); // one copy of each file name and size
  for (const dir of [join(pack, "mods"), popular].filter((d) => existsSync(d))) {
    for (const f of readdirSync(dir)) {
      if (f.endsWith(".jar")) jars.set(`${f}:${statSync(join(dir, f)).size}`, join(dir, f));
    }
  }

  const problems = new Map<string, Map<string, number>>(); // problem -> mod -> count
  const note = (problem: string, mod: string, n = 1) => {
    const mods = problems.get(problem) ?? new Map<string, number>();
    mods.set(mod, (mods.get(mod) ?? 0) + n);
    problems.set(problem, mods);
  };
  let mixins = 0, applied = 0;
  const verifying = verifyTogether(pack, target, jars); // alongside the one-mod weaves
  const queue = [...jars.values()];
  await Promise.all(Array.from({ length: availableParallelism() }, async () => {
    for (let jar = queue.pop(); jar; jar = queue.pop()) {
      const mod = basename(jar);
      const child = Bun.spawn([bin, "weave", target, jar], { stdout: "pipe", stderr: "pipe", timeout: 30_000 });
      const [out, err] = await Promise.all([new Response(child.stdout).text(), new Response(child.stderr).text()]);
      await child.exited;
      if (!out.includes("WEAVE_SUMMARY")) note(`no summary (crash or timeout): ${err.split("\n")[0].slice(0, 120)}`, mod);
      mixins += Number(out.match(/ mixin_classes=(\d+)/)?.[1] ?? 0);
      applied += Number(out.match(/WEAVE_MIXINS applied=(\d+)/)?.[1] ?? 0);
      for (const [, key, n] of (out.match(/^WEAVE_PHASE2_QUEUE (.*)$/m)?.[1] ?? "").matchAll(/(\w+)=(\d+)/g)) {
        if (Number(n) > 0) note(`queued ${key}`, mod, Number(n));
      }
      for (const [, missed] of out.matchAll(/^WEAVE_MISS (@Local.*|redirect @Local ref|modify_variable:.*)$/gm)) note(missed, mod);
      for (const line of out.split("\n")) {
        const failed = line.match(/^(WEAVE_ERR|EMIT_ERR|REPARSE_ERR|MOD_LOAD_WARN|TARGET_\w+)[^:]*: (.*)$/);
        // Names of one mod's classes and members do not group; the message's shape does.
        if (failed) note(`${failed[1]}: ${failed[2].replace(/[\w$]+\/[\w$\/]+/g, "<class>").replace(/\d+/g, "N").slice(0, 140)}`, mod);
      }
    }
  }));

  const { passed, rejected, judged } = await verifying;
  const ranked = [...problems].map(([problem, mods]) => ({
    problem, mods: mods.size, count: [...mods.values()].reduce((a, b) => a + b, 0),
    examples: [...mods].sort((a, b) => b[1] - a[1]).slice(0, 3).map(([m]) => m),
  })).sort((a, b) => b.mods - a.mods || b.count - a.count);
  const head = `${jars.size} NeoForge 1.21.1 mods, ${mixins} mixin classes, ${applied} mixins applied to the server jar`;
  writeFileSync(join(root, "docs/mixin-scan.md"), [
    "# What blood-mixin cannot weave, across mods", "",
    "Generated by `bun tools/mixin-scan.ts`. Do not edit; rerun it.", "",
    `${head}. Each mod is woven alone, so injectors into other mods' classes are not exercised.`, "",
    judged, "",
    "| Problem | Mods | Injectors | Examples |", "|---|---:|---:|---|",
    ...ranked.map((r) => `| ${r.problem.replace(/\|/g, "\\|")} | ${r.mods} | ${r.count} | ${r.examples.join(", ")} |`), "",
  ].join("\n"));
  console.log(`${head}; verifier ${passed} ok, ${rejected} rejected; ${ranked.length} kinds of problem, ${((performance.now() - started) / 1000).toFixed(1)}s -> docs/mixin-scan.md`);
}

await main();
