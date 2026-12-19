// Exercise compiled registry calls with stock MappedRegistry and both Rust executors.
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readdirSync, statSync } from "node:fs";
import { homedir } from "node:os";
import { delimiter, join, resolve } from "node:path";

const root = resolve(import.meta.dir, "..");
function run(cwd: string, ...cmd: string[]) {
  const p = Bun.spawnSync(cmd, {cwd});
  assert(p.success, p.stderr.toString() + p.stdout.toString());
  return p.stdout.toString();
}
const replay = Bun.argv.indexOf("--replay");
const stacks = Bun.argv.includes("--client-stacks");
const fabric = Bun.argv.includes("--fabric") || replay >= 0 || stacks;
const client = resolve(root, "../mc-client-hyper");
mkdirSync(join(root, ".runs"), {recursive:true});
if (replay >= 0) assert(Bun.argv[replay+1], "expected a trusted Fabric run directory");
const out = replay < 0 ? mkdtempSync(join(root, ".runs/registry-")) : resolve(Bun.argv[replay+1]);
console.log("Evidence", out);
const cases = join(out, "calls.tsv");
const mappings = join(homedir(), ".mmt/mappings");
const packaged = join(out, "intermediary");
const classNames = () => readdirSync(out).filter(f => /^RegistryCalls(\$\w+)?\.class$/.test(f)).sort();

async function generate() {
  const game = join(homedir(), ".mmt/game/1.21.1");
  const named = join(game, "minecraft-1.21.1-named.jar");
  const sha = new Bun.CryptoHasher("sha256").update(await Bun.file(named).bytes()).digest("hex");
  assert.equal(sha, "9bd927a24ab62f15caa9caa6db13d98317169100dc12595637cf93b7f83e7b3e");
  const libraries = join(game, "libraries");
  const cp = [named, ...readdirSync(libraries, {recursive:true}).filter(f => f.endsWith(".jar")).sort().map(f => join(libraries, f))].join(delimiter);
  run(out, "javac", "-proc:none", "-cp", cp, "-d", out,
    ...["RegistryCalls", "RegistryOracle"].map(c => join(import.meta.dir, "parity", c + ".java")));
  const lines = run(out, "java", "-Xmx384m", "-cp", "." + delimiter + cp, "RegistryOracle").trim().split(/\r?\n/);
  const trace = Number(lines.find(s => s.startsWith("TRACE="))?.slice(6));
  assert.equal(trace, 37);

  await Bun.write(cases, "RegistryCalls\texercise\t()V\t\tvoid\ttrace:" + trace + "\n");
  const classes = classNames();
  const assets = {
    "assets/probe/blockstates/switch.json": { variants: { "": {model:"probe:block/switch"} } },
    "assets/probe/models/block/switch.json": { parent:"minecraft:block/cube_all", textures:{all:"minecraft:block/stone"} },
    "assets/probe/models/item/switch.json": { parent:"probe:block/switch" },
    "assets/probe/models/item/other.json": { parent:"minecraft:item/generated", textures:{layer0:"minecraft:item/paper"} },
    "assets/probe/models/item/decoy.json": { parent:"minecraft:item/generated", textures:{layer0:"minecraft:item/paper"} },
  };
  for (const [path, json] of Object.entries(assets)) await Bun.write(join(out,path), JSON.stringify(json));
  for (const [jar, entry] of [["full","RegistryCalls"], ["reduced","RegistryCalls$Omitted"], ["broken","RegistryCalls$Broken"]]) {
    await Bun.write(join(out,"fabric.mod.json"), JSON.stringify({schemaVersion:1,id:"probe",version:"1.0.0",entrypoints:{main:[entry]}}));
    run(out, "jar", "cf", jar + ".jar", "fabric.mod.json", "assets", ...classes);
  }
  await Bun.write(join(out, "oracle.txt"), lines.join("\n") + "\n");
  if (fabric) {
    const mmt = resolve(root, "../modding-accelerator");
    const port = join(mmt, "tools/port");
    const source = [port, ...readdirSync(port, {recursive:true, withFileTypes:true})
      .filter(e => e.isDirectory()).map(e => join(e.parentPath, e.name)),
      ...["cli", "", "common"].map(p => join(mmt, "tools", p))];
    const asm = join(mmt, "tools/perf/lib/*");

    const api = join(mappings, "fabric-api-0.116.18+1.21.1.jar");
    assert.equal(new Bun.CryptoHasher("sha256").update(await Bun.file(api).bytes()).digest("hex"),
      "1cb46442dda6d3be9979a2619610eb1c1f6641cd7ed7cb3eec058589ce9eed46");
    run(out, "javac", "-proc:none", "-cp", asm, "-sourcepath", source.join(delimiter), "-d", out,
      join(import.meta.dir, "parity/RegistryPack.java"), join(port,"names/VersionMap.java"), join(port,"names/ModNames.java"));
    run(out, "java", "-cp", "." + delimiter + asm, "RegistryPack", "1.21.1", api);
    const wire = [".", "fabric-networking-api-v1.jar", "fabric-registry-sync-v0.jar", cp].join(delimiter);
    run(out, "javac", "-proc:none", "-cp", wire, "-d", out, join(import.meta.dir, "parity/RegistryPackets.java"));
    assert.equal(run(out, "java", "-cp", wire, "RegistryPackets").trim(), "fabric:registry/sync/complete");
    run(packaged, "jar", "xf", "full.jar");
  }
}

