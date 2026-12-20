// Only the verified archives and controls for this invocation travel. The local
// reports retain the original paths, and remain the authority for comparisons.
import assert from "node:assert/strict";
import { constants, copyFileSync, existsSync, linkSync, mkdirSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { exec } from "../../lib/run";
import { which } from "./machine";

const root = resolve(import.meta.dir, "../..");
const indexes = new Map([["inputs.tsv", 1], ["libraries.tsv", 0], ["declarations.tsv", 0], ["patched-game.tsv", 0]]);
const controls = ["selected.tsv", "first-batch.txt", "enum.tsv", "enum.class", "enum-values.txt", "executable-enums.sha256", "support-classes.txt"];
const outputs = ["attempts.tsv", "initializers.tsv", "probe-binary.sha256", "workers.tsv"];
const digest = /^[a-f0-9]{64}$/;
const modulePath = /^jmods\/[A-Za-z0-9_][A-Za-z0-9_.-]*\.jmod$/;
const job = /^constructors-[a-zA-Z0-9_-]+$/;
const cargoTest = ["cargo", "test", "--locked", "-p", "mchyper-server", "--lib"];
const testArgs = ["--exact",
  "mod_be_ticker::constructor_probe::isolated_constructors", "--ignored", "--nocapture"];
const guard = process.platform === "win32" ? ["python", join(root, "tools/constructor-job.py")] : [];

export async function freezeConstructorProbe(out: string) {
  const build = Bun.spawn([...guard, ...cargoTest, "--no-run", "--message-format=json"],
    {cwd: root, stdout: "pipe", stderr: "inherit", windowsHide: true});
  const [output, code] = await Promise.all([new Response(build.stdout).text(), build.exited]);
  assert.equal(code, 0, "Constructor executable build failed");
  const executables = output.split(/\r?\n/).filter(line => line.startsWith("{"))
    .map(line => JSON.parse(line))
    .filter(row => row.reason === "compiler-artifact" && row.target?.name === "mchyper_server" && row.profile?.test && row.executable);
  assert.equal(executables.length, 1, "Expected one constructor test executable");
  const path = join(out, process.platform === "win32" ? "constructor-probe.exe" : "constructor-probe");
  copyFileSync(executables[0].executable, path, constants.COPYFILE_EXCL);
  const digest = new Bun.CryptoHasher("sha256").update(await Bun.file(path).bytes()).digest("hex");
  return {path,digest};
}

function rewriteRows(text: string, column: number, map: (pin: string, file: string) => string) {
  return text.split("\n").map(line => {
    if (!line) return line;
    const row = line.split("\t");
    const pin = row[column];
    assert(digest.test(pin) && row[column + 1], "Invalid pinned archive");
    row[column + 1] = map(pin, row[column + 1]);
    return row.join("\t");
  }).join("\n");
}

export async function prepareInputs(out: string) {
  const files = new Map<string, string>();
  const payload: Record<string,string> = {};
  let release: string | undefined;
  for (const [key,column] of indexes) {
    const file = Bun.file(join(out,key));
    if (await file.exists()) payload[key] = rewriteRows(await file.text(),column,(pin,path) => {
      files.set(pin,resolve(path));
      // The VM resolves module identity from the basename and java.home
      // from jmods/java.base.jmod. A digest alone changes Java behavior.
      if (!/\.jmod$/i.test(path)) return pin + ".jar";
      const alias = "jmods/" + basename(path);
      assert(modulePath.test(alias), "Invalid JDK module name");
      if (alias === "jmods/java.base.jmod") release = resolve(dirname(path),"../release");
      return alias;
    });
  }
  if (release && await Bun.file(release).exists()) {
    const version = (await Bun.file(release).text()).match(/^JAVA_VERSION="([0-9A-Za-z.+_-]+)"$/m);
    if (version) payload.javaVersion = version[1];
  }
  for (const key of controls) {
    const file = Bun.file(join(out,key));
    if (await file.exists()) payload[key] = Buffer.from(await file.bytes()).toString("base64");
  }
  const json = JSON.stringify(payload);
  const key = new Bun.CryptoHasher("sha256").update(json).digest("hex");
  const file = join(out,"worker.json");
  await Bun.write(file,json);
  files.set(key,file);
  const manifest = join(out,"compute-inputs.json");
  await Bun.write(manifest,JSON.stringify([...files].map(([sha256,path]) => ({sha256,path}))));
  return {key,manifest};
}

export async function restoreInputs(cache: string, key: string, out: string) {
  assert(digest.test(key));
  const data = await Bun.file(join(cache,key)).json();
  mkdirSync(join(out,"jmods"),{recursive:true});
  if (data.javaVersion !== undefined) {
    assert(/^[0-9A-Za-z.+_-]+$/.test(data.javaVersion));
    await Bun.write(join(out,"release"),'JAVA_VERSION="' + data.javaVersion + '"\n');
  }
  const aliases = new Map<string,string>();
  for (const [name,column] of indexes) {
    if (data[name] !== undefined) await Bun.write(join(out,name),rewriteRows(data[name],column,(pin,file) => {
      assert(modulePath.test(file) || file === pin + ".jar", "Invalid archive alias");
      const dest = join(out,file);
      if (aliases.has(dest)) assert.equal(aliases.get(dest),pin,"Conflicting module pins");
      else linkSync(join(cache,pin),dest);
      aliases.set(dest,pin);
      return dest;
    }));
  }
  for (const name of controls) {
    if (data[name] !== undefined) await Bun.write(join(out,name),Buffer.from(data[name],"base64"));
  }
}

async function run(out: string, interpreter: boolean, binary?: string) {
  const command = binary ? [binary, ...testArgs] : [...cargoTest, "--", ...testArgs];
  await exec([...guard,...command], {cwd:root, inheritOutput:true, env:{
    MCHYPER_PROBE_DIR:out, MCHYPER_INTERPRET_PROBE:interpreter ? "1" : "0", RUST_MIN_STACK:"33554432",
  }});
}

export async function probeConstructors(out: string, interpreter: boolean, local = false, binary?: string) {
  // A different host can change JDK platform properties and filesystem semantics.
  if (local) return run(out, interpreter, binary);
  assert(!binary, "Frozen constructor executables run locally");
  const compute = process.platform === "win32" && which("compute");
  if (!compute) {
    if (process.platform === "win32") console.warn("Compute is missing from PATH. Running constructors locally under the Windows job guard.");
    return run(out,interpreter);
  }
  const name = basename(out);
  assert(job.test(name) && out === join(root,".runs",name));
  const {key,manifest} = await prepareInputs(out);
  await exec([compute,"--inputs",manifest,"--need","ram=8,tool=bun,tool=cargo",
    ...outputs.flatMap(file => ["--out", ".runs/"+name+"/"+file]),
    "--","bun","tools/lib/constructor-pool.ts",key,name,interpreter ? "1" : "0"],
    {cwd:root,inheritOutput:true});
  for (const file of outputs) assert(existsSync(join(out,file)), "Missing remote result "+file);
}

if (import.meta.main) {
  const [key,name,mode] = process.argv.slice(2);
  assert(process.env.COMPUTE_INPUTS && job.test(name) && ["0","1"].includes(mode));
  const out = join(root,".runs",name);
  await restoreInputs(process.env.COMPUTE_INPUTS,key,out);
  await run(out,mode === "1");
}
