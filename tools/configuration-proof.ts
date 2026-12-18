import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { join } from "node:path";
import { Bot } from "./bot/bot.ts";

import { Framer, Reader, Writer } from "./bot/proto.ts";
import { createConnection } from "node:net";

// Horizon picks its adapter from a status request sent in its native protocol.
// Forcing 767 in the protocol probe bypasses this decision.
export async function discovery(port: number) {
  for (const protocol of [767, 775, 777]) {
    const version = await new Promise<{name: string; protocol: number}>((resolve, reject) => {
      const socket = createConnection({host: "127.0.0.1", port});
      const fail = (error: Error) => { socket.destroy(); reject(error); };
      const framer = new Framer((id, body) => {
        assert.equal(id, 0);
        const status = JSON.parse(body.str());
        socket.end();
        resolve(status.version);
      });
      socket.setTimeout(5000, () => fail(Error("status timeout")));
      socket.on("error", fail);
      socket.on("close", () => reject(Error("status closed")));
      socket.on("data", bytes => { try { framer.feed(bytes); } catch (e) { fail(e as Error); } });
      socket.write(framer.frame(0, new Writer().varInt(protocol).str("127.0.0.1").u16(port).varInt(1).done()));
      socket.write(framer.frame(0, Buffer.alloc(0)));
    });
    console.log("status", protocol, version);
    assert.deepEqual(version, {name: "1.21.1", protocol: 767});
  }
}

export async function configuration(port: number, decline: boolean) {
  const packets: {name: string, payload: Buffer}[] = [];
  const bot = new Bot({
    name: decline ? "InlineProbe" : "CoreProbe", host: "127.0.0.1", port,
    version: "1.21.1", viewDistance: 4, chunksPerTick: 10, declineKnownPacks: decline,
    onConfiguration(name, payload) { packets.push({name, payload}); },
  });
  try {
    await new Promise<void>((resolve, reject) => {
      const timer = setTimeout(() => reject(Error("configuration timed out")), 15000);
      bot.onClose = reason => { clearTimeout(timer); reject(Error(reason)); };
      bot.onSpawn = () => { clearTimeout(timer); resolve(); };
      bot.start().catch(reject);
    });
  } finally { bot.close("configuration captured"); }
  const rows = packets.filter(p => p.name === "registry_data").map(({payload}) => {
    const reader = new Reader(payload);
    const id = reader.str();
    const entries = reader.varInt();
    const first = reader.str();
    const inline = reader.buf[reader.off];
    return {id, entries, first, inline, payload};
  });
  assert.equal(new Set(rows.map(r => r.id)).size, 11);
  const data = Buffer.concat(rows.map(r => {
    const len = Buffer.alloc(4);
    len.writeUInt32BE(r.payload.length);
    return Buffer.concat([len, r.payload]);
  }));
  return {data, summary: {
    order: packets.map(p => p.name),
    registries: rows.map(({payload, ...row}) => ({...row, digest: createHash("sha256").update(payload).digest("hex")})),
    digest: createHash("sha256").update(data).digest("hex"),
  }};
}

export async function capture(port: number, dir: string) {
  await discovery(port);
  for (const decline of [true, false]) {
    const {data, summary} = await configuration(port, decline);
    const path = join(dir, decline ? "inline" : "core");
    await Bun.write(path + ".bin", data);
    await Bun.write(path + ".json", JSON.stringify(summary, null, 2));
    console.log(path, summary.digest, summary.registries.find(r => r.id.endsWith("/biome")));
  }
}

if (import.meta.main) {
  const [dir, port] = process.argv.slice(2);
  assert.ok(dir && port);
  await discovery(Number(port));
  for (const decline of [true, false]) {
    const label = decline ? "inline" : "core";
    const stock = await Bun.file(join(dir, label + ".json")).json();
    const { summary } = await configuration(Number(port), decline);
    await Bun.write(join(dir, "rust-" + label + ".json"), JSON.stringify(summary, null, 2));
    console.log(label, summary.order.slice(0,3), summary.registries.find(r => r.id.endsWith("/biome")));
    if (summary.digest !== stock.digest || JSON.stringify(summary.order) !== JSON.stringify(stock.order)) {
      console.error(label, "configuration differs from stock");
      process.exitCode = 1;
    }
  }
}
