/**
 * `bun tools/mod-calls.ts [mods-dir ...]` — which JDK methods that blood-jvm answers itself do mods call?
 *
 * One pass over every mod jar (nested jars included) of the popular-mod corpus and ATM10, ranked by how many
 * distinct mods name each method. Writes docs/mod-calls.md (read this) and docs/mod-calls.json (feeds jdk-diff).
 * Calls by reflection are not seen.
 */
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync, statSync } from "node:fs";
import { availableParallelism, homedir } from "node:os";
import { join, resolve } from "node:path";
import { isMainThread, parentPort, Worker } from "node:worker_threads";
import { ACC_NATIVE, parseClass, zipEntries } from "./lib/jvm-gaps-class";
import { hostBodies, matcher } from "./lib/jvm-gaps-host";
import { resolvePack } from "./lib/pack";

/** `boot` is each `invokedynamic` or dynamic-constant bootstrap method a jar's classes hold a handle to. */
interface Scan { refs: string[]; boot: string[]; natives: number; classes: number }

/** Every `owner name desc` method a jar's constant pools name in the JDK's packages. */
function scan(buf: Buffer, out: { refs: Set<string>; boot: Set<string>; natives: number; classes: number }) {
  for (const e of zipEntries(buf)) {
    if (e.name.endsWith(".jar")) scan(e.data(), out);
    else if (e.name.endsWith(".class") && !e.name.endsWith("module-info.class")) {
      const k = parseClass(e.data());
      out.classes++;
      out.natives += k.methods.filter((m) => m.flags & ACC_NATIVE).length;
      for (const c of k.cp) {
        if (Array.isArray(c) && c[0] === 17) out.boot.add("dynamic constant");
        // A method handle on a method named like a bootstrap: its owner is what links the call site.
        if (Array.isArray(c) && c[0] === 15) {
          const member = k.cp[c[2]];
          if (Array.isArray(member) && (member[0] === 10 || member[0] === 11)) {
            const owner = k.cp[k.cp[member[1]][1]] as string;
            const name = k.cp[k.cp[member[2]][1]] as string;
            if (/^java\/lang\/(invoke|runtime)\//.test(owner) || /bootstrap|metafactory/i.test(name)) out.boot.add(`${owner} ${name}`);
          }
        }
        if (!Array.isArray(c) || (c[0] !== 10 && c[0] !== 11)) continue;
        const owner = k.cp[k.cp[c[1]][1]] as string;
        if (!/^(java|javax|jdk|sun)\//.test(owner)) continue;
        const nat = k.cp[c[2]];
        out.refs.add(`${owner} ${k.cp[nat[1]]} ${k.cp[nat[2]]}`);
      }
    }
  }
}

if (!isMainThread) {
  parentPort!.on("message", (jar: string) => {
    const out = { refs: new Set<string>(), boot: new Set<string>(), natives: 0, classes: 0 };
    try {
      scan(readFileSync(jar), out);
      parentPort!.postMessage({ refs: [...out.refs], boot: [...out.boot], natives: out.natives, classes: out.classes } satisfies Scan);
    } catch (error) {
      parentPort!.postMessage({ error: `${jar}: ${(error as Error).message}` });
    }
  });
}

async function corpus(): Promise<string[]> {
  const exposure = "/srv/t3/.mmt/exposure/jars";
  const popular = existsSync(exposure) ? readdirSync(exposure).map((d) => join(exposure, d)) : [];
  const pack = join(await resolvePack("atm10-8.7"), "mods"); // pinned in tools/manifest.toml
  return [pack, ...popular].filter((d) => existsSync(d));
}

async function main() {
  const started = performance.now();
  const root = resolve(import.meta.dirname, "..");
  const dirs = process.argv.length > 2 ? process.argv.slice(2) : await corpus();
  // The same file name in two folders is the same build of a mod.
  const jars = new Map<string, string>();
  for (const d of dirs) for (const f of readdirSync(d)) if (f.endsWith(".jar")) jars.set(f, join(d, f));
  if (!jars.size) throw new Error("mod-calls: no mod jars; pass mods folders");

  const cache = join(homedir(), ".cache/mc-hyper/mod-calls");
  mkdirSync(cache, { recursive: true });
  const scanner = readFileSync(import.meta.filename, "utf8");
  const saved = (jar: string) => join(cache, `${Bun.hash(`${scanner}\n${jar} ${statSync(jar).size} ${statSync(jar).mtimeMs}`).toString(36)}.json`);
  const scans: Scan[] = [];
  const unreadable: string[] = [];
  const todo: string[] = [];
  for (const jar of jars.values()) {
    if (existsSync(saved(jar))) scans.push(JSON.parse(readFileSync(saved(jar), "utf8")));
    else todo.push(jar);
  }
  await Promise.all(Array.from({ length: Math.min(availableParallelism(), todo.length) }, () => new Promise<void>((done, fail) => {
    const w = new Worker(import.meta.filename);
    let jar: string | undefined;
    const next = () => {
      jar = todo.pop();
      if (jar) w.postMessage(jar);
      else void w.terminate().then(() => done());
    };
    w.on("message", (m: Scan & { error?: string }) => {
      if (m.error) unreadable.push(m.error);
      else {
        writeFileSync(saved(jar!), JSON.stringify(m));
        scans.push(m);
      }
      next();
    });
    w.on("error", fail);
    next();
  })));

  const jvm = join(root, "blood-jvm");
  const host = hostBodies(readdirSync(jvm).filter((f) => f.endsWith(".blood") && f !== ".blood" && !f.endsWith("_tests.blood")).sort()
    .map((f) => ({ file: f, text: readFileSync(join(jvm, f), "utf8") })));
  const answers = matcher(host.methods);
  const counts = new Map<string, number>();
  for (const s of scans) for (const r of s.refs) counts.set(r, (counts.get(r) ?? 0) + 1);
  const answered = [...counts]
    .flatMap(([method, mods]) => {
      const rule = answers(...(method.split(" ") as [string, string, string]));
      return rule ? [{ method, mods, at: `${rule.file}:${rule.line}` }] : [];
    })
    .sort((a, b) => b.mods - a.mods || a.method.localeCompare(b.method));
  const byClass = new Map<string, number>();
  for (const a of answered) {
    const c = a.method.split(" ")[0];
    byClass.set(c, (byClass.get(c) ?? 0) + a.mods);
  }
  const linkers = new Map<string, number>();
  for (const s of scans) for (const b of s.boot) linkers.set(b, (linkers.get(b) ?? 0) + 1);
  const bootstraps = [...linkers].filter(([method]) => method === "dynamic constant" || /^java\/lang\/(invoke|runtime)\//.test(method))
    .sort((a, b) => b[1] - a[1]).map(([method, mods]) => ({ method, mods }));
  const report = { bootstraps, mods: scans.length, unreadable: unreadable.sort(), jniMods: scans.filter((s) => s.natives).length, answered };
  writeFileSync(join(root, "docs/mod-calls.json"), JSON.stringify(report, null, 1) + "\n");
  writeFileSync(join(root, "docs/mod-calls.md"), [
    "# What mods call that blood-jvm answers itself",
    "",
    "Generated by `bun tools/mod-calls.ts`. Do not edit; rerun it.",
    "",
    `${scans.length} distinct mod jars (the popular Modrinth mods per loader and version, and ATM10) name ${answered.length} JDK methods`,
    "that a host body answers instead of the JDK's bytecode. A wrong answer in one reaches every mod that makes the call;",
    "`bun tools/jdk-diff.ts` asks real Java and blood-jvm and lists the answers that differ.",
    `${report.jniMods} mods declare native (JNI) methods; blood-jvm runs their libraries on x86-64 Linux (\`blood-jvm/jni.blood\`).`,
    "",
    "## What links `invokedynamic` and dynamic constants",
    "",
    ...bootstraps.slice(0, 20).map((b) => `- \`${b.method}\` ${b.mods} mods`),
    "",
    "## By class (mod-and-method pairs)",
    "",
    ...[...byClass].sort((a, b) => b[1] - a[1]).slice(0, 30).map(([c, n]) => `- \`${c}\` ${n}`),
    "",
    "## Methods, most-called first (150 of them; all in `mod-calls.json`)",
    "",
    ...answered.slice(0, 150).map((a, i) => `${i + 1}. \`${a.method}\` ${a.mods} mods — ${a.at}`),
    "",
  ].join("\n"));
  console.log(`${scans.length} mods (${unreadable.length} unreadable), ${answered.length} self-answered methods, ${report.jniMods} with JNI | ${((performance.now() - started) / 1000).toFixed(1)}s`);
}

if (isMainThread && import.meta.main) await main();
