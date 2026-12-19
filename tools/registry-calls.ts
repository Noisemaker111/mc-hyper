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
const inventory = Bun.argv.includes("--inventory");
const stacks = inventory || Bun.argv.includes("--client-stacks");
const discovery = Bun.argv.includes("--discovery");
const fabric = discovery || Bun.argv.includes("--fabric") || Bun.argv.includes("--server-session") || replay >= 0 || stacks;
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
    const loader = join(mappings, "fabric-loader-0.20.1.jar");
    assert.equal(new Bun.CryptoHasher("sha256").update(await Bun.file(loader).bytes()).digest("hex"),
      "d0c5a082e07410aaff9de7ab196aa6b4236002870f9ba3ad5c1260fcce5110ad");
    run(out, "javac", "--release", "21", "-proc:none", "-cp", cp + delimiter + loader,
      "-d", out, join(import.meta.dir, "parity/Placeable.java"));
    await Bun.write(join(out, "fabric.mod.json"), JSON.stringify({
      schemaVersion:1, id:"probe", version:"1.0.0", entrypoints:{main:["proof.Placeable"]},
    }));
    // The generated client template is stone. Use a visibly different model
    // so a missing jar resource layer cannot pass the desktop comparison.
    await Bun.write(join(out, "assets/probe/models/block/switch.json"), JSON.stringify({
      parent:"minecraft:block/cube_all", textures:{all:"minecraft:block/emerald_block"},
    }));
    await Bun.write(join(out, "assets/probe/lang/en_us.json"), JSON.stringify({
      "block.probe.switch":"Signal Block", "item.probe.other":"Signal Sheet",
    }));
    run(out, "jar", "cf", "placeable.jar", "fabric.mod.json", "assets", "proof/Placeable.class");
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
    join(import.meta.dir, "parity/Placeable.java"), join(out, "placeable.jar"), join(packaged, "placeable.jar"),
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
async function execute(cwd: string, cmd: string[], env = process.env) {
  const start = performance.now();
  const p = Bun.spawn(cmd, {cwd, env, stdout:"pipe", stderr:"pipe"});
  const [code, stdout, stderr] = await Promise.all([
    p.exited, new Response(p.stdout).text(), new Response(p.stderr).text()
  ]);
  if (Bun.env.HYPER_PROFILE) console.error(Math.round(performance.now()-start), cmd[0], cmd[1]);
  return {code, stdout, stderr};
}

async function capture(cwd: string, ...cmd: string[]) {
  const {code, stdout, stderr} = await execute(cwd, cmd);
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

async function serverSession() {
  if (!inventory && !Bun.argv.includes("--server-session")) return [];
  const session = await execute(root, ["cargo", "test", "--locked", "-p", "mchyper-server", "--lib",
    "mod_be_ticker::fabric::packaged_server_session", "--", "--ignored", "--exact", "--nocapture"],
    {...process.env, MCHYPER_REGISTRY_JARS: packaged});
  assert.equal(session.code, 0, session.stderr + session.stdout);
  const receipt = session.stdout.split(/\r?\n/).find(s => s.startsWith("Server session matched"));
  assert(receipt, session.stdout);
  return [receipt];
}

async function serverDiscovery() {
  if (!discovery) return [];
  const result = await execute(root, ["cargo", "test", "--locked", "-p", "mchyper-server",
    "--test", "fabric_discovery", "--", "--ignored", "--nocapture"],
    {...process.env, MCHYPER_REGISTRY_JARS: packaged});
  assert.equal(result.code, 0, result.stderr + result.stdout);
  const receipt = result.stdout.split(/\r?\n/).find(s => s.startsWith("Pack discovery matched"));
  assert(receipt, result.stdout);
  return [receipt];
}

async function serverChecks() {
  const exe = await build(root, "-p", "mchyper-jvmrt", "-p", "mchyper-aot", "--example", "compiled_calls", "--example", "native_calls");
  const programs = ["compiled_calls", "native_calls"].map(exe);
  const named = programs.map(bin => capture(out, bin, cases, ...classes));
  if (!fabric) return Promise.all(named);
  const absent = programs.map(async bin => {
    const result = await execute(packaged, [bin, cases, ...classes]);
    assert.notEqual(result.code, 0);
    assert.match(result.stderr, /FieldNotFound.*class_7923.*field_41178/);
  });
  const linked = programs.map(bin => capture(packaged, bin, "--intermediary", table, cases, ...classes));
  const [results, packagedResults, session, selection] = await Promise.all([
    Promise.all(named), Promise.all(linked), serverSession(), serverDiscovery(), Promise.all(absent),
  ]);
  return [...results, ...packagedResults.map(line => "packaged " + line), ...session, ...selection];
}

async function clientChecks() {
  if (!stacks && !Bun.argv.includes("--horizon")) return [];
  const targets = ["-p", "horizon-mmt-cli", "--example", "registry_calls"];
  if (fabric) targets.push("-p", "horizon-mmt-net", "--example", "fabric_slots");
  const exe = await build(client, ...targets);
  const tasks = [capture(client, exe("registry_calls"), out)];
  if (fabric) tasks.push(capture(client, exe("registry_calls"), packaged, join(out, "providers.json"), join(out, "registrations.json")));
  const results = await Promise.all(tasks);
  if (fabric) results.push(await capture(client, exe("fabric_slots"), out));
  return results;
}

// Independent workspaces. Keep transcript ordering stable regardless of build order.
const results = await Promise.all([serverChecks(), clientChecks()]);
console.log(results.flat().join("\n"));
if (stacks) {
  // Only the generated probe jars and small transcripts leave the local run.
  const inputs = inventory ? ["sync.tsv", "registrations.json", "full.jar", "reduced.jar"] : ["providers.json", "sync.tsv"];
  const command = [
    'dir=$(mktemp -d)',
    `trap 'rm -rf -- "\${dir:?}"' EXIT`,
    ...await Promise.all(inputs.map(async name => {
      const bytes = await Bun.file(join(name.endsWith(".jar") ? packaged : out, name)).bytes();
      assert(bytes.length > 0 && bytes.length < 8192);
      return 'echo ' + Buffer.from(bytes).toString("base64") + ' | base64 -d > "$dir/' + name + '"';
    })),
    inventory ? 'bash tools/hyper/inventory-proof.sh "$dir"' :
    'CARGO_PROFILE_DEV_DEBUG=0 cargo run -p horizon-mmt-host --features client-seam --example fabric_stacks -- "$dir"',
  ].join(" && ");
  const log = run(client, process.execPath, "tools/hyper/remote-run.ts", "test", "--", command);
  if (inventory) {
    const transcript = await Bun.file(join(client, ".tmp/hyper-remote-run.log")).text();
    await Bun.write(join(out, "hotbar.log"), transcript);
    assert.match(log, /Generated registry and hotbar replay passed/);
    for (const base of [7000, 9200]) {
      for (const item of ["probe:switch", "probe:other"]) {
        assert(transcript.includes(`connection ${base} hotbar[0] = ${item} x3`));
      }
      assert(transcript.includes(`server ${base}: missing provider rejected before play`));
    }
  } else {
    assert.match(log, /Client item decoder preserved both names and counts/);
  }
  console.log(log.trim());
}