if (replay < 0) await generate();
const classes = classNames();
assert(classes.length > 0);
let table = "";
if (fabric) {
  const tiny = join(mappings, "intermediary-1.21.1-v2.jar");
  const meta = statSync(tiny);
  const key = new Bun.CryptoHasher("sha256").update("mojmap-v1\0" + "1.21.1\0" + mappings + "\0")
    .update(await Bun.file(join(mappings, "version-1.21.1.json")).bytes())
    .update("\0" + tiny + ":" + meta.size + ":" + Math.trunc(meta.mtimeMs)).digest("hex").slice(0,24);
  table = join(process.env.MMT_EXPOSURE_HOME ?? join(homedir(), ".mmt/exposure"), "snaps", "mojmap-1.21.1-" + key + ".bin");
  assert(await Bun.file(table).exists(), "missing MMT snapshot " + table);
  // Pin every byte consumed on replay, including the exact versioned name table.
  const files = [...classes, "oracle.txt", "full.jar", "reduced.jar", "broken.jar"];
  const inputs = [cases, table, join(out, "sync.tsv"),
    ...[out, packaged].flatMap(dir => files.map(file => join(dir, file))),
    ...["RegistryCalls", "RegistryOracle", "RegistryPack", "RegistryPackets"]
      .map(name => join(import.meta.dir, "parity", name + ".java"))];
  const receipt = join(out, "registry-replay.json");
  const digests = await Promise.all(inputs.map(async path =>
    new Bun.CryptoHasher("sha256").update(await Bun.file(path).bytes()).digest("hex")));
  if (replay >= 0) assert.deepEqual(digests, await Bun.file(receipt).json(), "registry inputs changed");
  else await Bun.write(receipt, JSON.stringify(digests));
}
console.log((await Bun.file(join(out, "oracle.txt")).text()).trim().split(/\r?\n/).join(" "));
async function capture(cwd: string, ...cmd: string[]) {
  const p = Bun.spawn(cmd, {cwd, stdout:"pipe", stderr:"pipe"});
  const [code, stdout, stderr] = await Promise.all([
    p.exited, new Response(p.stdout).text(), new Response(p.stderr).text()
  ]);
  assert.equal(code, 0, stderr + stdout);
  return stdout.trim();
}

async function build(cwd: string, ...targets: string[]) {
  const result = await capture(cwd, "cargo", "build", "--locked", "--message-format=json", ...targets);
  const artifacts = result.split(/\r?\n/).map(line => JSON.parse(line));
  return (name: string): string => {
    const exe = artifacts.find(a => a.target?.name === name && a.executable)?.executable;
    assert(exe, "missing example " + name);
    return exe;
  };
}

async function serverChecks() {
  const exe = await build(root, "-p", "mchyper-jvmrt", "-p", "mchyper-aot", "--example", "compiled_calls", "--example", "native_calls");
  const programs = ["compiled_calls", "native_calls"].map(exe);
  const results = await Promise.all(programs.map(bin => capture(out, bin, cases, ...classes)));
  if (fabric) {
    for (const bin of programs) {
      const absent = Bun.spawnSync([bin, cases, ...classes], {cwd:packaged});
      assert(!absent.success);
      assert.match(absent.stderr.toString(), /FieldNotFound.*class_7923.*field_41178/);
    }
    const linked = await Promise.all(programs.map(bin => capture(packaged, bin, "--intermediary", table, cases, ...classes)));
    results.push(...linked.map(line => "packaged " + line));
  }
  return results;
}

async function clientChecks() {
  if (!stacks && !Bun.argv.includes("--horizon")) return [];
  const targets = ["-p", "horizon-mmt-cli", "--example", "registry_calls"];
  if (fabric) targets.push("-p", "horizon-mmt-net", "--example", "fabric_slots");
  const exe = await build(client, ...targets);
  const tasks = [capture(client, exe("registry_calls"), out)];
  if (fabric) tasks.push(capture(client, exe("registry_calls"), packaged, join(out, "providers.json")));
  const results = await Promise.all(tasks);
  if (fabric) results.push(await capture(client, exe("fabric_slots"), out));
  return results;
}

// Independent workspaces. Keep transcript ordering stable regardless of build order.
const results = await Promise.all([serverChecks(), clientChecks()]);
console.log(results.flat().join("\n"));
if (stacks) {
  // The off-PC client build only needs these two small test outputs.
  const command = [
    'dir=$(mktemp -d)',
    `trap 'rm -f "$dir/providers.json" "$dir/sync.tsv" && rmdir "$dir"' EXIT`,
    ...await Promise.all(["providers.json", "sync.tsv"].map(async name => {
      const bytes = await Bun.file(join(out, name)).bytes();
      assert(bytes.length > 0 && bytes.length < 8192);
      return 'echo ' + Buffer.from(bytes).toString("base64") + ' | base64 -d > "$dir/' + name + '"';
    })),
    'CARGO_PROFILE_DEV_DEBUG=0 cargo run -p horizon-mmt-host --features client-seam --example fabric_stacks -- "$dir"',
  ].join(" && ");
  const log = run(client, process.execPath, "tools/hyper/remote-run.ts", "test", "--", command);
  assert.match(log, /Client item decoder preserved both names and counts/);
  console.log(log.trim());
}
