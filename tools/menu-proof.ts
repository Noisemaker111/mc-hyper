import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { appendFileSync, copyFileSync, cpSync, mkdirSync, mkdtempSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";
import { Bot } from "./bot/bot.ts";
import { Reader, Writer } from "./bot/proto.ts";
import { configuration } from "./configuration-proof.ts";
import { main } from "./lib/run.ts";
import { Server, freePort } from "./lib/server.ts";

const jar = join(homedir(), ".mmt/game/1.21.1/server.jar");
const hash = createHash("sha1").update(await Bun.file(jar).bytes()).digest("hex");
assert.equal(hash, "59353fb40c36d304f2035d51e7d6e6baa98dc05c");
const runs = resolve(import.meta.dir, "../.runs");
mkdirSync(runs, { recursive: true });
const api = resolve(process.argv[2] ?? "");
const verified = await Bun.file(join(api, "verified.json")).json();
assert.equal(verified.pins["server.jar"], hash);
assert.equal(verified.control, "wrong output rejected");
const run = mkdtempSync(join(runs, "menu-"));
console.log("Evidence", run);

await main("stock-menu", {}, async context => {
  await context.lease({ wait: false });
  const port = await freePort();
  const server = new Server(context, {
    id: "stock", dir: join(run, "stock"), java: "java", jvmArgs: ["-Xmx2G"],
    launch: ["-jar", jar, "nogui"], port, rconPort: port + 1, cpuQuotaPct: 400, memoryMaxMb: 3072,
    properties: { "level-seed": 4242, "view-distance": 3, "simulation-distance": 3,
      "enforce-secure-profile": false, "spawn-protection": 0, "difficulty": "peaceful" },
  });
  await server.start();
  const name = "MenuProbe";
  const { data } = await configuration(port, true);
  await Bun.write(join(run, "1.21.1.registries"), data);
  const world = join(run, "stock/world");
  const player = join(world, "playerdata/f77b7e75-fe83-371c-a4c5-81e74aa54d26.dat");
  let accept: ((payload: Buffer) => void) | undefined;
  const bot = new Bot({ name, host: "127.0.0.1", port, version: "1.21.1", viewDistance: 3, chunksPerTick: 10,
    onPlay(packet, payload) {
      if (packet === "window_items" && payload[0] === 0) accept?.(payload);
    },
  });
  try {
    await new Promise<void>((resolve, reject) => {
      const timer = setTimeout(() => reject(Error("spawn timeout")), 30000);
      bot.onClose = reason => { clearTimeout(timer); reject(Error(reason)); };
      bot.onSpawn = () => { clearTimeout(timer); resolve(); };
      bot.start().catch(reject);
    });
    const cmd = (s: string) => server.rcon!.cmd(s);
    await cmd("setblock 0 179 0 minecraft:stone");
    await cmd("tp MenuProbe 0 180 0");
    const cases = [];
    for (const [item, count] of [["oak_log", 2], ["honey_bottle", 2], ["stone", 3], ["dirt", 3]] as const) {
      await cmd("clear MenuProbe");
      await cmd("item replace entity MenuProbe hotbar.0 with minecraft:" + item + " " + count);
      await cmd("save-all flush");
      copyFileSync(player, join(run, item + ".dat"));
      const packets = [];
      for (const [slot, mode] of [[36, 0], [1, 0], [0, 1]]) {
        // An impossible revision forces an authoritative response even on a rejected click.
        const wire = new Writer().u8(0).varInt(65535).u16(slot).u8(0).varInt(mode).varInt(0).varInt(0).done();
        const reply = await new Promise<Buffer>((resolve, reject) => {
          const timer = setTimeout(() => reject(Error("no resync on slot " + slot)), 5000);
          accept = payload => { clearTimeout(timer); accept = undefined; resolve(payload); };
          bot.send("window_click", wire);
        });
        packets.push([wire.toString("hex"), reply.toString("hex")]);
      }
      const inventory = await cmd("data get entity MenuProbe Inventory");
      console.log(item, inventory);
      cases.push({ item, count, packets, inventory });
      bot.send("close_window", new Writer().u8(0));
      await cmd("data get entity MenuProbe Inventory");
    }
    await Bun.write(join(run, "menu.json"), JSON.stringify({hash, cases}, null, 2));
    assert.match(cases[0].inventory, /count: 8, Slot: 8b, id: "minecraft:oak_planks"/);
    assert.match(cases[1].inventory, /count: 6, Slot: 8b, id: "minecraft:sugar"/);
    assert.match(cases[1].inventory, /count: 1, Slot: 0b, id: "minecraft:glass_bottle"/);
    assert.match(cases[2].inventory, /count: 3, Slot: 8b, id: "minecraft:stone_button"/);
    assert.match(cases[3].inventory, /\[\]/);
    const vectors = cases.flatMap(c => c.packets.map(([request, response], i) =>
      [c.item, c.count, i, request, response].join(" ")));
    const path = join(run, "clicks.tsv");
    await Bun.write(path, vectors.join("\n") + "\n");
    const replay = Bun.spawnSync(["cargo", "test", "--locked", "-q", "-p", "mchyper-server",
      "--lib", "stock_live_clicks", "--", "--ignored"], {
        cwd: resolve(import.meta.dir, ".."),
        env: { ...process.env, MMT_ROOT: resolve(import.meta.dir, "../../modding-accelerator"),
          MCHYPER_API: api, MCHYPER_CLICKS: path },
      });
    assert.ok(replay.success, replay.stderr.toString() + replay.stdout.toString());
    assert.match(replay.stdout.toString(), /1 passed/);
    console.log("Matched 12 stock menu snapshots including the unchanged dirt grid");
  } finally { bot.close("menu captured"); }
  await server.stop();
  const exe = "mchyper-server" + (process.platform === "win32" ? ".exe" : "");
  copyFileSync(resolve(import.meta.dir, "../target/debug", exe), join(run, exe));
  copyFileSync(join(api, "generated/reports/items.json"), join(run, "1.21.1.items.json"));
  copyFileSync(resolve(import.meta.dir, "../../modding-accelerator/knowledge/crafting-remainders-1.21.1.json"),
    join(run, "crafting-remainders-1.21.1.json"));
  const host = join(run, "rust");
  mkdirSync(join(host, "libraries"), {recursive: true});
  copyFileSync(join(api, "META-INF/versions/1.21.1/server-1.21.1.jar"), join(host, "libraries/server-mojang.jar"));
  copyFileSync(join(run, "stock/server.properties"), join(host, "server.properties"));
  cpSync(world, join(host, "world"), {recursive: true});
  const results = await Bun.file(join(run, "menu.json")).json();
  for (const {item, packets} of results.cases) {
    copyFileSync(join(run, item + ".dat"), join(host, "world/playerdata/f77b7e75-fe83-371c-a4c5-81e74aa54d26.dat"));
    const address = await freePort();
    const log = join(run, item + ".log");
    const child = Bun.spawn([join(run, exe), "--serve", "--pack", ".", "--vanilla", "--multiplayer",
      "--bind", "127.0.0.1:" + address], {cwd: host, stdout: "pipe", stderr: "inherit"});
    let reply: ((payload: Buffer) => void) | undefined;
    const client = new Bot({ name, host: "127.0.0.1", port: address, version: "1.21.1", viewDistance: 3,
      chunksPerTick: 10, onPlay(packet, payload) {
        if (packet === "window_items" && payload[0] === 0) reply?.(payload);
      },
    });
    try {
      await new Promise<void>((resolve, reject) => {
        const timer = setTimeout(() => reject(Error("host startup timeout: " + log)), 30000);
        void (async () => {
          let tail = "";
          for await (const chunk of child.stdout.pipeThrough(new TextDecoderStream())) {
            appendFileSync(log, chunk);
            tail += chunk;
            if (tail.includes("listening on")) {
              clearTimeout(timer);
              resolve();
            }
            tail = tail.slice(-32);
          }
          clearTimeout(timer);
          reject(Error("host exited: " + log));
        })().catch(reject);
      });
      await new Promise<void>((resolve, reject) => {
        const timer = setTimeout(() => reject(Error("Rust spawn timeout")), 15000);
        client.onSpawn = () => { clearTimeout(timer); resolve(); };
        client.onClose = reason => { clearTimeout(timer); reject(Error(reason)); };
        client.start().catch(reject);
      });
      let delta: number | undefined;
      for (const [request, expected] of packets) {
        const received = await new Promise<Buffer>((resolve, reject) => {
          const timer = setTimeout(() => reject(Error("Rust resync timeout " + item)), 5000);
          reply = payload => { clearTimeout(timer); reply = undefined; resolve(payload); };
          client.send("window_click", Buffer.from(request, "hex"));
        });
        const stock = new Reader(Buffer.from(expected, "hex"));
        const rust = new Reader(received);
        assert.equal(rust.u8(), stock.u8());
        const difference = stock.varInt() - rust.varInt();
        delta ??= difference;
        assert.equal(difference, delta, "state progression " + item);
        assert.deepEqual(rust.rest(), stock.rest(), item + " " + request);
      }
      console.log("Live Rust reply slots, cursor and relative revisions matched", item);
    } finally {
      client.close("menu replay complete");
      child.kill();
      await child.exited;
    }
  }
});
