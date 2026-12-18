// Run from the server checkout with a JDK and both sibling repositories.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";

const server = resolve(import.meta.dir, "..");
const client = resolve(server, "../mc-client-hyper");
const mmt = resolve(server, "../modding-accelerator");
const jar = resolve(process.argv.slice(2).find(arg => !arg.startsWith("--")) ?? join(homedir(), ".mmt/game/1.21.1/server.jar"));
const hash = createHash("sha1").update(await Bun.file(jar).bytes()).digest("hex");
assert.equal(hash, "59353fb40c36d304f2035d51e7d6e6baa98dc05c", "expected Mojang 1.21.1 server");
mkdirSync(join(server, ".runs"), { recursive: true });
const run = mkdtempSync(join(server, ".runs/registry-"));
console.log("Evidence", run);

function execute(cwd: string, cmd: string[], reject = false) {
  const p = Bun.spawnSync(cmd, { cwd, env: { ...process.env, MMT_ROOT: mmt } });
  if (reject) {
    assert.equal(p.exitCode, 1);
    assert.match(p.stderr.toString(), /Error: "registry mismatch"/);
  } else {
    assert.ok(p.success, p.stderr.toString() + p.stdout.toString());
  }
  return p.stdout.toString();
}
execute(run, ["jar", "xf", jar, "version.json"]);
execute(run, ["java", "-DbundlerMainClass=net.minecraft.data.Main", "-jar", jar, "--reports"]);
const version = await Bun.file(join(run, "version.json")).json();
const reports = await Bun.file(join(run, "generated/reports/registries.json")).json();
const key = "minecraft:crafting_table";
const wire = reports["minecraft:item"].entries[key].protocol_id;
const fixture = join(mmt, "knowledge/registry-1.21.1.json");
const bytes = await Bun.file(fixture).bytes();
const changed = join(run, "wrong.json");
const wrong = JSON.parse(new TextDecoder().decode(bytes));
wrong["minecraft:item"][key] = wire + 1;
await Bun.write(changed, JSON.stringify(wrong));

function probe(cwd: string, pkg: string) {
  const cmd = ["cargo", "run", "--locked", "-q", "-p", pkg, "--example", "registry_probe", "--"];
  const result = JSON.parse(execute(cwd, [...cmd, fixture]));
  assert.equal(result.protocol, version.protocol_version);
  assert.equal(result.item, key);
  assert.equal(result.wire, wire);
  assert.equal(result.fixture, createHash("sha256").update(bytes).digest("hex"));
  assert.match(result.mmt, /^[a-f0-9]{64}$/);
  execute(cwd, [...cmd, changed], true);
  return result;
}
const left = probe(server, "mchyper-mmt");
const right = probe(client, "horizon-mmt-net");
assert.deepEqual(left, right);
const revisions = [server, client, mmt].map(cwd => execute(cwd, ["git", "rev-parse", "HEAD"]).trim());
const receipt = { hash, revisions, server: left, client: right, rejected: wire + 1 };
await Bun.write(join(run, "receipt.json"), JSON.stringify(receipt, null, 2));
console.log(receipt);

// A headless adapter check only. Run the desktop separately for gameplay evidence.
if (process.argv.includes("--join")) {
  const { main } = await import("./lib/run.ts");
  const { Server, freePort } = await import("./lib/server.ts");
  await main("stock-adapter", {}, async context => {
    await context.lease({ wait: false });
    const port = await freePort();
    const stock = new Server(context, {
      id: "stock", dir: join(run, "stock"), java: "java",
      jvmArgs: ["-Xmx2G"], launch: ["-jar", jar, "nogui"],
      port, rconPort: port + 1, cpuQuotaPct: 400, memoryMaxMb: 3072,
      properties: {
        "level-seed": 4242, "view-distance": 4, "simulation-distance": 4,
        "enforce-secure-profile": false, "spawn-protection": 0,
      },
    });
    await stock.start();
    const { capture } = await import("./configuration-proof.ts");
    await capture(port, run);
    const probe = Bun.spawn(["cargo", "run", "--locked", "-q", "-p", "horizon-protocol",
      "--example", "protocol_probe", "--", "127.0.0.1:" + port, "8", "--server-protocol",
      String(version.protocol_version)], {
      cwd: client, stdout: Bun.file(join(run, "adapter.log")), stderr: Bun.file(join(run, "adapter.err")),
    });
    context.defer(() => { if (probe.exitCode === null) probe.kill(); });
    if (process.argv.includes("--craft")) {
      await stock.waitLog(/HorizonProbe joined the game/, 90000);
      // A disposable platform and a face within reach, with one log from stock.
      const commands = [
        "fill -2 89 -2 2 89 4 minecraft:stone",
        "fill -2 90 -2 2 94 4 minecraft:air",
        "setblock 0 91 3 minecraft:stone",
        "tp HorizonProbe 0.5 90 0.5 0 0",
        "give HorizonProbe minecraft:oak_log 1",
      ];
      for (const command of commands) context.log(await stock.rcon!.cmd(command));
      await Bun.write(join(run, "craft-setup.json"), JSON.stringify(commands));
    }
    assert.equal(await probe.exited, 0, "see adapter.err and adapter.log");
    const output = await Bun.file(join(run, "adapter.log")).text();
    assert.match(output, /^position .* teleport /m);
    assert.match(output, /^[1-9]\d* chunk batches/m);
    assert.ok(stock.logLines.some(line => line.includes("joined the game")));
    context.log("Stock confirmed join, Horizon received position and chunk batches");
  });
}
