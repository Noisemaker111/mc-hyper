// Reopen only a disposable copy produced by stock-desktop.ps1.
import assert from "node:assert/strict";
import { realpathSync } from "node:fs";
import { homedir } from "node:os";
import { join, relative, resolve, sep } from "node:path";
import { main } from "./lib/run.ts";
const runs = realpathSync(resolve(import.meta.dir, "../.runs"));
const copy = realpathSync(process.argv[2]!);
const parts = relative(runs, copy).split(sep);
assert.equal(parts.length, 2);
assert.match(parts[0]!, /^registry-[\w-]+$/);
assert.match(parts[1]!, /^desktop-[0-9a-f]{32}$/);
const cwd = join(copy, "server");
assert.equal(realpathSync(cwd), cwd);
const props = await Bun.file(join(cwd, "server.properties")).text();
assert.match(props, /^server-ip=127\.0\.0\.1\r?$/m);
assert.match(props, /^level-name=world\r?$/m);
const port = props.match(/^server-port=(\d+)\r?$/m)?.[1];
assert.ok(port);
const baseline = await Bun.file(join(copy, "../adapter.log")).text();
const position = baseline.match(/^position \[.*?\]/gm)?.at(-1);
assert.ok(position);
const craft = await Bun.file(join(copy, "crafted.png")).exists();
await main("stock-reopen", {}, async run => {
  await run.lease({wait: false});
  const jar = join(homedir(), ".mmt/game/1.21.1/server.jar");
  const child = run.spawn("stock", ["java", "-Xmx2G", "-jar", jar, "nogui"], {
    cwd, stdin: "pipe", stopLine: "stop", quiet: true, logFile: join(copy, "reopen.log"),
  });
  await new Promise<void>((ready, reject) => {
    const timer = setTimeout(() => reject(Error("stock startup timed out")), 90000);
    child.onLine = line => {
      if (/Done \([\d.,]+s\)!/.test(line)) { clearTimeout(timer); ready(); }
    };
    child.exited.then(() => { clearTimeout(timer); reject(Error("stock stopped")); });
  });
  if (craft) {
    child.onLine = line => {
      if (line.includes("HorizonProbe joined the game")) {
        child.write([
          "data get entity HorizonProbe Inventory",
          "execute if block 0 91 2 minecraft:oak_planks run say placement-confirmed",
        ]);
      }
    };
  }
  const probe = Bun.spawn(["cargo", "run", "--locked", "-q", "-p", "horizon-protocol",
    "--example", "protocol_probe", "--", "127.0.0.1:" + port, "5", "--server-protocol", "767"], {
    cwd: resolve(import.meta.dir, "../../mc-client-hyper"),
    stdout: Bun.file(join(copy, "rejoin.log")), stderr: Bun.file(join(copy, "rejoin.err")),
  });
  run.defer(() => { if (probe.exitCode === null) probe.kill(); });
  assert.equal(await probe.exited, 0);
  const log = await Bun.file(join(copy, "rejoin.log")).text();
  assert.equal(log.match(/^position \[.*?\]/m)?.[0], position);
  assert.match(log, /^[1-9]\d* chunk batches/m);
  if (craft) {
    const inventory = child.lines.find(line => line.includes("HorizonProbe has the following entity data"));
    assert.ok(inventory && inventory.includes("minecraft:oak_planks") && /count: 3\b/.test(inventory)
      && inventory.includes("Slot: 0b") && !inventory.includes("minecraft:oak_log"), inventory);
    assert.ok(child.lines.some(line => line.includes("[Server] placement-confirmed")), "stock did not find planks");
    run.log("Stock confirmed three planks in slot zero and one at (0, 91, 2)");
  }
  run.log("Stock reopened the copy at " + position);
});
